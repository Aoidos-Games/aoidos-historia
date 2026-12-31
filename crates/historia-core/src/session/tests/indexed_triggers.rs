use crate::{Condition, ConditionalTrigger, TriggerRules};

use super::triggers::{delivered, trigger};
use super::*;

fn unreachable_trigger() -> ConditionalTrigger {
    trigger(
        "unreachable",
        "later",
        vec![Condition::RelationshipAtLeast {
            person: id("neighbor"),
            minimum: 100,
        }],
    )
}

#[test]
fn writes_recheck_nested_conditions_once_in_declaration_order() {
    // 命中顺序按声明为时间、关系、多键，与按索引访问或按规则 ID 排序相反。
    let mut conditional = vec![
        trigger(
            "z_time",
            "chained",
            vec![Condition::Not(Box::new(Condition::Any(vec![
                Condition::MinuteBefore(Minute(2)),
                Condition::MinuteAtLeast(Minute(3)),
            ])))],
        ),
        trigger(
            "m_relationship",
            "later",
            vec![Condition::RelationshipAtLeast {
                person: id("neighbor"),
                minimum: 2,
            }],
        ),
        trigger(
            "a_multiple_keys",
            "same",
            vec![
                Condition::RelationshipAtLeast {
                    person: id("neighbor"),
                    minimum: 2,
                },
                delivered(),
                Condition::Any(vec![
                    Condition::Not(Box::new(Condition::MinuteBefore(Minute(2)))),
                    Condition::MinuteAtLeast(Minute(2)),
                ]),
                Condition::MinuteBefore(Minute(3)),
            ],
        ),
    ];
    // 让重复命中数低于全量检查的切换点。
    conditional.extend((0..20).map(|i| {
        trigger(
            &format!("idle{i}"),
            "later",
            vec![Condition::MinuteAtLeast(Minute(100))],
        )
    }));
    let mut session = Session::with_triggers(
        world(&[("open", 2), ("same", 2)]),
        TriggerRules {
            conditional,
            ..TriggerRules::default()
        },
        0,
    )
    .expect("初始化条件规则");

    let mut trace = Vec::new();
    session
        .apply_traced(
            Intent::AdvanceTo(Minute(2)),
            &mut rule(|event, _| {
                Ok(if event.id() == &id("open") {
                    vec![
                        deliver(),
                        Command::AdjustRelationship {
                            person: id("neighbor"),
                            delta: 1,
                        },
                        deliver(),
                        Command::AdjustRelationship {
                            person: id("neighbor"),
                            delta: 1,
                        },
                    ]
                } else {
                    Vec::new()
                })
            }),
            &mut trace,
        )
        .expect("所有命令完成后检查条件");

    assert_eq!(
        trace
            .iter()
            .map(|step| (
                step.event.id().as_str(),
                step.event.source().map(Id::as_str)
            ))
            .collect::<Vec<_>>(),
        [
            ("open", None),
            ("same", None),
            ("chained", Some("open")),
            ("later", Some("open")),
            ("same", Some("open"))
        ]
    );
    assert_eq!(
        session.checkpoint().triggered,
        BTreeSet::from([id("z_time"), id("m_relationship"), id("a_multiple_keys")])
    );
}

#[test]
fn restored_clock_only_checks_minute_condition_when_an_event_runs() {
    let triggers = TriggerRules {
        conditional: vec![
            trigger(
                "after_four",
                "chained",
                vec![Condition::MinuteAtLeast(Minute(4))],
            ),
            unreachable_trigger(),
        ],
        ..TriggerRules::default()
    };
    let mut session =
        Session::with_triggers(world(&[("open", 5)]), triggers.clone(), 0).expect("初始化条件规则");
    session
        .apply(
            Intent::AdvanceTo(Minute(4)),
            &mut rule(|_, _| panic!("空转时没有到期事件")),
        )
        .expect("空转时不检查条件");
    let checkpoint = session.checkpoint();
    assert!(checkpoint.triggered.is_empty());

    let mut restored = Session::restore(world(&[("open", 5)]), triggers, checkpoint)
        .expect("已满足尚未触发的条件允许恢复");
    let mut trace = Vec::new();
    restored
        .apply_traced(
            Intent::AdvanceTo(Minute(5)),
            &mut rule(|_, _| Ok(Vec::new())),
            &mut trace,
        )
        .expect("恢复后的第一次事件检查条件");
    assert_eq!(
        trace
            .iter()
            .map(|step| (
                step.event.id().as_str(),
                step.event.source().map(Id::as_str)
            ))
            .collect::<Vec<_>>(),
        [("open", None), ("chained", Some("open"))]
    );
    assert_eq!(
        restored.checkpoint().triggered,
        BTreeSet::from([id("after_four")])
    );
}

#[test]
fn failed_later_event_rolls_back_minute_trigger_and_retry_queue() {
    let build = || {
        Session::with_triggers(
            world(&[("open", 1), ("later", 1)]),
            TriggerRules {
                conditional: vec![
                    trigger(
                        "minute_one",
                        "chained",
                        vec![Condition::MinuteAtLeast(Minute(1))],
                    ),
                    unreachable_trigger(),
                ],
                ..TriggerRules::default()
            },
            0,
        )
        .expect("初始化条件规则")
    };
    let mut session = build();
    let before = session.checkpoint();
    let mut failed_trace = Vec::new();
    let failure = session.apply_traced(
        Intent::AdvanceTo(Minute(1)),
        &mut rule(|event, _| {
            if event.id() == &id("later") {
                return Err(io::Error::other("后续事件失败"));
            }
            Ok(Vec::new())
        }),
        &mut failed_trace,
    );
    assert!(matches!(
        failure,
        Err(ApplyError::Rules { ref event, ref error })
            if event == &id("later") && error.to_string() == "后续事件失败"
    ));
    assert_eq!(session.checkpoint(), before);
    assert_eq!(
        failed_trace
            .iter()
            .map(|step| step.event.id().as_str())
            .collect::<Vec<_>>(),
        ["open", "later"]
    );

    let run = |session: &mut Session| {
        let mut trace = Vec::new();
        session
            .apply_traced(
                Intent::AdvanceTo(Minute(1)),
                &mut rule(|_, _| Ok(Vec::new())),
                &mut trace,
            )
            .expect("重试时再次提交原队列与触发结果");
        (session.checkpoint(), trace)
    };
    let retried = run(&mut session);
    assert_eq!(retried, run(&mut build()));
    assert_eq!(
        retried
            .1
            .iter()
            .map(|step| (
                step.event.id().as_str(),
                step.event.source().map(Id::as_str)
            ))
            .collect::<Vec<_>>(),
        [("open", None), ("later", None), ("chained", Some("open"))]
    );
}
