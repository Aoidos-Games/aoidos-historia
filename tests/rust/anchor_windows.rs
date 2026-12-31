//! 无窗口运行虚构渡口剧本，验证锚点边界、事务和恢复。

use std::error::Error;
use std::fs;
use std::path::Path;

use historia_core::{
    ApplyError, Command, DomainError, Event, Fact, Id, Intent, MAX_COMMANDS_PER_EVENT, Minute,
    Phase, Session, TraceStep,
};
use historia_luau::{RunReport, RunStop, Script, ScriptPhase, load, run_scenario};

#[path = "fixtures/scenario_package.rs"]
mod scenario_package;

use scenario_package::ScenarioPackage;

const SEED: u64 = 0;

fn fixture() -> &'static Path {
    Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/luau/fixtures/positive/packages/anchor-window"
    ))
}

fn stamp_or_redirect(session: &Session, option: &str) -> Result<Intent, Box<dyn Error>> {
    let Phase::AwaitingChoice {
        instance,
        choice,
        options,
    } = &session.snapshot().phase
    else {
        return Err("渡口剧本应在窗口内等待通行证选择".into());
    };
    assert_eq!(choice.as_str(), "permit");
    assert_eq!(options, &[Id::new("redirect")?, Id::new("stamp")?]);
    Ok(Intent::Choose {
        instance: *instance,
        option: Id::new(option)?,
    })
}

fn timeline(session: &Session) -> Vec<(u32, &str)> {
    session
        .snapshot()
        .timeline
        .iter()
        .map(|moment| (moment.minute.0, moment.key.as_str()))
        .collect()
}

#[track_caller]
fn assert_permit_status(session: &Session, expected: &str) -> Result<(), DomainError> {
    assert_eq!(
        session.snapshot().facts.get(&Id::new("permit_status")?),
        Some(&Fact::Id(Id::new(expected)?))
    );
    Ok(())
}

#[test]
fn a_headless_run_reports_the_committed_choice_and_actual_callback() -> Result<(), Box<dyn Error>> {
    let scenario = load(fixture())?;
    let report = run_scenario(&scenario, SEED, &["stamp"]);
    assert!(
        matches!(report.stop, RunStop::Exhausted),
        "{:?}",
        report.stop
    );
    assert_logged_stamp(&report, true)?;
    Ok(())
}

#[track_caller]
fn assert_logged_stamp(report: &RunReport<'_>, committed: bool) -> Result<(), Box<dyn Error>> {
    let choice_index = report
        .events
        .iter()
        .position(|step| step.choice.as_deref() == Some("permit"))
        .ok_or("试跑应记录锚点选择")?;
    let parent = &report.events[choice_index];
    assert_eq!(parent.event, "offer-permit");
    assert_eq!(parent.option.as_deref(), Some("stamp"));
    assert_eq!(parent.minute, 6);
    assert_eq!(parent.committed, committed);
    let callback = report
        .events
        .get(choice_index + 1)
        .ok_or("选择之后应记录结局回调")?;
    assert_eq!(callback.event, "approve-permit");
    assert_eq!(callback.source.as_deref(), Some("offer-permit"));
    assert_eq!(callback.minute, parent.minute);
    assert_eq!(callback.choice, None);
    assert_eq!(callback.committed, committed);
    Ok(())
}

