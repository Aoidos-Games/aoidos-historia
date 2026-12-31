use super::triggers::{delivered, draw, trigger, weighted};
use super::*;

fn after_open(event: &Event) -> Vec<Command> {
    if event.id().as_str() != "open" {
        return vec![record()];
    }
    vec![
        deliver(),
        Command::SetFact {
            fact: id("delivered"),
            value: Fact::Bool(false),
        },
        deliver(),
        Command::AdjustFact {
            fact: id("score"),
            delta: 3,
        },
        Command::AdjustFact {
            fact: id("score"),
            delta: -1,
        },
        Command::AdjustRelationship {
            person: id("neighbor"),
            delta: 2,
        },
        Command::AdjustRelationship {
            person: id("postman"),
            delta: 1,
        },
        Command::AdjustRelationship {
            person: id("postman"),
            delta: -1,
        },
        record(),
        record(),
        schedule("same", 2),
        draw("weighted"),
    ]
}

#[test]
fn late_failure_restores_repeated_writes_queue_triggers_rng_and_timeline() {
    let mut initial = world(&[("open", 1), ("later", 2)]);
    initial.relationships.insert(id("neighbor"), 4);
    initial.facts.insert(id("score"), Fact::Integer(10));
    let triggers = TriggerRules {
        conditional: vec![trigger("delivery", "chained", vec![delivered()])],
        pools: BTreeMap::from([(id("weighted"), vec![weighted(Some("same"), 1, vec![])])]),
    };
    let mut session =
        Session::with_triggers(initial.clone(), triggers.clone(), 17).expect("有效的触发声明");
    let before = session.checkpoint();
    let mut trace = Vec::new();
    let error = session
        .apply_traced(
            Intent::AdvanceTo(Minute(2)),
            &mut rule(|event, context| {
                if event.id().as_str() == "later" {
                    assert_eq!(context.facts[&id("score")], Fact::Integer(12));
                    assert_eq!(context.relationships[&id("neighbor")], 6);
                    assert_eq!(context.relationships[&id("postman")], 0);
                    return Err(io::Error::other("后续回调失败"));
                }
                Ok(after_open(event))
            }),
            &mut trace,
        )
        .expect_err("较晚的回调失败应撤销整条意图");
    assert!(
        matches!(error, ApplyError::Rules { ref event, .. } if event == &id("later")),
        "{error:?}"
    );
    assert_eq!(
        trace
            .iter()
            .map(|step| step.event.id().as_str())
            .collect::<Vec<_>>(),
        ["open", "same", "chained", "later"]
    );
    assert_eq!(trace[3].commands, None);
    assert_eq!(session.checkpoint(), before);

    let retry = |session: &mut Session| {
        let mut trace = Vec::new();
        session
            .apply_traced(
                Intent::AdvanceTo(Minute(2)),
                &mut rule(|event, _| Ok(after_open(event))),
                &mut trace,
            )
            .expect("修复回调后重试");
        (session.checkpoint(), trace)
    };
    let mut restored = Session::restore(initial, triggers, before).expect("恢复原始检查点");
    assert_eq!(retry(&mut restored), retry(&mut session));
}

#[test]
fn invalid_choose_callback_commands_restore_origin_for_both_phase_transitions() {
    for transition in [
        offer(),
        Command::EndSession {
            key: "ending.done".to_owned(),
        },
    ] {
        let mut session = start(&[("open", 1)]);
        session
            .apply(
                Intent::AdvanceTo(Minute(1)),
                &mut rule(|event, _| {
                    Ok(if event.id().as_str() == "open" {
                        vec![schedule("chained", 1)]
                    } else {
                        vec![offer()]
                    })
                }),
            )
            .expect("通过排程事件进入待选阶段");
        let before = session.checkpoint();
        let instance = pending(session.snapshot());
        let mut trace = Vec::new();
        let error = session
            .apply_traced(
                choose(instance, "self"),
                &mut rule(|_, _| Ok(vec![record(), transition.clone(), schedule("missing", 1)])),
                &mut trace,
            )
            .expect_err("无效的第三条命令应撤销选择");

        assert!(matches!(
            error,
            ApplyError::InvalidCommand {
                event,
                position: 3,
                error: DomainError::UnknownEvent(missing),
            } if event == id("chained") && missing == id("missing")
        ));
        assert_eq!(session.checkpoint(), before);
        assert_eq!(trace.len(), 1);
        assert_eq!(trace[0].event.id(), &id("chained"));
        assert_eq!(trace[0].event.source(), Some(&id("open")));
        assert_eq!(
            trace[0].commands,
            Some(vec![record(), transition, schedule("missing", 1)])
        );
    }
}
