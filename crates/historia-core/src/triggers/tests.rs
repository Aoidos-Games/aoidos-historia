#![allow(clippy::expect_used)]

use super::*;

#[test]
fn splitmix64_and_rejection_sampling_have_stable_outputs() {
    let mut state = 0;
    assert_eq!(splitmix64(&mut state), 0xe220_a839_7b1d_cdaf);
    assert_eq!(splitmix64(&mut state), 0x6e78_9e6a_a1b9_65f4);
    assert_eq!(splitmix64(&mut state), 0x06c4_5d18_8009_454f);

    // 第一轮输出为零，应拒绝，第二轮才产生有效票。
    let increment = 0x9e37_79b9_7f4a_7c15u64;
    let mut state = increment.wrapping_neg();
    assert_eq!(random_below(&mut state, u64::MAX), 0xe220_a839_7b1d_cdaf);
    assert_eq!(state, increment);
}

fn id(value: &str) -> Id {
    Id::new(value).expect("valid ID")
}

fn fixture_world() -> World {
    World {
        protagonist: id("hero"),
        people: BTreeSet::from([id("hero")]),
        facts: BTreeMap::from([
            (id("flag"), Fact::Bool(true)),
            (id("score"), Fact::Integer(0)),
            (id("target"), Fact::Id(id("hero"))),
        ]),
        relationships: BTreeMap::new(),
        events: BTreeSet::from([id("event")]),
        choices: BTreeMap::new(),
        messages: BTreeSet::new(),
        schedule: vec![],
    }
}

fn base_trigger() -> ConditionalTrigger {
    ConditionalTrigger {
        id: id("once"),
        event: id("event"),
        conditions: vec![],
    }
}

#[test]
fn validates_integer_conditions_against_declared_fact_types() {
    let world = fixture_world();
    for (fact, expected) in [
        (id("score"), Ok(())),
        (id("flag"), Err(DomainError::FactTypeMismatch(id("flag")))),
        (
            id("target"),
            Err(DomainError::FactTypeMismatch(id("target"))),
        ),
        (id("unknown"), Err(DomainError::UnknownFact(id("unknown")))),
    ] {
        for condition in [
            Condition::FactAtLeast {
                fact: fact.clone(),
                minimum: i32::MIN,
            },
            Condition::FactAtMost {
                fact,
                maximum: i32::MAX,
            },
        ] {
            assert_eq!(condition.validate(&world), expected, "{condition:?}");
            if expected.is_err() {
                assert!(
                    !condition.matches(Minute(0), &world.facts, &world.relationships),
                    "{condition:?} must reject absent or non-integer values"
                );
            }
        }
    }
}

#[test]
fn matches_inclusive_integer_conditions_across_the_signed_range() {
    let score = id("score");
    let relationships = BTreeMap::new();
    for (value, threshold, at_least, at_most) in [
        (i32::MIN, i32::MIN, true, true),
        (i32::MAX, i32::MAX, true, true),
        (i32::MIN, i32::MAX, false, true),
        (i32::MAX, i32::MIN, true, false),
        (-2, -1, false, true),
        (0, -1, true, false),
    ] {
        let facts = BTreeMap::from([(score.clone(), Fact::Integer(value))]);
        for (condition, expected) in [
            (
                Condition::FactAtLeast {
                    fact: score.clone(),
                    minimum: threshold,
                },
                at_least,
            ),
            (
                Condition::FactAtMost {
                    fact: score.clone(),
                    maximum: threshold,
                },
                at_most,
            ),
        ] {
            assert_eq!(
                condition.matches(Minute(0), &facts, &relationships),
                expected,
                "{condition:?} with value {value}"
            );
        }
    }
}

#[test]
fn relationship_ceiling_is_inclusive_and_defaults_absent_values_to_zero() {
    let person = id("hero");
    let mut world = fixture_world();
    for (value, maximum, expected) in [
        (None, 0, true),
        (None, -1, false),
        (Some(i32::MIN), i32::MIN, true),
        (Some(i32::MAX), i32::MAX, true),
        (Some(i32::MAX), i32::MAX - 1, false),
    ] {
        world.relationships = value
            .map(|value| (person.clone(), value))
            .into_iter()
            .collect();
        let condition = Condition::RelationshipAtMost {
            person: person.clone(),
            maximum,
        };
        assert_eq!(condition.validate(&world), Ok(()), "{condition:?}");
        assert_eq!(
            condition.matches(Minute(0), &world.facts, &world.relationships),
            expected,
            "{condition:?} with value {value:?}"
        );
    }
}

#[test]
fn minute_before_excludes_its_boundary() {
    let world = fixture_world();
    for (minute, boundary, expected) in [
        (0, 0, false),
        (0, 1, true),
        (1, 1, false),
        (2, 1, false),
        (u32::MAX - 1, u32::MAX, true),
        (u32::MAX, u32::MAX, false),
    ] {
        let condition = Condition::MinuteBefore(Minute(boundary));
        assert_eq!(condition.validate(&world), Ok(()), "{condition:?}");
        assert_eq!(
            condition.matches(Minute(minute), &world.facts, &world.relationships),
            expected,
            "{condition:?} at minute {minute}"
        );
    }
}

