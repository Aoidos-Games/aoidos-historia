//! 运行实际 Luau 字节码，验证宿主边界及失败后的恢复。

#![allow(clippy::expect_used, clippy::unwrap_used)]

mod context_cache;

use std::path::Path;

use historia_core::{Fact, MAX_COMMANDS_PER_EVENT, Minute};

use super::*;
use crate::bytecode::EntryCache;

const ENTRY_PATH: &str = "rules/main.luau";

fn id(value: &str) -> Id {
    Id::new(value).unwrap()
}

fn build(source: &str) -> Result<Script, ScriptError> {
    build_for_version(source, 2, false)
}

fn build_for_version(
    source: &str,
    api_version: u32,
    coverage: bool,
) -> Result<Script, ScriptError> {
    let cache = EntryCache::default();
    Script::build(
        &id("sample"),
        Path::new(ENTRY_PATH),
        source,
        api_version,
        Arc::default(),
        if coverage {
            Compilation::Coverage
        } else {
            Compilation::Standard(&cache)
        },
    )
}

fn eval(script: &mut Script, event: &Event) -> Result<Vec<Command>, ScriptError> {
    let RuleEvaluation::Direct(commands) = script.evaluate(
        event,
        Context {
            protagonist: &id("player"),
            facts: &BTreeMap::from([
                (id("flag"), Fact::Bool(true)),
                (id("score"), Fact::Integer(-1)),
                (id("person"), Fact::Id(id("friend"))),
            ]),
            relationships: &BTreeMap::from([(id("friend"), 7)]),
        },
    ) else {
        panic!("不含锚点的入口应直接求值");
    };
    commands
}

fn scheduled() -> Event {
    Event::ScheduledEvent {
        event: id("opening"),
        minute: Minute(4),
        source: None,
    }
}

#[test]
fn translates_both_event_shapes_and_all_commands() {
    let mut script = build_for_version(
        include_str!("../../../../tests/luau/fixtures/positive/script-api.luau"),
        4,
        false,
    )
    .unwrap();
    assert_eq!(
        eval(&mut script, &scheduled()).unwrap(),
        vec![
            Command::SetFact {
                fact: id("flag"),
                value: Fact::Bool(false),
            },
            Command::SetFact {
                fact: id("person"),
                value: Fact::Id(id("player")),
            },
            Command::SetFact {
                fact: id("score"),
                value: Fact::Integer(i32::MIN),
            },
            Command::AdjustFact {
                fact: id("score"),
                delta: i32::MAX,
            },
            Command::AdjustRelationship {
                person: id("friend"),
                delta: i32::MAX,
            },
            Command::ScheduleEvent {
                event: id("later"),
                minute: Minute(u32::MAX),
            },
            Command::OfferChoice {
                choice: id("decision"),
            },
        ]
    );
    let chosen = Event::ChoiceMade {
        event: id("later"),
        minute: Minute(u32::MAX),
        source: Some(id("opening")),
        choice: id("decision"),
        option: id("accept"),
    };
    assert_eq!(
        eval(&mut script, &chosen).unwrap(),
        vec![
            Command::RecordMoment {
                key: "entry.accepted".to_owned(),
            },
            Command::EndSession {
                key: "entry.ended".to_owned(),
            },
        ]
    );
}