#[test]
fn an_anchor_choice_commits_each_authored_outcome_once() -> Result<(), Box<dyn Error>> {
    let scenario = load(fixture())?;
    for (option, outcome, remaining, moments) in [
        (
            "stamp",
            "approve-permit",
            0,
            &[(6, "moment.approved"), (6, "moment.notice")][..],
        ),
        ("redirect", "redirect-ferry", 1, &[(6, "moment.redirected")]),
    ] {
        let mut session = scenario.new_session(SEED)?;
        let mut script = Script::new(&scenario)?;
        session.apply(Intent::AdvanceTo(Minute(2)), &mut script)?;
        assert_eq!(session.snapshot().phase, Phase::Running);
        assert_permit_status(&session, "offer-permit")?;
        assert!(timeline(&session).is_empty());

        // 推进目标跨过关闭时间时，也先停在窗口内的交互上。
        session.apply(Intent::AdvanceTo(Minute(14)), &mut script)?;
        assert_eq!(session.snapshot().minute, Minute(6));
        let choose = stamp_or_redirect(&session, option)?;
        session.apply(choose.clone(), &mut script)?;
        assert_permit_status(&session, outcome)?;
        assert_eq!(
            session.snapshot().facts.get(&Id::new("permits_left")?),
            Some(&Fact::Integer(remaining)),
        );
        assert_eq!(timeline(&session), &moments[..1]);

        let committed = session.checkpoint();
        assert!(matches!(
            session.apply(choose, &mut script),
            Err(ApplyError::Domain(DomainError::ChooseUnavailable))
        ));
        assert_eq!(session.checkpoint(), committed);

        session.apply(Intent::AdvanceTo(Minute(14)), &mut script)?;
        assert_eq!(session.snapshot().minute, Minute(14));
        assert_eq!(session.snapshot().phase, Phase::Running);
        assert_eq!(session.checkpoint().next_choice, committed.next_choice);
        assert_permit_status(&session, outcome)?;
        assert_eq!(timeline(&session), moments);
    }
    Ok(())
}

#[test]
fn an_opening_minute_offer_is_already_eligible() -> Result<(), Box<dyn Error>> {
    let scratch = ScenarioPackage::copy(fixture(), "historia anchor fixture", "main")?;
    scratch.replace("world.toml", "minute = 6", "minute = 4")?;
    let scenario = load(scratch.path())?;
    let mut session = scenario.new_session(SEED)?;
    let mut script = Script::new(&scenario)?;

    session.apply(Intent::AdvanceTo(Minute(4)), &mut script)?;
    assert_eq!(session.snapshot().minute, Minute(4));
    let redirect = stamp_or_redirect(&session, "redirect")?;
    session.apply(redirect, &mut script)?;
    assert_eq!(timeline(&session), [(4, "moment.redirected")]);
    Ok(())
}

#[test]
fn a_punctual_anchor_only_offers_at_its_nominal_minute() -> Result<(), Box<dyn Error>> {
    let scratch = ScenarioPackage::copy(fixture(), "historia anchor fixture", "main")?;
    scratch.replace(
        "anchors.toml",
        "window = { opens = 4, closes = 10, nominal = 6 }",
        "window = { opens = 6, closes = 7, nominal = 6 }",
    )?;
    let scenario = load(scratch.path())?;
    let mut on_time = scenario.new_session(SEED)?;
    let mut script = Script::new(&scenario)?;
    on_time.apply(Intent::AdvanceTo(Minute(6)), &mut script)?;
    assert_eq!(on_time.snapshot().minute, Minute(6));
    let redirect = stamp_or_redirect(&on_time, "redirect")?;
    on_time.apply(redirect, &mut script)?;
    on_time.apply(Intent::AdvanceTo(Minute(7)), &mut script)?;
    assert_permit_status(&on_time, "redirect-ferry")?;
    assert_eq!(timeline(&on_time), [(6, "moment.redirected")]);

    scratch.replace("world.toml", "minute = 6", "minute = 7")?;
    let late_scenario = load(scratch.path())?;
    let mut late = late_scenario.new_session(SEED)?;
    let mut late_script = Script::new(&late_scenario)?;
    let next_choice = late.checkpoint().next_choice;
    late.apply(Intent::AdvanceTo(Minute(6)), &mut late_script)?;
    assert_eq!(late.snapshot().phase, Phase::Running);
    assert!(timeline(&late).is_empty());

    let mut trace = Vec::new();
    late.apply_traced(Intent::AdvanceTo(Minute(7)), &mut late_script, &mut trace)?;
    let late_offer = trace.last().ok_or("迟到的介入事件应进入轨迹")?;
    assert_eq!(
        late_offer.event,
        Event::ScheduledEvent {
            event: Id::new("offer-permit")?,
            minute: Minute(7),
            source: None,
        }
    );
    assert_eq!(late_offer.commands.as_deref(), Some(&[][..]));
    assert_eq!(late.snapshot().phase, Phase::Running);
    assert_eq!(late.checkpoint().next_choice, next_choice);
    assert_permit_status(&late, "miss-ferry")?;
    assert_eq!(timeline(&late), [(7, "moment.missed")]);
    Ok(())
}

