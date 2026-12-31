#![allow(clippy::expect_used)]

use super::*;

fn id(value: &str) -> Id {
    Id::new(value).expect("合法测试 ID")
}

fn trigger(conditions: Vec<Condition>) -> ConditionalTrigger {
    ConditionalTrigger {
        id: id("trigger"),
        event: id("event"),
        conditions,
    }
}

#[test]
fn nested_keys_are_indexed_once_and_candidates_are_sorted_and_unique() {
    let mut triggers = vec![
        trigger(vec![Condition::Any(vec![
            Condition::FactAtLeast {
                fact: id("score"),
                minimum: 1,
            },
            Condition::Not(Box::new(Condition::FactAtMost {
                fact: id("score"),
                maximum: 0,
            })),
        ])]),
        trigger(vec![Condition::RelationshipAtLeast {
            person: id("friend"),
            minimum: 1,
        }]),
        trigger(vec![Condition::MinuteAtLeast(Minute(5))]),
        trigger(vec![Condition::MinuteBefore(Minute(8))]),
    ];
    for ordinal in 0..8 {
        triggers.push(trigger(vec![Condition::FactIs {
            fact: id(&format!("unused-{ordinal}")),
            value: crate::Fact::Bool(true),
        }]));
    }
    let index = ConditionIndex::new(&triggers);
    let mut scratch = Vec::new();
    let Candidates::Selected(selected) = index.candidates(
        Some(Minute(4)),
        Minute(8),
        (&[id("score"), id("score")], &[id("friend"), id("friend")]),
        &mut scratch,
    ) else {
        panic!("稀疏变更应只返回命中的规则");
    };
    assert_eq!(selected, &[0, 1, 2, 3]);
}

#[test]
fn minute_ranges_exclude_previous_and_include_now() {
    let index = ConditionIndex::new(&[
        trigger(vec![Condition::MinuteAtLeast(Minute(5))]),
        trigger(vec![Condition::MinuteBefore(Minute(6))]),
        trigger(vec![Condition::MinuteAtLeast(Minute(7))]),
    ]);
    let mut scratch = Vec::new();
    let Candidates::Selected(selected) =
        index.candidates(Some(Minute(5)), Minute(6), (&[], &[]), &mut scratch)
    else {
        panic!("只跨过一个时间边界时应使用索引");
    };
    assert_eq!(selected, &[1]);

    let Candidates::Selected(selected) =
        index.candidates(Some(Minute(6)), Minute(6), (&[], &[]), &mut scratch)
    else {
        panic!("同一分钟无需重新检查时间条件");
    };
    assert!(selected.is_empty());
}

#[test]
fn missing_or_reversed_previous_minute_falls_back_to_all() {
    let index = ConditionIndex::new(&[trigger(vec![Condition::MinuteAtLeast(Minute(2))])]);
    let mut scratch = Vec::new();
    assert!(matches!(
        index.candidates(None, Minute(2), (&[], &[]), &mut scratch),
        Candidates::All
    ));
    assert!(matches!(
        index.candidates(Some(Minute(3)), Minute(2), (&[], &[]), &mut scratch),
        Candidates::All
    ));
}

#[test]
fn grouped_keys_return_complete_disjoint_ranges() {
    let index = ByKey::new(vec![(&5, 7), (&8, 3), (&1, 0), (&5, 2), (&1, 7), (&5, 2)]);
    assert_eq!(index.starts.len(), 3);
    assert_eq!(index.at(&1), &[0, 7]);
    assert_eq!(index.at(&5), &[2, 7]);
    assert!(index.at(&7).is_empty());
    assert_eq!(index.at(&8), &[3]);
    assert_eq!(index.crossed(&1, &8), &[2, 7, 3]);
    assert!(index.crossed(&8, &9).is_empty());
}

#[test]
fn dense_candidates_fall_back_to_all() {
    let triggers = vec![
        trigger(vec![Condition::FactIs {
            fact: id("shared"),
            value: crate::Fact::Bool(true),
        }]),
        trigger(vec![Condition::FactIs {
            fact: id("other"),
            value: crate::Fact::Bool(true),
        }]),
        trigger(vec![Condition::MinuteAtLeast(Minute(2))]),
        trigger(vec![Condition::MinuteBefore(Minute(4))]),
    ];
    let index = ConditionIndex::new(&triggers);
    let mut scratch = Vec::new();
    assert!(matches!(
        index.candidates(
            Some(Minute(1)),
            Minute(4),
            (&[id("shared"), id("other")], &[]),
            &mut scratch,
        ),
        Candidates::All
    ));
}
