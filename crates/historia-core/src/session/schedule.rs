use std::cmp::Reverse;
use std::collections::BinaryHeap;

use crate::{DomainError, Id, Minute};

use super::QueuedEventCheckpoint as QueuedEvent;

#[derive(Clone, Debug, Default)]
pub(super) struct EventQueue {
    pending: BinaryHeap<Reverse<QueuedEvent>>,
    sequence: u64,
}

impl EventQueue {
    pub(super) fn checkpoint(&self) -> (Vec<QueuedEvent>, u64) {
        let mut pending: Vec<_> = self.pending.iter().map(|entry| entry.0.clone()).collect();
        pending.sort_unstable();
        (pending, self.sequence)
    }

    pub(super) fn restore(pending: Vec<QueuedEvent>, sequence: u64) -> Self {
        let pending: Vec<_> = pending.into_iter().map(Reverse).collect();
        Self {
            pending: BinaryHeap::from(pending),
            sequence,
        }
    }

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