#[test]
fn a_closing_minute_offer_leaves_only_the_missed_outcome() -> Result<(), Box<dyn Error>> {
    let scratch = ScenarioPackage::copy(fixture(), "historia anchor fixture", "main")?;
    scratch.replace("world.toml", "minute = 6", "minute = 11")?;
    scratch.replace("world.toml", "minute = 8", "minute = 13")?;
    let scenario = load(scratch.path())?;
    let mut session = scenario.new_session(SEED)?;
    let mut script = Script::new(&scenario)?;
    session.apply(Intent::AdvanceTo(Minute(9)), &mut script)?;
    assert_eq!(session.snapshot().phase, Phase::Running);
    assert!(timeline(&session).is_empty());

    let mut trace = Vec::new();
    session.apply_traced(Intent::AdvanceTo(Minute(10)), &mut script, &mut trace)?;
    assert_eq!(session.snapshot().phase, Phase::Running);
    assert_permit_status(&session, "miss-ferry")?;
    assert_eq!(timeline(&session), [(10, "moment.missed")]);
    let closing_offer = trace.iter().find(|step| {
        matches!(
            &step.event,
            Event::ScheduledEvent { event, minute: Minute(10), .. }
                if event.as_str() == "offer-permit"
        )
    });
    assert_eq!(
        closing_offer.and_then(|step| step.commands.as_deref()),
        Some(&[][..]),
        "关闭分钟的介入事件到达时不产生命令",
    );

    let missed = session.checkpoint();
    session.apply(Intent::AdvanceTo(Minute(14)), &mut script)?;
    assert_eq!(session.snapshot().phase, Phase::Running);
    assert_eq!(session.checkpoint().next_choice, missed.next_choice);
    assert_eq!(session.snapshot().facts, missed.snapshot.facts);
    assert_eq!(session.snapshot().timeline, missed.snapshot.timeline);
    Ok(())
}

#[test]
fn invalid_opening_prerequisites_run_the_authored_system_outcome() -> Result<(), Box<dyn Error>> {
    let scratch = ScenarioPackage::copy(fixture(), "historia anchor fixture", "main")?;
    scratch.replace("world.toml", "keeper = 0", "keeper = 1")?;
    let scenario = load(scratch.path())?;
    let mut session = scenario.new_session(SEED)?;
    let mut script = Script::new(&scenario)?;
    session.apply(Intent::AdvanceTo(Minute(4)), &mut script)?;
    assert_eq!(session.snapshot().phase, Phase::Running);
    assert_permit_status(&session, "transfer-shift")?;
    assert_eq!(timeline(&session), [(4, "moment.transferred")]);

    session.apply(Intent::AdvanceTo(Minute(14)), &mut script)?;
    assert_eq!(session.snapshot().minute, Minute(14));
    assert_eq!(session.snapshot().phase, Phase::Running);
    assert_eq!(timeline(&session), [(4, "moment.transferred")]);
    Ok(())
}

