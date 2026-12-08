use crate::{Condition, ConditionalTrigger, WeightedEvent};

use super::*;

pub(super) fn trigger(name: &str, event: &str, conditions: Vec<Condition>) -> ConditionalTrigger {
    ConditionalTrigger {
        id: id(name),
        event: id(event),
        conditions,
    }
}

pub(super) fn delivered() -> Condition {
    Condition::FactIs {
        fact: id("delivered"),
        value: Fact::Bool(true),
    }
}

pub(super) fn weighted(
    event: Option<&str>,
    weight: u64,
    conditions: Vec<Condition>,
) -> WeightedEvent {
    WeightedEvent {
        event: event.map(id),
        weight,
        conditions,
    }
}

pub(super) fn draw(pool: &str) -> Command {
    Command::DrawEvent { pool: id(pool) }
}

#[test]
fn conditional_checks_preserve_initial_and_post_event_queue_order() {
    let mut session = Session::with_triggers(
        world(&[("open", 0), ("same", 0)]),
        TriggerRules {
            conditional: vec![
                trigger(
                    "z_initial",
                    "later",
                    vec![Condition::RelationshipAtLeast {
                        person: id("neighbor"),
                        minimum: 0,
                    }],
                ),
                trigger("a_initial", "same", vec![]),
                trigger("z_after", "later", vec![delivered()]),
                trigger("a_after", "chained", vec![delivered()]),
                trigger(
                    "never",
                    "open",
                    vec![Condition::RelationshipAtLeast {
                        person: id("neighbor"),
                        minimum: 1,
                    }],
                ),
            ],
            ..TriggerRules::default()
        },
        0,
    )
    .expect("valid trigger rules");
    let mut trace = Vec::new();
    session
        .apply_traced(
            Intent::AdvanceTo(Minute(0)),
            &mut rule(|event, _| {
                Ok(match event.id().as_str() {
                    "open" => vec![deliver(), schedule("same", 0)],
                    "chained" => vec![
                        Command::SetFact {
                            fact: id("delivered"),
                            value: Fact::Bool(false),
                        },
                        schedule("same", 1),
                    ],
                    _ => vec![],
                })
            }),
            &mut trace,
        )
        .expect("conditional events process in queue order");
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
            ("later", None),
            ("same", None),
            ("same", Some("open")),
            ("later", Some("open")),
            ("chained", Some("open")),
        ]
    );
    assert_eq!(
        session.checkpoint().triggered,
        BTreeSet::from([
            id("z_initial"),
            id("a_initial"),
            id("z_after"),
            id("a_after")
        ])
    );

    trace.clear();
    session
        .apply_traced(
            Intent::AdvanceTo(Minute(1)),
            &mut rule(|_, _| Ok(vec![deliver()])),
            &mut trace,
        )
        .expect("prior triggers stay marked");
    assert_eq!(trace.len(), 1);
    assert_eq!(trace[0].event.id(), &id("same"));
    assert!(session.checkpoint().pending.is_empty());
}

#[test]
fn conditions_use_complete_commands_and_check_choice_callbacks() {
    let mut session = Session::with_triggers(
        world(&[("open", 2), ("same", 4), ("later", 4)]),
        TriggerRules {
            conditional: vec![
                trigger("complete", "chained", vec![delivered()]),
                trigger(
                    "choice",
                    "chained",
                    vec![
                        Condition::MinuteAtLeast(Minute(4)),
                        Condition::RelationshipAtLeast {
                            person: id("neighbor"),
                            minimum: 2,
                        },
                    ],
                ),
            ],
            ..TriggerRules::default()
        },
        0,
    )
    .expect("valid trigger rules");

    session
        .apply(
            Intent::AdvanceTo(Minute(3)),
            &mut rule(|_, _| {
                Ok(vec![
                    deliver(),
                    Command::SetFact {
                        fact: id("delivered"),
                        value: Fact::Bool(false),
                    },
                ])
            }),
        )
        .expect("condition sees final fact only");
    assert!(session.checkpoint().triggered.is_empty());
    session
        .apply(
            Intent::AdvanceTo(Minute(6)),
            &mut rule(|_, _| Ok(vec![offer()])),
        )
        .expect("advance pauses at the offer");
    let mut trace = Vec::new();
    session
        .apply_traced(
            choose(pending(session.snapshot()), "self"),
            &mut rule(|_, _| {
                Ok(vec![
                    Command::AdjustRelationship {
                        person: id("neighbor"),
                        delta: 2,
                    },
                    offer(),
                ])
            }),
            &mut trace,
        )
        .expect("choice changes relationship and queues trigger while paused");
    assert!(matches!(trace[0].event, Event::ChoiceMade { ref event, .. } if event == &id("same")));
    let saved = session.checkpoint();
    assert_eq!(saved.snapshot.minute, Minute(4));
    assert_eq!(saved.triggered, BTreeSet::from([id("choice")]));
    assert_eq!(
        saved
            .pending
            .iter()
            .map(|entry| entry.event.as_str())
            .collect::<Vec<_>>(),
        ["later", "chained"]
    );
    assert_eq!(saved.pending[1].source, Some(id("same")));
}