#[test]
fn all_trigger_conditions_must_match_the_same_candidate_state() {
    let world = fixture_world();
    let mut snapshot = Snapshot {
        minute: Minute(4),
        facts: world.facts,
        relationships: world.relationships,
        phase: crate::Phase::Running,
        timeline: vec![],
    };
    let conditions = [
        Condition::FactAtLeast {
            fact: id("score"),
            minimum: 0,
        },
        Condition::MinuteBefore(Minute(5)),
    ];
    assert!(matches_conditions(&conditions, &snapshot));

    snapshot.minute = Minute(5);
    assert!(!matches_conditions(&conditions, &snapshot));
}

#[test]
fn validates_duplicate_and_unknown_conditional_trigger_events() {
    let world = fixture_world();
    let trigger = base_trigger();
    let rules = TriggerRules {
        conditional: vec![trigger.clone(), trigger.clone()],
        ..TriggerRules::default()
    };
    assert_eq!(
        rules.validate(&world),
        Err(DomainError::DuplicateTrigger(id("once")))
    );

    let invalid = TriggerRules {
        conditional: vec![ConditionalTrigger {
            event: id("unknown"),
            ..trigger
        }],
        ..TriggerRules::default()
    };
    assert_eq!(
        invalid.validate(&world),
        Err(DomainError::InvalidConditionalTrigger {
            trigger: id("once"),
            error: Box::new(DomainError::UnknownEvent(id("unknown"))),
        })
    );
}

#[test]
fn validates_conditional_trigger_condition_references_and_types() {
    let world = fixture_world();
    let trigger = base_trigger();
    for (case, condition, expected) in [
        (
            "unknown person",
            Condition::RelationshipAtLeast {
                person: id("unknown"),
                minimum: 1,
            },
            DomainError::UnknownPerson(id("unknown")),
        ),
        (
            "unknown person for relationship ceiling",
            Condition::RelationshipAtMost {
                person: id("unknown"),
                maximum: 1,
            },
            DomainError::UnknownPerson(id("unknown")),
        ),
        (
            "unknown fact",
            Condition::FactIs {
                fact: id("unknown"),
                value: Fact::Bool(true),
            },
            DomainError::UnknownFact(id("unknown")),
        ),
        (
            "fact type mismatch",
            Condition::FactIs {
                fact: id("flag"),
                value: Fact::Integer(1),
            },
            DomainError::FactTypeMismatch(id("flag")),
        ),
        (
            "unknown fact value",
            Condition::FactIs {
                fact: id("target"),
                value: Fact::Id(id("unknown")),
            },
            DomainError::UnknownFactValue(id("unknown")),
        ),
    ] {
        let invalid = TriggerRules {
            conditional: vec![ConditionalTrigger {
                conditions: vec![condition],
                ..trigger.clone()
            }],
            ..TriggerRules::default()
        };
        assert_eq!(
            invalid.validate(&world),
            Err(DomainError::InvalidConditionalTrigger {
                trigger: id("once"),
                error: Box::new(expected),
            }),
            "unexpected validation result for {case}"
        );
    }
}

#[test]
fn validates_weighted_event_candidates_and_total_weight_overflow() {
    let world = fixture_world();
    let eligible = WeightedEvent {
        event: Some(id("event")),
        weight: u64::MAX,
        conditions: vec![],
    };
    for (case, candidate, expected) in [
        (
            "zero event weight",
            WeightedEvent {
                weight: 0,
                ..eligible.clone()
            },
            DomainError::ZeroEventWeight,
        ),
        (
            "unknown candidate event",
            WeightedEvent {
                event: Some(id("unknown")),
                ..eligible.clone()
            },
            DomainError::UnknownEvent(id("unknown")),
        ),
        (
            "non-integer fact for candidate floor",
            WeightedEvent {
                conditions: vec![Condition::FactAtLeast {
                    fact: id("flag"),
                    minimum: 0,
                }],
                ..eligible.clone()
            },
            DomainError::FactTypeMismatch(id("flag")),
        ),
    ] {
        let invalid = TriggerRules {
            pools: BTreeMap::from([(id("pool"), vec![eligible.clone(), candidate])]),
            ..TriggerRules::default()
        };
        assert_eq!(
            invalid.validate(&world),
            Err(DomainError::InvalidWeightedEvent {
                pool: id("pool"),
                position: 2,
                error: Box::new(expected),
            }),
            "unexpected validation result for {case}"
        );
    }

    let overflow = TriggerRules {
        pools: BTreeMap::from([(
            id("pool"),
            vec![
                eligible.clone(),
                WeightedEvent {
                    event: None,
                    weight: 1,
                    ..eligible
                },
            ],
        )]),
        ..TriggerRules::default()
    };
    assert_eq!(
        overflow.validate(&world),
        Err(DomainError::WeightOverflow(id("pool")))
    );
}

