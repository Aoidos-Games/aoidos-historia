//! 验证上下文缓存不会改变脚本可观察到的会话状态。

use std::collections::BTreeSet;

use historia_core::{ApplyError, DomainError, Intent, Schedule, Session, TriggerRules, World};

use super::*;

fn world(facts: BTreeMap<Id, Fact>, schedule: &[(&str, u32)]) -> World {
    World {
        protagonist: id("player"),
        people: BTreeSet::from([id("player"), id("friend"), id("other"), id("new")]),
        facts,
        relationships: BTreeMap::from([(id("friend"), 1)]),
        events: BTreeSet::from([id("open"), id("later")]),
        choices: BTreeMap::new(),
        messages: BTreeSet::new(),
        schedule: schedule
            .iter()
            .map(|(event, minute)| Schedule {
                event: id(event),
                minute: Minute(*minute),
            })
            .collect(),
    }
}

fn facts() -> BTreeMap<Id, Fact> {
    BTreeMap::from([
        (id("flag"), Fact::Bool(false)),
        (id("score"), Fact::Integer(1)),
        (id("person"), Fact::Id(id("friend"))),
    ])
}

#[test]
fn observes_latest_writes_and_relationships_within_one_intent() {
    let source = r#"
        return function(event, context)
            if event.event == "open" then
                return {
                    {kind = "SetFact", fact = "flag", value = true},
                    {kind = "SetFact", fact = "flag", value = false},
                    {kind = "SetFact", fact = "score", value = 10},
                    {kind = "SetFact", fact = "score", value = 11},
                    {kind = "AdjustFact", fact = "score", delta = 2},
                    {kind = "SetFact", fact = "person", value = "other"},
                    {kind = "AdjustRelationship", person = "friend", delta = 4},
                    {kind = "AdjustRelationship", person = "new", delta = 2},
                }
            end
            assert(rawget(context.facts, "flag") == false)
            assert(rawget(context.facts, "score") == 13)
            assert(rawget(context.facts, "person") == "other")
            assert(rawget(context.relationships, "friend") == 5)
            assert(rawget(context.relationships, "new") == 2)
            assert(not pcall(function() rawset(context.facts, "flag", true) end))
            assert(not pcall(function() rawset(context.relationships, "friend", 0) end))
            local found = {}
            for key, value in pairs(context.facts) do found[key] = value end
            assert(found.flag == false and found.score == 13 and found.person == "other")
            return {{kind = "SetFact", fact = "score", value = context.facts.score + 1}}
        end
    "#;
    let mut script = build_for_version(source, 4, false).expect("编译缓存回归脚本");
    let mut session = Session::new(world(facts(), &[("open", 1), ("later", 1)])).expect("创建会话");

    session
        .apply(Intent::AdvanceTo(Minute(1)), &mut script)
        .expect("两个事件读取有序写入结果");
    assert_eq!(session.snapshot().facts[&id("score")], Fact::Integer(14));
    assert_eq!(session.snapshot().facts[&id("flag")], Fact::Bool(false));
    assert_eq!(
        session.snapshot().facts[&id("person")],
        Fact::Id(id("other"))
    );
    assert_eq!(session.snapshot().relationships[&id("friend")], 5);
    assert_eq!(session.snapshot().relationships[&id("new")], 2);

    // 在同一 VM 对比全量装配和增量刷新后的实际键序，不假定某种固定的散列顺序。
    let (facts, relationships) = script.context_cache.as_ref().unwrap().tables();
    let protagonist = id("player");
    let input = Input::Direct(Context {
        protagonist: &protagonist,
        facts: &session.snapshot().facts,
        relationships: &session.snapshot().relationships,
    });
    let (full, _) = input.table(&script.lua).unwrap();
    let keys = |table: Table| {
        table
            .pairs::<String, Value>()
            .map(|pair| pair.unwrap().0)
            .collect::<Vec<_>>()
    };
    assert_eq!(keys(facts), keys(full.raw_get("facts").unwrap()));
    assert_eq!(
        keys(relationships),
        keys(full.raw_get("relationships").unwrap())
    );
}