#[test]
fn advancing_without_due_events_does_not_check_minute_conditions() {
    let mut session = Session::with_triggers(
        world(&[("open", 5)]),
        TriggerRules {
            conditional: vec![trigger(
                "after_four",
                "chained",
                vec![Condition::MinuteAtLeast(Minute(4))],
            )],
            ..TriggerRules::default()
        },
        0,
    )
    .expect("valid trigger rules");
    session
        .apply(
            Intent::AdvanceTo(Minute(4)),
            &mut rule(|_, _| panic!("no event due")),
        )
        .expect("clock advances without a check");
    assert!(session.checkpoint().triggered.is_empty());
    let mut trace = Vec::new();
    session
        .apply_traced(
            Intent::AdvanceTo(Minute(5)),
            &mut rule(|_, _| Ok(vec![])),
            &mut trace,
        )
        .expect("due event processes the condition");
    assert_eq!(
        trace[1].event,
        Event::ScheduledEvent {
            event: id("chained"),
            minute: Minute(5),
            source: Some(id("open"))
        }
    );
}

#[test]
fn weighted_draw_uses_current_eligibility_empty_results_and_fixed_seeds() {
    let run = |seed, eligible| {
        let mut session = Session::with_triggers(
            world(&[("open", 1)]),
            TriggerRules {
                pools: BTreeMap::from([
                    (id("empty"), vec![]),
                    (
                        id("weighted"),
                        vec![
                            weighted(Some("same"), 100, vec![Condition::MinuteAtLeast(Minute(2))]),
                            weighted(Some("chained"), 1, vec![delivered()]),
                            weighted(None, 3, vec![delivered()]),
                        ],
                    ),
                ]),
                ..TriggerRules::default()
            },
            seed,
        )
        .expect("valid random rules");
        let mut trace = Vec::new();
        session
            .apply_traced(
                Intent::AdvanceTo(Minute(1)),
                &mut rule(|event, _| {
                    let mut commands = vec![];
                    if event.id() == &id("open") {
                        commands.extend([draw("empty"), draw("weighted")]);
                        if eligible {
                            commands.push(deliver());
                        }
                        commands.push(draw("weighted"));
                    }
                    Ok(commands)
                }),
                &mut trace,
            )
            .expect("valid draw commands");
        (
            trace,
            session
                .checkpoint()
                .rng
                .expect("pool enables random state")
                .state,
        )
    };
    assert_eq!(run(6, false).1, 6);
    assert_eq!(run(6, false).0.len(), 1);
    let (empty, empty_state) = run(0, true);
    assert_eq!(empty.len(), 1);
    assert_eq!(empty_state, 0x9e37_79b9_7f4a_7c15);
    let (selected, selected_state) = run(6, true);
    assert_eq!(
        selected[1].event,
        Event::ScheduledEvent {
            event: id("chained"),
            minute: Minute(1),
            source: Some(id("open")),
        }
    );
    assert_eq!(selected_state, 0x9e37_79b9_7f4a_7c1b);
    assert_eq!(run(6, true), (selected, selected_state));
}

#[test]
fn rule_command_and_event_limit_failures_roll_back_draws_and_triggers() {
    let build = || {
        Session::with_triggers(
            world(&[("open", 1)]),
            TriggerRules {
                conditional: vec![trigger("delivery", "later", vec![delivered()])],
                pools: BTreeMap::from([(
                    id("weighted"),
                    vec![weighted(Some("chained"), 1, vec![])],
                )]),
            },
            6,
        )
        .expect("valid rules")
    };
    let mut session = build();
    let before = session.checkpoint();
    for rejected in ["callback", "command", "limit"] {
        let mut trace = Vec::new();
        let error = session
            .apply_traced(
                Intent::AdvanceTo(Minute(1)),
                &mut rule(|event, _| match event.id().as_str() {
                    "open" => Ok(vec![deliver(), draw("weighted"), record()]),
                    "later" if rejected == "callback" => {
                        Err(io::Error::other("late script failure"))
                    }
                    "later" if rejected == "command" => Ok(vec![schedule("missing", 1)]),
                    "later" | "same" if rejected == "limit" => Ok(vec![schedule("same", 1)]),
                    _ => Ok(vec![record()]),
                }),
                &mut trace,
            )
            .expect_err("late failure rejects entire intent");
        match rejected {
            "callback" => assert!(matches!(error, ApplyError::Rules { .. })),
            "command" => assert!(matches!(error, ApplyError::InvalidCommand { .. })),
            _ => assert!(matches!(
                error,
                ApplyError::Domain(DomainError::EventLimitExceeded { .. })
            )),
        }
        assert_eq!(trace[1].event.id(), &id("chained"));
        assert_eq!(trace[2].event.id(), &id("later"));
        assert_eq!(session.checkpoint(), before);
    }

    let run = |session: &mut Session| {
        let mut trace = Vec::new();
        session
            .apply_traced(
                Intent::AdvanceTo(Minute(1)),
                &mut rule(|event, _| {
                    Ok(if event.id() == &id("open") {
                        vec![deliver(), draw("weighted"), record()]
                    } else {
                        vec![record()]
                    })
                }),
                &mut trace,
            )
            .expect("retry commits");
        (session.checkpoint(), trace)
    };
    assert_eq!(run(&mut session), run(&mut build()));
}

