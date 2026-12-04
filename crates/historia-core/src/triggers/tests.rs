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

#[test]
fn validates_trigger_references_and_weight_positions() {
    let id = |value| Id::new(value).expect("valid ID");
    let world = World {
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
    };
    let trigger = ConditionalTrigger {
        id: id("once"),
        event: id("event"),
        conditions: vec![],
    };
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
            ..trigger.clone()
        }],
        ..TriggerRules::default()
    };
    assert!(
        matches!(invalid.validate(&world), Err(DomainError::InvalidConditionalTrigger { trigger, error })
        if trigger == id("once") && *error == DomainError::UnknownEvent(id("unknown")))
    );

    for (condition, expected) in [
        (
            Condition::RelationshipAtLeast {
                person: id("unknown"),
                minimum: 1,
            },
            DomainError::UnknownPerson(id("unknown")),
        ),
        (
            Condition::FactIs {
                fact: id("unknown"),
                value: Fact::Bool(true),
            },
            DomainError::UnknownFact(id("unknown")),
        ),
        (
            Condition::FactIs {
                fact: id("flag"),
                value: Fact::Integer(1),
            },
            DomainError::FactTypeMismatch(id("flag")),
        ),
        (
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
        assert!(
            matches!(invalid.validate(&world), Err(DomainError::InvalidConditionalTrigger { trigger, error })
            if trigger == id("once") && *error == expected)
        );
    }

    let eligible = WeightedEvent {
        event: Some(id("event")),
        weight: u64::MAX,
        conditions: vec![],
    };
    for (candidate, expected) in [
        (
            WeightedEvent {
                weight: 0,
                ..eligible.clone()
            },
            DomainError::ZeroEventWeight,
        ),
        (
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
        assert!(
            matches!(invalid.validate(&world), Err(DomainError::InvalidWeightedEvent { pool, position: 2, error })
            if pool == id("pool") && *error == expected)
        );
    }
    let invalid = TriggerRules {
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
        invalid.validate(&world),
        Err(DomainError::WeightOverflow(id("pool")))
    );
}