#[test]
fn a_lost_prerequisite_is_rechecked_at_the_offer_and_can_end_the_session()
-> Result<(), Box<dyn Error>> {
    let scratch = ScenarioPackage::copy(fixture(), "historia anchor fixture", "main")?;
    scratch.replace(
        "world.toml",
        "event = \"offer-permit\"\nminute = 2",
        "event = \"lose-seal\"\nminute = 5",
    )?;
    scratch.replace(
        "anchors.toml",
        "{ policy = \"system\", outcome = \"transferred\" }",
        "{ policy = \"end\", key = \"ending.lost-seal\" }",
    )?;
    let scenario = load(scratch.path())?;
    let mut session = scenario.new_session(SEED)?;
    let mut script = Script::new(&scenario)?;
    session.apply(Intent::AdvanceTo(Minute(5)), &mut script)?;
    assert_eq!(session.snapshot().phase, Phase::Running);
    assert_eq!(
        session.snapshot().facts.get(&Id::new("has_seal")?),
        Some(&Fact::Bool(false))
    );
    assert_eq!(timeline(&session), [(5, "moment.lost-seal")]);

    session.apply(Intent::AdvanceTo(Minute(14)), &mut script)?;
    assert_eq!(session.snapshot().minute, Minute(6));
    assert_eq!(
        session.snapshot().phase,
        Phase::Ended {
            key: "ending.lost-seal".into()
        }
    );
    assert_permit_status(&session, "offer-permit")?;
    assert_eq!(timeline(&session), [(5, "moment.lost-seal")]);
    Ok(())
}

#[test]
fn delegated_callback_reads_open_state_then_the_next_event_sees_the_transition()
-> Result<(), Box<dyn Error>> {
    let scratch = ScenarioPackage::copy(fixture(), "historia anchor context", "main")?;
    scratch.replace(
        "main.luau",
        r#"if event.event == "approve-permit" then"#,
        r#"if event.event == "approve-permit" then
            assert(_context.facts["anchor-ferry-permit-state"] == 1)"#,
    )?;
    scratch.replace(
        "main.luau",
        r#"elseif event.event == "post-notice" then"#,
        r#"elseif event.event == "post-notice" then
            assert(_context.facts["anchor-ferry-permit-state"] == 2)
            assert(_context.facts.permits_left == 0)"#,
    )?;
    let scenario = load(scratch.path())?;
    let mut session = scenario.new_session(SEED)?;
    let mut script = Script::new(&scenario)?;
    session.apply(Intent::AdvanceTo(Minute(6)), &mut script)?;
    session.apply(stamp_or_redirect(&session, "stamp")?, &mut script)?;
    session.apply(Intent::AdvanceTo(Minute(6)), &mut script)?;
    assert_eq!(
        timeline(&session),
        [(6, "moment.approved"), (6, "moment.notice")]
    );
    Ok(())
}

#[test]
fn an_invalid_outcome_command_rolls_back_choice_facts_timeline_randomness_and_queue()
-> Result<(), Box<dyn Error>> {
    let scratch = ScenarioPackage::copy(fixture(), "historia anchor fixture", "main")?;
    scratch.replace(
        "main.luau",
        "{ kind = \"DrawEvent\", pool = \"permit-notice\" },",
        "{ kind = \"DrawEvent\", pool = \"permit-notice\" },\n\
         { kind = \"RecordMoment\", key = \"moment.unlisted\" },",
    )?;
    let scenario = load(scratch.path())?;
    let mut session = scenario.new_session(SEED)?;
    let mut script = Script::new(&scenario)?;
    session.apply(Intent::AdvanceTo(Minute(6)), &mut script)?;
    let stamp = stamp_or_redirect(&session, "stamp")?;
    let before = session.checkpoint();

    let result = session.apply(stamp, &mut script);
    assert!(
        matches!(
            &result,
            Err(ApplyError::InvalidCommand { event, position: 5, error: DomainError::UnknownMessage(key) })
                if event.as_str() == "approve-permit" && key == "moment.unlisted"
        ),
        "结局脚本的第 5 条命令应被拒绝，实际结果为 {result:?}"
    );
    assert_eq!(session.checkpoint(), before);

    let redirect = stamp_or_redirect(&session, "redirect")?;
    session.apply(redirect, &mut script)?;
    session.apply(Intent::AdvanceTo(Minute(14)), &mut script)?;
    assert_permit_status(&session, "redirect-ferry")?;
    assert_eq!(timeline(&session), [(6, "moment.redirected")]);
    Ok(())
}

