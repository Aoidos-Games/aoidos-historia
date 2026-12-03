//! 运行实际 Luau 字节码，验证宿主边界及失败后的恢复。

#![allow(clippy::unwrap_used)]

use std::path::Path;

use historia_core::{Fact, MAX_COMMANDS_PER_EVENT, Minute};

use super::*;

const ENTRY_PATH: &str = "rules/main.luau";

fn id(value: &str) -> Id {
    Id::new(value).unwrap()
}

fn build(source: &str) -> Result<Script, ScriptError> {
    Script::build(&id("sample"), Path::new(ENTRY_PATH), source, false)
}

fn eval(script: &mut Script, event: &Event) -> Result<Vec<Command>, ScriptError> {
    script.evaluate(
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
    )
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
    let mut script = build(
        r#"
        return function(event, context)
            assert(context.protagonist == "player")
            assert(context.facts.person == "friend" and context.facts.flag == true)
            assert(context.facts.score == -1 and context.facts.absent == nil)
            assert(context.relationships.friend == 7)
            if event.kind == "ScheduledEvent" then
                assert(event.event == "opening" and event.minute == 4 and event.source == nil)
                assert(event.choice == nil and event.option == nil)
                return {
                    {kind = "SetFact", fact = "flag", value = false},
                    {kind = "SetFact", fact = "person", value = "player"},
                    {kind = "SetFact", fact = "score", value = -2147483648},
                    {kind = "AdjustRelationship", person = "friend", delta = 2147483647},
                    {kind = "ScheduleEvent", event = "later", minute = 4294967295},
                    {kind = "OfferChoice", choice = "decision"},
                }
            end
            assert(event.kind == "ChoiceMade" and event.event == "later")
            assert(event.source == "opening" and event.minute == 4294967295)
            assert(event.choice == "decision" and event.option == "accept")
            return {
                {kind = "RecordMoment", key = "entry.accepted"},
                {kind = "EndSession", key = "entry.ended"},
            }
        end
        "#,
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
fn coverage_merges_true_vm_hits_and_tracks_unreached_lines() {
    let mut script = Script::build(
        &id("sample"),
        Path::new(ENTRY_PATH),
        "return function(event)\n    if event.event == 'unreached' then\n        return {}\n    end\n    return {}\nend",
        true,
    )
    .unwrap();
    assert_eq!(script.coverage().get(&5), Some(&0));
    eval(&mut script, &scheduled()).unwrap();
    eval(&mut script, &scheduled()).unwrap();
    assert_eq!(script.coverage().get(&3), Some(&0));
    assert_eq!(script.coverage().get(&5), Some(&2));
}