#[test]
fn combinator_conditions_drive_conditional_triggers_and_weighted_pools() {
    let run = |seed| {
        let mut session = Session::with_triggers(
            world(&[("open", 1), ("later", 2)]),
            TriggerRules {
                conditional: vec![
                    trigger(
                        "not_delivered_initial",
                        "same",
                        vec![Condition::Not(Box::new(delivered()))],
                    ),
                    trigger(
                        "any_ready",
                        "chained",
                        vec![Condition::Any(vec![
                            delivered(),
                            Condition::RelationshipAtLeast {
                                person: id("neighbor"),
                                minimum: 3,
                            },
                        ])],
                    ),
                ],
                pools: BTreeMap::from([(
                    id("combinator_pool"),
                    vec![
                        weighted(
                            Some("chained"),
                            1,
                            vec![Condition::Not(Box::new(delivered()))],
                        ),
                        weighted(
                            Some("same"),
                            1,
                            vec![Condition::Any(vec![
                                delivered(),
                                Condition::MinuteAtLeast(Minute(10)),
                            ])],
                        ),
                        weighted(
                            None,
                            1,
                            vec![Condition::Any(vec![
                                delivered(),
                                Condition::MinuteAtLeast(Minute(10)),
                            ])],
                        ),
                    ],
                )]),
            },
            seed,
        )
        .expect("valid combinator trigger rules");

        let mut trace = Vec::new();
        session
            .apply_traced(
                Intent::AdvanceTo(Minute(2)),
                &mut rule(|event, _| {
                    Ok(match event.id().as_str() {
                        // 此时 delivered 为 false，随机池仅命中 Not(delivered) 分支。
                        "same" if event.source().is_none() => vec![draw("combinator_pool")],
                        // 设置 delivered 为 true，触发 Any 条件并再次抽池。
                        "open" => vec![deliver(), draw("combinator_pool")],
                        // 后续再满足 Any 的另一分支，不应重复触发已触发的规则。
                        "later" => vec![Command::AdjustRelationship {
                            person: id("neighbor"),
                            delta: 3,
                        }],
                        _ => vec![],
                    })
                }),
                &mut trace,
            )
            .expect("combinator rules advance deterministically");

        (session.checkpoint(), trace)
    };

    let (checkpoint, trace) = run(42);
    // 初始条件触发 "same"（分钟 0）且仅触发一次，随后抽中 "chained"（分钟 0）。
    assert_eq!(
        trace[0].event,
        Event::ScheduledEvent {
            event: id("same"),
            minute: Minute(0),
            source: None,
        }
    );
    assert_eq!(
        trace[1].event,
        Event::ScheduledEvent {
            event: id("chained"),
            minute: Minute(0),
            source: Some(id("same")),
        }
    );
    // "any_ready" 在 "open" 后触发一次，后续关系升高不会二次触发。
    assert_eq!(
        checkpoint.triggered,
        BTreeSet::from([id("not_delivered_initial"), id("any_ready")])
    );
    let chained_from_open = trace
        .iter()
        .filter(|step| {
            step.event.id() == &id("chained") && step.event.source() == Some(&id("open"))
        })
        .count();
    assert_eq!(
        chained_from_open, 1,
        "any_ready should schedule chained once from open"
    );
    let chained_from_later = trace
        .iter()
        .filter(|step| {
            step.event.id() == &id("chained") && step.event.source() == Some(&id("later"))
        })
        .count();
    assert_eq!(
        chained_from_later, 0,
        "any_ready must not fire a second time"
    );

    // 相同种子下结果完全确定。
    assert_eq!(run(42), (checkpoint, trace));
}