#[test]
fn keeps_contexts_separate_across_intents_sessions_and_restore() {
    let source = r#"
        return function(_, context)
            return {
                {kind = "SetFact", fact = "score", value = context.facts.score + 1},
                {kind = "AdjustRelationship", person = "friend", delta = 1},
            }
        end
    "#;
    let mut script = build_for_version(source, 4, false).expect("编译缓存回归脚本");
    let first_world = world(
        BTreeMap::from([(id("score"), Fact::Integer(5))]),
        &[("open", 1), ("later", 2)],
    );
    let mut first = Session::new(first_world.clone()).expect("创建第一个会话");
    let mut other = Session::new(world(
        BTreeMap::from([(id("score"), Fact::Integer(50))]),
        &[("open", 1)],
    ))
    .expect("创建另一个会话");

    first
        .apply(Intent::AdvanceTo(Minute(1)), &mut script)
        .expect("推进第一个会话");
    assert_eq!(first.snapshot().facts[&id("score")], Fact::Integer(6));
    assert_eq!(first.snapshot().relationships[&id("friend")], 2);
    let saved = first.checkpoint();
    let mut restored = Session::restore(first_world, TriggerRules::default(), saved)
        .expect("恢复第一个会话检查点");

    other
        .apply(Intent::AdvanceTo(Minute(1)), &mut script)
        .expect("推进另一个会话");
    assert_eq!(other.snapshot().facts[&id("score")], Fact::Integer(51));
    assert_eq!(other.snapshot().relationships[&id("friend")], 2);
    restored
        .apply(Intent::AdvanceTo(Minute(2)), &mut script)
        .expect("推进恢复后的会话");
    assert_eq!(restored.snapshot().facts[&id("score")], Fact::Integer(7));
    assert_eq!(restored.snapshot().relationships[&id("friend")], 3);
}

#[test]
fn failed_session_intent_does_not_leave_context_values_for_script_retry() {
    let mut script = build_for_version(
        r#"
            return function(event, context)
                if event.event == "open" then
                    assert(context.facts.flag == false)
                    assert(not pcall(function() rawset(context.facts, "flag", true) end))
                    return {
                        {kind = "SetFact", fact = "flag", value = true},
                        {kind = "ScheduleEvent", event = "later", minute = 1},
                    }
                end
                if context.facts.flag then return {{kind = "AdjustFact", fact = "missing", delta = 1}} end
                return {{kind = "SetFact", fact = "flag", value = false}}
            end
        "#,
        4,
        false,
    )
    .expect("编译缓存回归脚本");
    let mut session = Session::new(world(facts(), &[("open", 1)])).expect("创建会话");
    let before = session.checkpoint();

    for attempt in 1..=2 {
        let error = session
            .apply(Intent::AdvanceTo(Minute(1)), &mut script)
            .expect_err("失败的意图应整体回滚");
        assert!(
            matches!(
                error,
                ApplyError::InvalidCommand {
                    event,
                    position: 1,
                    error: DomainError::UnknownFact(fact),
                } if event == id("later") && fact == id("missing")
            ),
            "第 {attempt} 次重试应得到相同领域错误"
        );
        assert_eq!(
            session.checkpoint(),
            before,
            "第 {attempt} 次重试后检查点应恢复"
        );
    }
}

#[test]
fn consecutive_intents_refresh_the_same_tables_and_direct_calls_discard_them() {
    let mut script = build_for_version(
        r#"
        return function(event, context)
            if event.event == "open" then
                return {
                    {kind = "AdjustFact", fact = "score", delta = 3},
                    {kind = "AdjustRelationship", person = "friend", delta = -1},
                }
            elseif event.event == "later" then
                assert(context.facts.score == 4)
                assert(context.relationships.friend == 0)
                assert(table.isfrozen(context))
                assert(table.isfrozen(context.facts))
                assert(table.isfrozen(context.relationships))
            else
                assert(context.facts.score == -1)
                assert(context.relationships.friend == 7)
            end
            return {}
        end
    "#,
        4,
        true,
    )
    .unwrap();
    let mut session = Session::new(world(facts(), &[("open", 1), ("later", 3)])).unwrap();
    session
        .apply(Intent::AdvanceTo(Minute(1)), &mut script)
        .unwrap();
    let first = script.context_cache.as_ref().unwrap().tables();
    session
        .apply(Intent::AdvanceTo(Minute(2)), &mut script)
        .unwrap();
    session
        .apply(Intent::AdvanceTo(Minute(3)), &mut script)
        .unwrap();
    assert_eq!(first, script.context_cache.as_ref().unwrap().tables());
    assert_eq!(eval(&mut script, &scheduled()).unwrap(), Vec::new());
    assert!(script.context_cache.is_none());
}

#[test]
fn switching_vms_rebuilds_after_missing_an_event() {
    let source = r#"
        return function(event, context)
            if event.minute == 3 then assert(context.facts.score == 9) end
            if event.minute == 1 then return {{kind="SetFact", fact="score", value=9}} end
            return {}
        end
    "#;
    let mut first = build(source).unwrap();
    let mut other = build(source).unwrap();
    let mut session =
        Session::new(world(facts(), &[("open", 1), ("later", 2), ("later", 3)])).unwrap();
    session
        .apply(Intent::AdvanceTo(Minute(1)), &mut first)
        .unwrap();
    session
        .apply(Intent::AdvanceTo(Minute(2)), &mut other)
        .unwrap();
    session
        .apply(Intent::AdvanceTo(Minute(3)), &mut first)
        .unwrap();
}

