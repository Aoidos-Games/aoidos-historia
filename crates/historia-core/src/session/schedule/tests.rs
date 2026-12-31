#![allow(clippy::expect_used)]

use super::*;

#[test]
fn sequence_overflow_preserves_the_queue() {
    let mut queue = EventQueue {
        sequence: u64::MAX - 1,
        ..EventQueue::default()
    };
    let event = Id::new("last").expect("valid event ID");
    queue
        .push(Minute(1), event.clone(), None)
        .expect("last available sequence");

    assert_eq!(
        queue.push(Minute(0), event.clone(), None),
        Err(DomainError::SequenceOverflow)
    );
    assert_eq!(queue.next_minute(), Some(Minute(1)));
    assert_eq!(
        queue.pop_due(Minute(1)).map(|queued| queued.event),
        Some(event)
    );
    assert_eq!(queue.next_minute(), None);
}

fn event(name: &str) -> Id {
    Id::new(name).expect("合法事件标识")
}

#[test]
fn rollback_removes_new_events_and_restores_old_events_at_same_minute() {
    let mut queue = EventQueue::default();
    queue
        .push(Minute(5), event("old"), None)
        .expect("排入已有事件");
    queue
        .push(Minute(5), event("older"), None)
        .expect("排入第二个已有事件");
    let mut undo = queue.begin_undo();

    assert_eq!(
        undo.pop(&mut queue, None).map(|item| item.sequence),
        Some(0)
    );
    queue
        .push(Minute(5), event("new"), Some(event("old")))
        .expect("排入新增事件");
    assert_eq!(
        undo.pop(&mut queue, None).map(|item| item.sequence),
        Some(1)
    );
    assert_eq!(
        undo.pop(&mut queue, None).map(|item| item.sequence),
        Some(2)
    );

    queue
        .push(Minute(8), event("future"), Some(event("old")))
        .expect("安排尚未到期的新事件");
    undo.rollback(&mut queue);
    assert_eq!(queue.sequence, 2);
    assert_eq!(queue.pop_next().map(|item| item.sequence), Some(0));
    assert_eq!(queue.pop_next().map(|item| item.sequence), Some(1));
    assert_eq!(queue.pop_next(), None);
}

#[test]
fn pop_through_obeys_limit_and_rollback_restores_partially_popped_queue() {
    let mut queue = EventQueue::default();
    for (minute, name) in [(1, "one"), (2, "two"), (3, "three")] {
        queue
            .push(Minute(minute), event(name), None)
            .expect("排入测试事件");
    }
    let mut undo = queue.begin_undo();

    assert_eq!(
        undo.pop(&mut queue, Some(Minute(2)))
            .map(|item| item.minute),
        Some(Minute(1))
    );
    assert_eq!(
        undo.pop(&mut queue, Some(Minute(2)))
            .map(|item| item.minute),
        Some(Minute(2))
    );
    assert_eq!(undo.pop(&mut queue, Some(Minute(2))), None);

    undo.rollback(&mut queue);
    assert_eq!(queue.pop_next().map(|item| item.minute), Some(Minute(1)));
    assert_eq!(queue.pop_next().map(|item| item.minute), Some(Minute(2)));
    assert_eq!(queue.pop_next().map(|item| item.minute), Some(Minute(3)));
}

#[test]
fn rollback_without_new_schedules_restores_sequence_and_popped_event() {
    let mut queue = EventQueue::default();
    queue
        .push(Minute(2), event("old"), None)
        .expect("排入已有事件");
    let mut undo = queue.begin_undo();
    assert!(undo.pop(&mut queue, None).is_some());

    undo.rollback(&mut queue);
    assert_eq!(queue.sequence, 1);
    assert_eq!(queue.pop_next().map(|item| item.sequence), Some(0));
}

#[test]
fn dropping_undo_commits_pops_and_new_schedules() {
    let mut queue = EventQueue::default();
    queue
        .push(Minute(1), event("old"), None)
        .expect("排入已有事件");
    let mut undo = queue.begin_undo();
    assert!(undo.pop(&mut queue, None).is_some());
    queue
        .push(Minute(2), event("new"), None)
        .expect("排入新增事件");
    drop(undo);

    assert_eq!(queue.sequence, 2);
    assert_eq!(queue.pop_next().map(|item| item.sequence), Some(1));
    assert_eq!(queue.pop_next(), None);
}