#[test]
fn an_invalid_first_authored_command_reports_the_callback_and_original_position()
-> Result<(), Box<dyn Error>> {
    let scratch = ScenarioPackage::copy(fixture(), "historia anchor fixture", "main")?;
    scratch.replace(
        "main.luau",
        r#"{ kind = "SetFact", fact = "permit_status", value = "approve-permit" },"#,
        r#"{ kind = "RecordMoment", key = "moment.unlisted" },"#,
    )?;
    let scenario = load(scratch.path())?;
    let report = run_scenario(&scenario, SEED, &["stamp"]);
    let RunStop::Failed { diagnostic } = &report.stop else {
        panic!(
            "结局脚本的第 1 条命令应被拒绝，实际结果为 {:?}",
            report.stop
        );
    };
    assert_eq!(
        diagnostic,
        "command 1 from event approve-permit: undeclared message key \"moment.unlisted\""
    );
    assert_logged_stamp(&report, false)?;
    assert_eq!(report.phase, Some("awaiting_choice"));
    assert!(report.timeline.is_empty());
    Ok(())
}

#[test]
fn an_outcome_can_offer_an_ordinary_choice_that_survives_restore() -> Result<(), Box<dyn Error>> {
    let scratch = ScenarioPackage::copy(fixture(), "historia anchor fixture", "main")?;
    scratch.replace(
        "world.toml",
        r#"permit = ["stamp", "redirect"]"#,
        "permit = [\"stamp\", \"redirect\"]\nreceipt = [\"acknowledge\"]",
    )?;
    scratch.replace(
        "locales/en.toml",
        "[messages]",
        "[messages]\n\"choice.receipt\" = \"Receipt\"\n\"option.acknowledge\" = \"Keep it\"\n\
         \"moment.receipt\" = \"Receipt acknowledged.\"",
    )?;
    scratch.replace(
        "main.luau",
        "if event.event == \"approve-permit\" then",
        "if event.kind == \"ChoiceMade\" and event.choice == \"receipt\" then\n\
         assert(event.event == \"approve-permit\" and event.source == \"offer-permit\")\n\
         return { { kind = \"RecordMoment\", key = \"moment.receipt\" } }\n\
         elseif event.event == \"approve-permit\" then",
    )?;
    scratch.replace(
        "main.luau",
        "{ kind = \"DrawEvent\", pool = \"permit-notice\" },",
        "{ kind = \"DrawEvent\", pool = \"permit-notice\" },\n\
         { kind = \"OfferChoice\", choice = \"receipt\" },",
    )?;
    let scenario = load(scratch.path())?;
    let mut session = scenario.new_session(SEED)?;
    let mut script = Script::new(&scenario)?;
    session.apply(Intent::AdvanceTo(Minute(6)), &mut script)?;
    let stamp = stamp_or_redirect(&session, "stamp")?;
    let mut trace = Vec::new();
    session.apply_traced(stamp, &mut script, &mut trace)?;
    let callback = Id::new("approve-permit")?;
    assert_eq!(trace.len(), 2);
    assert_eq!(
        trace[0],
        TraceStep {
            event: Event::ChoiceMade {
                event: Id::new("offer-permit")?,
                source: None,
                minute: Minute(6),
                choice: Id::new("permit")?,
                option: Id::new("stamp")?,
            },
            commands: Some(vec![Command::SetFact {
                fact: Id::new("anchor-ferry-permit-state")?,
                value: Fact::Integer(2),
            }]),
            host: true,
        }
    );
    assert_eq!(
        trace[1].event,
        Event::ScheduledEvent {
            event: callback.clone(),
            source: Some(Id::new("offer-permit")?),
            minute: Minute(6),
        }
    );
    assert!(!trace[1].host, "结局回调的命令来自 Luau");
    let commands = trace[1]
        .commands
        .as_deref()
        .ok_or("成功的结局回调应有命令")?;
    assert_eq!(commands.len(), 5);
    assert_eq!(
        commands.first(),
        Some(&Command::SetFact {
            fact: Id::new("permit_status")?,
            value: Fact::Id(callback.clone()),
        })
    );
    let mut restored = scenario.restore_session(session.checkpoint())?;
    let mut restored_script = Script::new(&scenario)?;
    let Phase::AwaitingChoice {
        instance, choice, ..
    } = &restored.snapshot().phase
    else {
        return Err("锚点结局应留下收据选择".into());
    };
    assert_eq!(choice.as_str(), "receipt");
    let confirm = Intent::Choose {
        instance: *instance,
        option: Id::new("acknowledge")?,
    };
    trace.clear();
    restored.apply_traced(confirm.clone(), &mut restored_script, &mut trace)?;
    assert_eq!(trace.len(), 1);
    assert_eq!(
        trace[0].event,
        Event::ChoiceMade {
            event: callback.clone(),
            source: Some(Id::new("offer-permit")?),
            minute: Minute(6),
            choice: Id::new("receipt")?,
            option: Id::new("acknowledge")?,
        }
    );
    session.apply(confirm, &mut script)?;
    trace.clear();
    restored.apply_traced(
        Intent::AdvanceTo(Minute(14)),
        &mut restored_script,
        &mut trace,
    )?;
    session.apply(Intent::AdvanceTo(Minute(14)), &mut script)?;
    assert_eq!(restored.checkpoint(), session.checkpoint());
    assert_eq!(
        timeline(&restored),
        [
            (6, "moment.approved"),
            (6, "moment.receipt"),
            (6, "moment.notice")
        ]
    );
    assert!(trace.iter().any(|step| matches!(
        &step.event,
        Event::ScheduledEvent { event, source: Some(source), .. }
            if event.as_str() == "post-notice" && source == &callback
    )));
    Ok(())
}