#[test]
fn command_types_match_the_exhaustive_rust_protocol() {
    let declarations = include_str!("../../types/historia.d.luau");
    let command_union = declarations
        .split_once("export type HistoriaCommand =")
        .and_then(|(_, tail)| tail.split_once("export type HistoriaRule ="))
        .map(|(command_union, _)| command_union)
        .expect("historia.d.luau 必须声明 HistoriaCommand 和 HistoriaRule");

    let normalized = command_union
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let mut declared = normalized
        .split('|')
        .map(|variant| {
            let variant = variant
                .trim()
                .strip_prefix('{')
                .and_then(|variant| variant.strip_suffix('}'))
                .expect("HistoriaCommand 的每个成员必须是对象类型");
            let mut fields = variant.split(',').map(str::trim);
            let kind = fields
                .next()
                .and_then(|field| field.strip_prefix("kind: \"")?.strip_suffix('"'))
                .expect("命令成员必须以字符串字面量 kind 开始");
            let mut field_names = fields
                .map(|field| {
                    field
                        .split_once(':')
                        .map(|(name, _)| name.trim())
                        .expect("命令字段必须声明类型")
                })
                .collect::<Vec<_>>();
            field_names.sort_unstable();
            (kind, field_names)
        })
        .collect::<Vec<_>>();
    declared.sort_unstable_by_key(|(kind, _)| *kind);

    let rust = [
        Command::SetFact {
            fact: id("fact"),
            value: Fact::Bool(true),
        },
        Command::AdjustFact {
            fact: id("score"),
            delta: 1,
        },
        Command::AdjustRelationship {
            person: id("person"),
            delta: 0,
        },
        Command::ScheduleEvent {
            event: id("event"),
            minute: Minute(0),
        },
        Command::DrawEvent { pool: id("pool") },
        Command::OfferChoice {
            choice: id("choice"),
        },
        Command::RecordMoment { key: String::new() },
        Command::EndSession { key: String::new() },
    ];
    let mut actual = rust
        .iter()
        .map(|command| match command {
            Command::SetFact { fact: _, value: _ } => ("SetFact", vec!["fact", "value"]),
            Command::AdjustFact { fact: _, delta: _ } => ("AdjustFact", vec!["fact", "delta"]),
            Command::AdjustRelationship {
                person: _,
                delta: _,
            } => ("AdjustRelationship", vec!["person", "delta"]),
            Command::ScheduleEvent {
                event: _,
                minute: _,
            } => ("ScheduleEvent", vec!["event", "minute"]),
            Command::DrawEvent { pool: _ } => ("DrawEvent", vec!["pool"]),
            Command::OfferChoice { choice: _ } => ("OfferChoice", vec!["choice"]),
            Command::RecordMoment { key: _ } => ("RecordMoment", vec!["key"]),
            Command::EndSession { key: _ } => ("EndSession", vec!["key"]),
        })
        .map(|(kind, mut fields)| {
            fields.sort_unstable();
            (kind, fields)
        })
        .collect::<Vec<_>>();
    actual.sort_unstable_by_key(|(kind, _)| *kind);

    assert_eq!(declared, actual, "Rust 命令与 historia.d.luau 必须一一对应");
}

#[test]
fn isolates_globals_and_exposes_only_readonly_context_and_libraries() {
    let mut script = build(
        r#"
        entryCount = (entryCount or 0) + 1
        local calls = 0
        return function(event, context)
            assert(io == nil and os == nil and require == nil and loadstring == nil)
            assert(debug == nil and coroutine == nil and getfenv == nil)
            assert(math.random == nil and math.randomseed == nil)
            assert(not pcall(function() event.kind = "ChoiceMade" end))
            assert(not pcall(function() context.protagonist = "other" end))
            assert(not pcall(function() context.facts.flag = false end))
            assert(not pcall(function() context.relationships.friend = 0 end))
            assert(not pcall(function() math.abs = nil end))
            assert(not pcall(function() string.len = nil end))
            calls += 1
            return {{kind = "SetFact", fact = "score", value = entryCount * 10 + calls}}
        end
        "#,
    )
    .unwrap();
    let expected = vec![Command::SetFact {
        fact: id("score"),
        value: Fact::Integer(11),
    }];
    assert_eq!(eval(&mut script, &scheduled()).unwrap(), expected);
    assert_eq!(eval(&mut script, &scheduled()).unwrap(), expected);
}

