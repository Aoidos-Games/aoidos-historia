use std::cmp::{Ordering, Reverse};
use std::collections::BinaryHeap;

use crate::{DomainError, Id, Minute};

/// 排程队列中的待办事件，按 `(minute, sequence)` 确定性排序。
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct QueuedEvent {
    pub(super) minute: Minute,
    pub(super) sequence: u64,
    pub(super) event: Id,
    pub(super) source: Option<Id>,
}

impl Ord for QueuedEvent {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.minute, self.sequence)
            .cmp(&(other.minute, other.sequence))
            .then_with(|| (&self.event, &self.source).cmp(&(&other.event, &other.source)))
    }
}

impl PartialOrd for QueuedEvent {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[derive(Debug, Default)]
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

    pub(super) fn begin_undo(&self) -> QueueUndo {
        QueueUndo {
            start_sequence: self.sequence,
            popped: Vec::new(),
        }
    }

    pub(super) fn next_minute(&self) -> Option<Minute> {
        self.pending.peek().map(|entry| entry.0.minute)
    }

    fn pop_next(&mut self) -> Option<QueuedEvent> {
        self.pending.pop().map(|entry| entry.0)
    }

    fn pop_due(&mut self, target: Minute) -> Option<QueuedEvent> {
        if self.next_minute()? <= target {
            return self.pop_next();
        }
        None
    }
}

/// 仅记录事务中出队的旧事件。新排程通过 sequence 范围识别并在回滚时清除。
pub(super) struct QueueUndo {
    start_sequence: u64,
    popped: Vec<QueuedEvent>,
}

impl QueueUndo {
    pub(super) fn pop(
        &mut self,
        queue: &mut EventQueue,
        through: Option<Minute>,
    ) -> Option<QueuedEvent> {
        let event = match through {
            Some(limit) => queue.pop_due(limit)?,
            None => queue.pop_next()?,
        };
        if event.sequence < self.start_sequence {
            self.popped.push(event.clone());
        }
        Some(event)
    }

    pub(super) fn rollback(&mut self, queue: &mut EventQueue) {
        if queue.sequence > self.start_sequence {
            queue
                .pending
                .retain(|entry| entry.0.sequence < self.start_sequence);
        }
        queue.pending.extend(self.popped.drain(..).map(Reverse));
        queue.sequence = self.start_sequence;
    }
}

#[cfg(test)]
mod tests;