#[test]
fn an_outcome_callback_error_rolls_back_the_boundary_and_prior_events() -> Result<(), Box<dyn Error>>
{
    let scratch = ScenarioPackage::copy(fixture(), "historia anchor fixture", "main")?;
    scratch.replace(
        "world.toml",
        "event = \"offer-permit\"\nminute = 6",
        "event = \"lose-seal\"\nminute = 3",
    )?;
    scratch.replace(
        "main.luau",
        "elseif event.event == \"transfer-shift\" then",
        "elseif event.event == \"transfer-shift\" then\nerror(\"permit ledger unavailable\")",
    )?;
    let scenario = load(scratch.path())?;
    let mut session = scenario.new_session(SEED)?;
    let mut script = Script::new(&scenario)?;
    let before = session.checkpoint();

    let mut trace = Vec::new();
    let result = session.apply_traced(Intent::AdvanceTo(Minute(4)), &mut script, &mut trace);
    let Err(ApplyError::Rules { event, error }) = result else {
        panic!("接替结局的回调应报错，实际结果为 {result:?}");
    };
    assert_eq!(event.as_str(), "transfer-shift");
    assert_eq!(error.phase, ScriptPhase::Evaluate);
    assert_eq!(error.event.as_ref().map(Id::as_str), Some("transfer-shift"));
    assert!(
        error
            .technical_detail()
            .contains("permit ledger unavailable")
    );
    let [.., parent, callback] = trace.as_slice() else {
        panic!("失败的结局回调应和触发它的事件相邻，实际轨迹为 {trace:?}");
    };
    let open = Id::new("anchor-ferry-permit-open")?;
    assert_eq!(
        parent.event,
        Event::ScheduledEvent {
            event: open.clone(),
            minute: Minute(4),
            source: None,
        }
    );
    assert!(parent.host);
    assert_eq!(
        *callback,
        TraceStep {
            event: Event::ScheduledEvent {
                event: Id::new("transfer-shift")?,
                minute: Minute(4),
                source: Some(open),
            },
            commands: None,
            host: false,
        }
    );
    assert_eq!(session.checkpoint(), before);

    session.apply(Intent::AdvanceTo(Minute(3)), &mut script)?;
    assert_eq!(timeline(&session), [(3, "moment.lost-seal")]);
    Ok(())
}

