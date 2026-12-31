use super::triggers::{delivered, trigger};
use super::*;

#[test]
fn delegated_callback_rolls_back_when_the_second_trigger_exhausts_the_queue() {
    let world = world(&[("open", 1), ("later", 2)]);
    let triggers = TriggerRules {
        conditional: vec![
            trigger("first", "same", vec![delivered()]),
            trigger("second", "later", vec![delivered()]),
        ],
        ..TriggerRules::default()
    };
    let mut before = Session::with_triggers(world.clone(), triggers.clone(), 7)
        .expect("有效的事件声明")
        .checkpoint();
    // 回调排程和首条触发规则占用最后两个序号，下一条入队时必须撤销整个意图。
    before.next_sequence = u64::MAX - 2;
    let mut session = Session::restore(world, triggers, before.clone()).expect("恢复序号边界");
    let callback = Event::ScheduledEvent {
        event: id("chained"),
        minute: Minute(1),
        source: Some(id("open")),
    };
    let mut rules = delegated(
        callback.clone(),
        vec![schedule("later", 3), record(), offer()],
    );
    let mut trace = Vec::new();
    let result = session.apply_traced(Intent::AdvanceTo(Minute(1)), &mut rules, &mut trace);
    assert!(
        matches!(
            result,
            Err(ApplyError::Domain(DomainError::SequenceOverflow))
        ),
        "{result:?}"
    );
    assert_eq!(trace.len(), 2);
    assert!(trace[0].host);
    assert_eq!(trace[1].event, callback);
    assert_eq!(session.checkpoint(), before);
}

#[test]
#[cfg(panic = "unwind")]
fn unwinding_a_rule_restores_the_committed_checkpoint() {
    use super::triggers::{draw, weighted};
    use std::panic::{AssertUnwindSafe, catch_unwind};

    let mut session = Session::with_triggers(
        world(&[("open", 1), ("same", 1), ("later", 3)]),
        TriggerRules {
            conditional: vec![trigger("after", "chained", vec![delivered()])],
            pools: BTreeMap::from([(id("pool"), vec![weighted(Some("same"), 1, vec![])])]),
        },
        7,
    )
    .expect("有效的触发规则");
    let before = session.checkpoint();
    let panic = catch_unwind(AssertUnwindSafe(|| {
        session.apply(
            Intent::AdvanceTo(Minute(2)),
            &mut rule(|event, context| {
                if event.id() == &id("open") {
                    return Ok(vec![
                        deliver(),
                        draw("pool"),
                        record(),
                        schedule("later", 4),
                    ]);
                }
                if event.id() == &id("chained") {
                    assert_eq!(context.facts[&id("delivered")], Fact::Bool(true));
                    panic!("中断本次规则");
                }
                Ok(vec![record()])
            }),
        )
    }))
    .expect_err("到达条件触发事件时应展开");
    assert_eq!(panic.downcast_ref::<&str>(), Some(&"中断本次规则"));
    assert_eq!(session.checkpoint(), before);
}
