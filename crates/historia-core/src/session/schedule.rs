use std::cmp::Reverse;
use std::collections::BinaryHeap;

use crate::{DomainError, Id, Minute};

#[derive(Clone, Debug, Default)]
pub(super) struct EventQueue {
    pending: BinaryHeap<Reverse<QueuedEvent>>,
    sequence: u64,
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) struct QueuedEvent {
    pub(super) minute: Minute,
    // 插入序号在队列中的唯一性保证后续字段不会参与比较。
    sequence: u64,
    pub(super) event: Id,
    pub(super) source: Option<Id>,
}

impl EventQueue {
    pub(super) fn push(
        &mut self,
        minute: Minute,
        event: Id,
        source: Option<Id>,
    ) -> Result<(), DomainError> {
        let sequence = self.sequence;
        self.sequence = sequence
            .checked_add(1)
            .ok_or(DomainError::SequenceOverflow)?;
        self.pending.push(Reverse(QueuedEvent {
            minute,
            sequence,
            event,
            source,
        }));
        Ok(())
    }

    pub(super) fn next_minute(&self) -> Option<Minute> {
        self.pending.peek().map(|entry| entry.0.minute)
    }

    pub(super) fn pop_due(&mut self, target: Minute) -> Option<QueuedEvent> {
        if self.next_minute()? <= target {
            return self.pending.pop().map(|entry| entry.0);
        }
        None
    }
}

#[cfg(test)]
mod tests;