#[test]
fn failed_callback_or_decode_drops_the_uncommitted_tables() {
    for (failure, phase) in [
        ("error('中止')", ScriptPhase::Evaluate),
        ("return {{kind='Unknown'}}", ScriptPhase::Decode),
    ] {
        let mut script = build(&format!(
            r#"
            return function(event, context)
                if event.event == "open" then
                    assert(context.facts.score == 1)
                    return {{{{kind="SetFact", fact="score", value=5}}}}
                end
                assert(context.facts.score == 5)
                {failure}
            end
        "#
        ))
        .unwrap();
        let mut session = Session::new(world(facts(), &[("open", 1), ("later", 2)])).unwrap();
        let before = session.checkpoint();
        for _ in 0..2 {
            let result = session.apply(Intent::AdvanceTo(Minute(2)), &mut script);
            let Err(ApplyError::Rules { event, error }) = result else {
                panic!("失败的回调应报告规则错误，实际为 {result:?}")
            };
            assert_eq!(event, id("later"));
            assert_eq!(error.phase, phase);
            assert!(script.context_cache.is_none());
            assert_eq!(session.checkpoint(), before);
        }
    }
}

#[test]
fn entry_memory_error_is_reported_if_releasing_the_cache_is_insufficient() {
    let mut script = build(
        r#"
        local scratch = buffer.create(512 * 1024)
        assert(buffer.len(scratch) == 512 * 1024)
        return function() return {{kind="AdjustRelationship", person="friend", delta=1}} end
    "#,
    )
    .unwrap();
    let mut session = Session::new(world(facts(), &[("open", 1), ("later", 2)])).unwrap();
    session
        .apply(Intent::AdvanceTo(Minute(1)), &mut script)
        .unwrap();
    let saved = session.checkpoint();
    assert!(script.context_cache.is_some());
    script.lua.gc_collect().unwrap();
    let limit = script
        .lua
        .set_memory_limit(script.lua.used_memory() + 128 * 1024)
        .unwrap();
    let result = session.apply(Intent::AdvanceTo(Minute(2)), &mut script);
    script.lua.set_memory_limit(limit).unwrap();
    let Err(ApplyError::Rules { event, error }) = result else {
        panic!("释放小表后入口仍应超限，实际为 {result:?}");
    };
    assert_eq!(event, id("later"));
    assert_eq!(error.phase, ScriptPhase::Budget);
    assert!(script.context_cache.is_none());
    assert_eq!(session.checkpoint(), saved);
    session
        .apply(Intent::AdvanceTo(Minute(2)), &mut script)
        .unwrap();
    assert_eq!(session.snapshot().relationships[&id("friend")], 3);
}

#[test]
#[ignore = "本地检查接近 8 MiB 预算的关系表，不在常规测试中构造大规模会话"]
fn growing_relationships_within_the_vm_memory_budget() {
    for temporary_bytes in [0, 3 * 1024 * 1024] {
        verify_relationship_growth(temporary_bytes);
    }
}

fn verify_relationship_growth(temporary_bytes: usize) {
    let source = r#"
        local scratch = buffer.create(SCRATCH_BYTES)
        assert(buffer.len(scratch) == SCRATCH_BYTES)
        return function(event, context)
            if event.event == "open" then
                assert(context.relationships.new == nil)
                return {{kind = "AdjustRelationship", person = "new", delta = 7}}
            end
            assert(context.relationships.new == 7)
            assert(context.relationships.friend == 1)
            assert(context.relationships["r" .. string.rep("0", 99) .. "32000"] == 32000)
            return {}
        end
        "#
    .replace("SCRATCH_BYTES", &temporary_bytes.to_string());
    let mut script = build_for_version(&source, 4, false).unwrap();
    eprintln!("入口临时分配 {temporary_bytes} B");
    let mut input = world(facts(), &[("open", 1), ("later", 2)]);
    // 32 001 个长标识让未回收的旧表与临时对象足以干扰下一次装配。
    for i in 0..=32_000 {
        let person = id(&format!("r{i:0104}"));
        input.people.insert(person.clone());
        input.relationships.insert(person, i);
    }
    let mut session = Session::new(input.clone()).unwrap();
    session
        .apply(Intent::AdvanceTo(Minute(1)), &mut script)
        .expect("首次装配");
    let saved = session.checkpoint();
    eprintln!("首次回调后 VM 已用 {} B", script.lua.used_memory());
    session
        .apply(Intent::AdvanceTo(Minute(2)), &mut script)
        .expect("加入一条关系后重新求值");
    eprintln!("新增关系后 VM 已用 {} B", script.lua.used_memory());
    assert_eq!(session.snapshot().relationships[&id("new")], 7);
    let mut restored = Session::restore(input, TriggerRules::default(), saved).unwrap();
    restored
        .apply(Intent::AdvanceTo(Minute(2)), &mut script)
        .expect("恢复后从完整状态装配");
    assert_eq!(restored.checkpoint(), session.checkpoint());
}