#[test]
fn any_and_not_combinators_match_and_invert_nested_conditions() {
    let world = fixture_world();
    let truthy = Condition::FactIs {
        fact: id("flag"),
        value: Fact::Bool(true),
    };
    let falsy = Condition::FactAtLeast {
        fact: id("score"),
        minimum: 1,
    };

    assert!(Condition::Any(vec![falsy.clone(), truthy.clone()]).matches(
        Minute(0),
        &world.facts,
        &world.relationships
    ));
    assert!(
        !Condition::Any(vec![falsy.clone(), Condition::MinuteAtLeast(Minute(1))]).matches(
            Minute(0),
            &world.facts,
            &world.relationships
        )
    );

    assert!(!Condition::Not(Box::new(truthy.clone())).matches(
        Minute(0),
        &world.facts,
        &world.relationships
    ));
    assert!(Condition::Not(Box::new(falsy.clone())).matches(
        Minute(0),
        &world.facts,
        &world.relationships
    ));

    // 验证 Not(Any(...)) 与 Any(Not(...)) 的嵌套求值。
    let not_any_false = Condition::Not(Box::new(Condition::Any(vec![
        falsy.clone(),
        Condition::MinuteAtLeast(Minute(5)),
    ])));
    let not_any_true = Condition::Not(Box::new(Condition::Any(vec![
        falsy.clone(),
        truthy.clone(),
    ])));
    assert!(not_any_false.matches(Minute(0), &world.facts, &world.relationships));
    assert!(!not_any_true.matches(Minute(0), &world.facts, &world.relationships));

    let any_with_not_false =
        Condition::Any(vec![falsy.clone(), Condition::Not(Box::new(falsy.clone()))]);
    let any_with_not_true = Condition::Any(vec![falsy, Condition::Not(Box::new(truthy))]);
    assert!(any_with_not_false.matches(Minute(0), &world.facts, &world.relationships));
    assert!(!any_with_not_true.matches(Minute(0), &world.facts, &world.relationships));
}

#[test]
fn validates_combinator_branches_inner_references_and_depth_limit() {
    let world = fixture_world();

    assert_eq!(
        Condition::Any(vec![]).validate(&world),
        Err(DomainError::EmptyAnyCondition)
    );

    for (case, condition, expected) in [
        (
            "unknown fact inside Any",
            Condition::Any(vec![
                Condition::FactIs {
                    fact: id("flag"),
                    value: Fact::Bool(true),
                },
                Condition::FactIs {
                    fact: id("unknown"),
                    value: Fact::Bool(true),
                },
            ]),
            DomainError::UnknownFact(id("unknown")),
        ),
        (
            "fact type mismatch inside Not",
            Condition::Not(Box::new(Condition::FactAtLeast {
                fact: id("flag"),
                minimum: 1,
            })),
            DomainError::FactTypeMismatch(id("flag")),
        ),
        (
            "unknown person inside nested Not(Any)",
            Condition::Not(Box::new(Condition::Any(vec![
                Condition::RelationshipAtMost {
                    person: id("unknown"),
                    maximum: 0,
                },
            ]))),
            DomainError::UnknownPerson(id("unknown")),
        ),
        (
            "empty Any inside Not",
            Condition::Not(Box::new(Condition::Any(vec![]))),
            DomainError::EmptyAnyCondition,
        ),
    ] {
        assert_eq!(condition.validate(&world), Err(expected), "{case}");
    }

    let leaf = Condition::FactIs {
        fact: id("flag"),
        value: Fact::Bool(true),
    };
    let nest_not =
        |levels: usize| (0..levels).fold(leaf.clone(), |inner, _| Condition::Not(Box::new(inner)));
    let nest_any =
        |levels: usize| (0..levels).fold(leaf.clone(), |inner, _| Condition::Any(vec![inner]));

    assert_eq!(nest_not(MAX_CONDITION_DEPTH).validate(&world), Ok(()));
    assert_eq!(nest_any(MAX_CONDITION_DEPTH).validate(&world), Ok(()));
    assert_eq!(
        nest_not(MAX_CONDITION_DEPTH + 1).validate(&world),
        Err(DomainError::ConditionDepthExceeded {
            limit: MAX_CONDITION_DEPTH,
        })
    );
    assert_eq!(
        nest_any(MAX_CONDITION_DEPTH + 1).validate(&world),
        Err(DomainError::ConditionDepthExceeded {
            limit: MAX_CONDITION_DEPTH,
        })
    );

    // 触发规则校验应透传组合条件的空分支与超深错误。
    let invalid_trigger = TriggerRules {
        conditional: vec![ConditionalTrigger {
            conditions: vec![nest_not(MAX_CONDITION_DEPTH + 1)],
            ..base_trigger()
        }],
        ..TriggerRules::default()
    };
    assert_eq!(
        invalid_trigger.validate(&world),
        Err(DomainError::InvalidConditionalTrigger {
            trigger: id("once"),
            error: Box::new(DomainError::ConditionDepthExceeded {
                limit: MAX_CONDITION_DEPTH,
            }),
        })
    );
}