#[test]
fn rejects_wrong_shapes_and_values_with_command_diagnostics() {
    for expression in [
        "nil",
        "{}, false",
        "{{kind='EndSession', key='ok'}, [3]={kind='EndSession', key='ok'}}",
        "{[0]={kind='EndSession', key='ok'}}",
        "{['1']={kind='EndSession', key='ok'}}",
        "{[1.5]={kind='EndSession', key='ok'}}",
        "{unrelated=true}",
        "setmetatable({}, {})",
        "{false}",
        "{setmetatable({kind='EndSession', key='ok'}, {})}",
        "{{kind='Unknown'}}",
        "{{kind='EndSession'}}",
        "{{kind='EndSession', key='ok', extra=true}}",
        "{{kind='EndSession', key=42}}",
        r#"{{kind='EndSession', key="\xff"}}"#,
        "{{kind='OfferChoice', choice='invalid id'}}",
        "{{kind='AdjustRelationship', person='friend', delta='1'}}",
        "{{kind='AdjustRelationship', person='friend', delta=-2147483649}}",
        "{{kind='AdjustRelationship', person='friend', delta=1.25}}",
        "{{kind='ScheduleEvent', event='later', minute=0/0}}",
        "{{kind='ScheduleEvent', event='later', minute=math.huge}}",
        "{{kind='ScheduleEvent', event='later', minute=-1}}",
        "{{kind='ScheduleEvent', event='later', minute=4294967296}}",
        "{{kind='SetFact', fact='flag', value={}}}",
    ] {
        let mut script = build(&format!("return function() return {expression} end")).unwrap();
        let error = eval(&mut script, &scheduled()).unwrap_err();
        assert_eq!(error.phase, ScriptPhase::Decode, "{expression}: {error}");
        assert_eq!(error.package, id("sample"));
        assert_eq!(error.entry_path, Path::new(ENTRY_PATH));
        assert_eq!(error.event, Some(id("opening")));
    }
}

#[test]
fn reports_compile_and_runtime_lines() {
    let error = build("\nreturn function(\n").err().unwrap();
    assert_eq!(error.phase, ScriptPhase::Compile);
    assert!(error.line.is_some());
    assert_eq!(error.event, None);

    let error = build("return false").err().unwrap();
    assert_eq!(error.phase, ScriptPhase::Entry);

    let mut script = build("return function()\n    error('failure')\nend").unwrap();
    let error = eval(&mut script, &scheduled()).unwrap_err();
    assert_eq!(error.phase, ScriptPhase::Evaluate);
    assert_eq!(error.line, Some(2), "{error}");
}

#[test]
fn enforces_entry_and_callback_interrupt_budgets_even_inside_protected_calls() {
    let error = build("while true do end").err().unwrap();
    assert_eq!(error.phase, ScriptPhase::Budget);

    let mut script = build(
        r#"
        return function(event)
            if event.event == "opening" then
                pcall(function() while true do end end)
            end
            return {}
        end
        "#,
    )
    .unwrap();
    let error = eval(&mut script, &scheduled()).unwrap_err();
    assert_eq!(error.phase, ScriptPhase::Budget);

    eval(
        &mut script,
        &Event::ScheduledEvent {
            event: id("retry"),
            minute: Minute(5),
            source: Some(id("opening")),
        },
    )
    .unwrap();
}

#[test]
fn enforces_memory_and_output_budgets_and_recovers_the_vm() {
    let mut script = build(&format!(
        r#"
        return function(event)
            if event.event == "opening" then
                pcall(function()
                    retained = string.rep("x", 1024 * 1024)
                    return string.rep("x", {MEMORY_LIMIT})
                end)
            elseif event.event == "excess" then
                return table.create({}, {{kind="EndSession", key="ok"}})
            end
            return {{}}
        end
        "#,
        MAX_COMMANDS_PER_EVENT + 1
    ))
    .unwrap();
    for event in ["opening", "excess"] {
        let error = eval(
            &mut script,
            &Event::ScheduledEvent {
                event: id(event),
                minute: Minute(4),
                source: None,
            },
        )
        .unwrap_err();
        assert_eq!(error.phase, ScriptPhase::Budget, "{event}: {error}");
    }

    assert!(
        eval(
            &mut script,
            &Event::ScheduledEvent {
                event: id("retry"),
                minute: Minute(5),
                source: None,
            },
        )
        .unwrap()
        .is_empty()
    );
}

