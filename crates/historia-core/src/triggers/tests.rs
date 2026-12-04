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
