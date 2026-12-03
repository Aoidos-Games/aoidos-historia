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