#[test]
fn repeated_assembly_shares_only_matching_standard_bytecode() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scenarios/verification");
    let mut scenario = crate::load_scene_named(&root, Some("letter")).expect("加载来信");
    scenario.source = "return function(".to_owned();
    let error = Script::new(&scenario)
        .err()
        .expect("首次编译应拒绝语法错误");
    assert_eq!(error.phase, ScriptPhase::Compile);

    scenario.source = "return function()\n    return {}\nend".to_owned();
    let first = Script::new(&scenario).expect("修复后能编译");
    let second = Script::new(&scenario.clone()).expect("从副本重新装配");
    assert!(
        Arc::ptr_eq(&first.bytecode, &second.bytecode),
        "相同源码应复用字节码"
    );
    assert!(
        !Rc::ptr_eq(&first.remaining, &second.remaining),
        "执行预算应独立"
    );
    assert!(first.coverage().is_empty());

    let covered = Script::with_coverage(&scenario).expect("覆盖率单独编译");
    assert_eq!(covered.coverage().get(&2), Some(&0));
    assert!(
        !Arc::ptr_eq(&first.bytecode, &covered.bytecode),
        "插桩字节码应隔离"
    );

    let mut edited = scenario.clone();
    edited.source = "return function(".to_owned();
    let error = Script::new(&edited).err().expect("修改后应重新编译");
    assert_eq!(error.phase, ScriptPhase::Compile);
    assert_eq!(error.entry_path, edited.entry_path);
    edited.source = "error('modified entry')".to_owned();
    let error = Script::new(&edited).err().expect("应执行修改过的入口");
    assert_eq!(error.phase, ScriptPhase::Entry);
    assert!(error.to_string().contains("modified entry"), "{error}");

    let original = Script::new(&scenario).expect("原始入口仍可装配");
    assert!(
        Arc::ptr_eq(&first.bytecode, &original.bytecode),
        "修改副本不能覆盖原缓存"
    );
}

#[test]
fn coverage_merges_true_vm_hits_and_tracks_unreached_lines() {
    let mut script = build_for_version(
        "return function(event)\n    if event.event == 'unreached' then\n        return {}\n    end\n    return {}\nend",
        2,
        true,
    )
    .unwrap();
    assert_eq!(script.coverage().get(&5), Some(&0));
    eval(&mut script, &scheduled()).unwrap();
    eval(&mut script, &scheduled()).unwrap();
    assert_eq!(script.coverage().get(&3), Some(&0));
    assert_eq!(script.coverage().get(&5), Some(&2));
}

#[test]
fn reference_values_have_stable_text_in_distinct_vms() {
    let source = "return function() error(tostring({}) .. ':' .. tostring(function() end)) end";
    let mut first = build(source).expect("first validation");
    let mut second = build(source).expect("second validation");
    let first = eval(&mut first, &scheduled()).expect_err("script reports a deliberate error");
    let second = eval(&mut second, &scheduled()).expect_err("script reports a deliberate error");
    assert_eq!(first.to_string(), second.to_string());
    assert!(first.to_string().contains("<table>:<function>"));
}

#[test]
fn reference_diagnostics_normalize_native_formatting_and_keep_explicit_tostring() {
    for api_version in [1, 2, 3] {
        let source = "return function() local name = tostring(setmetatable({}, {__tostring = function() return 'story.ending' end})); return {{kind = 'EndSession', key = name}} end";
        let mut script = build_for_version(source, api_version, false)
            .expect("compile custom string conversion");
        assert_eq!(
            eval(&mut script, &scheduled()).expect("custom string conversion"),
            [Command::EndSession {
                key: "story.ending".to_owned()
            }]
        );
    }
    let source = "return function() error(string.format('%*', {})) end";
    let mut first = build(source).expect("first validation");
    let mut second = build(source).expect("second validation");
    let first = eval(&mut first, &scheduled()).expect_err("first failure");
    let second = eval(&mut second, &scheduled()).expect_err("second failure");
    assert_eq!(first.to_string(), second.to_string());
    assert!(first.to_string().contains("table: <reference>"));
    let detail = first.technical_detail();
    assert_eq!(detail, second.technical_detail());
    assert!(detail.starts_with("sample · "));
    assert!(detail.contains(ENTRY_PATH));
    assert!(detail.contains("table: <reference>"));
}