#[test]
fn a_mid_window_checkpoint_and_same_seed_replay_match_the_uninterrupted_run()
-> Result<(), Box<dyn Error>> {
    let scenario = load(fixture())?;
    let mut original = scenario.new_session(SEED)?;
    let mut original_script = Script::new(&scenario)?;
    original.apply(Intent::AdvanceTo(Minute(4)), &mut original_script)?;
    original.apply(Intent::AdvanceTo(Minute(6)), &mut original_script)?;
    let stamp = stamp_or_redirect(&original, "stamp")?;
    let checkpoint = original.checkpoint();
    let mut restored = scenario.restore_session(checkpoint.clone())?;
    let mut replay = scenario.new_session(SEED)?;
    let mut restored_script = Script::new(&scenario)?;
    let mut replay_script = Script::new(&scenario)?;
    replay.apply(Intent::AdvanceTo(Minute(6)), &mut replay_script)?;
    assert_eq!(restored.checkpoint(), checkpoint);
    assert_eq!(replay.checkpoint(), checkpoint);

    let mut original_trace = Vec::new();
    let mut restored_trace = Vec::new();
    let mut replay_trace = Vec::new();
    for intent in [stamp, Intent::AdvanceTo(Minute(14))] {
        original.apply_traced(intent.clone(), &mut original_script, &mut original_trace)?;
        restored.apply_traced(intent.clone(), &mut restored_script, &mut restored_trace)?;
        replay.apply_traced(intent, &mut replay_script, &mut replay_trace)?;
    }
    assert_eq!(restored_trace, original_trace);
    assert_eq!(replay_trace, original_trace);
    assert_eq!(restored.checkpoint(), original.checkpoint());
    assert_eq!(replay.checkpoint(), original.checkpoint());
    assert_ne!(original.checkpoint().rng, checkpoint.rng);
    assert_eq!(
        timeline(&original),
        [(6, "moment.approved"), (6, "moment.notice")]
    );
    assert_eq!(
        original.snapshot().facts.get(&Id::new("notice_posted")?),
        Some(&Fact::Bool(true))
    );
    Ok(())
}

#[test]
fn restore_rejects_an_invalid_anchor_stage() -> Result<(), Box<dyn Error>> {
    let scenario = load(fixture())?;
    let session = scenario.new_session(SEED)?;
    let mut checkpoint = session.checkpoint();
    checkpoint
        .snapshot
        .facts
        .insert(Id::new("anchor-ferry-permit-state")?, Fact::Integer(7));
    assert!(matches!(
        scenario.restore_session(checkpoint),
        Err(DomainError::InvalidCheckpoint("invalid anchor state"))
    ));
    Ok(())
}

#[test]
fn an_outcome_reserves_one_command_for_the_anchor_stage() -> Result<(), Box<dyn Error>> {
    let scratch = ScenarioPackage::copy(fixture(), "historia anchor fixture", "main")?;
    let maximum = MAX_COMMANDS_PER_EVENT - 1;
    for count in [maximum, maximum + 1] {
        fs::write(
            scratch.path().join("scenes/main/main.luau"),
            format!(
                "return function(event)\n\
                 if event.event == \"approve-permit\" then\n\
                 return table.create({count}, {{ kind = \"RecordMoment\", key = \"moment.approved\" }})\n\
                 end\nreturn {{}}\nend"
            ),
        )?;
        let scenario = load(scratch.path())?;
        let mut session = scenario.new_session(SEED)?;
        let mut script = Script::new(&scenario)?;
        session.apply(Intent::AdvanceTo(Minute(6)), &mut script)?;
        let stamp = stamp_or_redirect(&session, "stamp")?;
        let before = session.checkpoint();
        let result = session.apply(stamp, &mut script);
        if count == maximum {
            result?;
            assert_eq!(timeline(&session).len(), maximum);
        } else {
            let Err(ApplyError::Rules { error, .. }) = result else {
                panic!("超限结局回调应拒绝提交，实际为 {result:?}");
            };
            assert_eq!(error.phase, ScriptPhase::Budget);
            assert_eq!(error.event.as_ref().map(Id::as_str), Some("approve-permit"));
            assert_eq!(session.checkpoint(), before);
        }
    }
    Ok(())
}