#[test]
fn decodes_draw_event_since_api_version_two() {
    let source = "return function() return {{kind = 'DrawEvent', pool = 'weather'}} end";
    for api_version in [2, 3] {
        let mut script =
            build_for_version(source, api_version, false).expect("compile compatible script");
        assert_eq!(
            eval(&mut script, &scheduled()).expect("decode DrawEvent"),
            vec![Command::DrawEvent {
                pool: id("weather"),
            }]
        );
    }

    let mut v1 = build_for_version(source, 1, false).expect("compile api_version 1 script");
    let error = eval(&mut v1, &scheduled()).expect_err("reject DrawEvent on api_version 1");
    assert_eq!(error.phase, ScriptPhase::Decode);
    assert!(
        error
            .to_string()
            .contains("DrawEvent requires api_version = 2"),
        "{error}"
    );
}

#[test]
fn decodes_adjust_fact_since_api_version_four() {
    let source = "return function() return {{kind = 'AdjustFact', fact = 'score', delta = -5}} end";
    let mut v4 = build_for_version(source, 4, false).expect("compile api_version 4 script");
    assert_eq!(
        eval(&mut v4, &scheduled()).expect("decode AdjustFact"),
        vec![Command::AdjustFact {
            fact: id("score"),
            delta: -5,
        }]
    );

    for api_version in [1, 2, 3] {
        let mut legacy =
            build_for_version(source, api_version, false).expect("compile older api_version");
        let error = eval(&mut legacy, &scheduled()).expect_err("reject AdjustFact before v4");
        assert_eq!(error.phase, ScriptPhase::Decode);
        assert!(
            error
                .to_string()
                .contains("AdjustFact requires api_version = 4"),
            "api_version {api_version}: {error}"
        );
    }

    for invalid in [
        "{{kind='AdjustFact', fact='score', delta='1'}}",
        "{{kind='AdjustFact', fact='score', delta=-2147483649}}",
        "{{kind='AdjustFact', fact='score', delta=2147483648}}",
        "{{kind='AdjustFact', fact='score', delta=1.5}}",
        "{{kind='AdjustFact', fact='score', delta=1, extra=true}}",
    ] {
        let mut script =
            build_for_version(&format!("return function() return {invalid} end"), 4, false)
                .expect("compile invalid AdjustFact");
        let error = eval(&mut script, &scheduled()).expect_err(invalid);
        assert_eq!(error.phase, ScriptPhase::Decode, "{invalid}: {error}");
    }
}

#[test]
fn rejects_command_text_exceeding_output_budget() {
    let source = r#"
        local chunk = string.rep("a", 1024 * 1024)
        return function()
            return table.create(9, { kind = "RecordMoment", key = chunk })
        end
    "#;
    let mut script = build(source).expect("compile output text budget script");
    let error = eval(&mut script, &scheduled()).expect_err("exceed OUTPUT_TEXT_BYTES");
    assert_eq!(error.phase, ScriptPhase::Budget, "{error}");
    assert!(
        error.to_string().contains("命令文本总字节数超过限制"),
        "{error}"
    );
}

#[test]
fn formats_nested_entry_paths_with_forward_slashes() {
    let nested_entry = Path::new("scenes")
        .join("story")
        .join("rules")
        .join("main.luau");
    let error = Script::build(
        &id("sample"),
        &nested_entry,
        "return function(",
        2,
        Arc::default(),
        Compilation::Standard(&EntryCache::default()),
    )
    .err()
    .expect("invalid syntax should fail");
    assert!(
        error
            .technical_detail()
            .starts_with("sample · scenes/story/rules/main.luau:1\n"),
        "{}",
        error.technical_detail()
    );
    assert!(
        error
            .to_string()
            .starts_with("剧本 sample 的 scenes/story/rules/main.luau（第 1 行）"),
        "{error}"
    );
}
