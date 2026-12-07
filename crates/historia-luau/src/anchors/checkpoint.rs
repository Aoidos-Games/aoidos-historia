use std::collections::BTreeSet;

use historia_core::{ChoiceOriginCheckpoint, DomainError, Id, Phase, SessionCheckpoint, Snapshot};

use super::{Anchor, AnchorProgram, InvalidPolicy, ManagedEvent, State};

impl AnchorProgram {
    pub(crate) fn validate_checkpoint(
        &self,
        checkpoint: &SessionCheckpoint,
    ) -> Result<(), DomainError> {
        if self.anchors.is_empty() {
            return Ok(());
        }
        let mut pending_boundaries = BTreeSet::new();
        for entry in &checkpoint.pending {
            let minute = match self.events.get(&entry.event) {
                Some(ManagedEvent::Open(index)) => self.anchors[*index].window.start,
                Some(ManagedEvent::Close(index)) => self.anchors[*index].window.end,
                Some(ManagedEvent::Outcome) => {
                    return Err(DomainError::InvalidCheckpoint("queued anchor outcome"));
                }
                _ => continue,
            };
            if entry.source.is_some()
                || entry.minute != minute
                || !pending_boundaries.insert(&entry.event)
            {
                return Err(DomainError::InvalidCheckpoint(
                    "invalid queued anchor boundary",
                ));
            }
        }
        let snapshot = &checkpoint.snapshot;
        // 每个已结算锚点都消耗了一个选择实例，当前待选另占一个实例。
        let mut required_choices =
            u64::from(matches!(&snapshot.phase, Phase::AwaitingChoice { .. }));
        for anchor in &self.anchors {
            let state = anchor.validate_stage(snapshot, &pending_boundaries)?;
            required_choices += u64::from(state == State::Resolved);
        }
        self.validate_choice(checkpoint)?;
        if required_choices >= checkpoint.next_choice.0 {
            return Err(DomainError::InvalidCheckpoint(
                "anchor resolutions exceed the issued choice count",
            ));
        }
        Ok(())
    }

    fn validate_choice(&self, checkpoint: &SessionCheckpoint) -> Result<(), DomainError> {
        let snapshot = &checkpoint.snapshot;
        let (Phase::AwaitingChoice { choice, .. }, Some(origin)) =
            (&snapshot.phase, &checkpoint.choice_origin)
        else {
            // 通用检查负责校验阶段与来源是否同时存在。
            return Ok(());
        };
        let valid = match self.events.get(&origin.event) {
            Some(ManagedEvent::Offer(index)) => {
                let anchor = &self.anchors[*index];
                *choice == anchor.choice
                    && anchor.window.contains(&snapshot.minute)
                    && anchor.state(snapshot) == Some(State::Open)
            }
            Some(ManagedEvent::Outcome) => {
                !self.choices.contains(choice) && self.is_outcome_choice_origin(origin, snapshot)
            }
            Some(ManagedEvent::Open(_) | ManagedEvent::Close(_)) => false,
            None => !self.choices.contains(choice),
        };
        if !valid {
            return Err(DomainError::InvalidCheckpoint(
                "invalid anchor choice origin or state",
            ));
        }
        Ok(())
    }

    fn is_outcome_choice_origin(
        &self,
        origin: &ChoiceOriginCheckpoint,
        snapshot: &Snapshot,
    ) -> bool {
        let Some(
            role @ (ManagedEvent::Open(index)
            | ManagedEvent::Close(index)
            | ManagedEvent::Offer(index)),
        ) = origin
            .source
            .as_ref()
            .and_then(|source| self.events.get(source))
        else {
            return false;
        };
        let anchor = &self.anchors[*index];
        let minute = snapshot.minute;
        let in_window = anchor.window.contains(&minute);
        let invalid_callback =
            matches!(&anchor.on_invalid, InvalidPolicy::System(event) if *event == origin.event);
        match (role, anchor.state(snapshot)) {
            (ManagedEvent::Close(_), Some(State::Expired)) => {
                minute == anchor.window.end && origin.event == anchor.on_expire
            }
            (ManagedEvent::Offer(_), Some(State::Resolved)) => {
                in_window && anchor.options.values().any(|event| event == &origin.event)
            }
            (ManagedEvent::Open(_), Some(State::Invalid)) => {
                minute == anchor.window.start && invalid_callback
            }
            (ManagedEvent::Offer(_), Some(State::Invalid)) => in_window && invalid_callback,
            _ => false,
        }
    }
}

impl Anchor {
    fn state(&self, snapshot: &Snapshot) -> Option<State> {
        State::read(snapshot.facts.get(&self.fact))
    }

    fn validate_stage(
        &self,
        snapshot: &Snapshot,
        pending_boundaries: &BTreeSet<&Id>,
    ) -> Result<State, DomainError> {
        let state = self
            .state(snapshot)
            .ok_or(DomainError::InvalidCheckpoint("invalid anchor state"))?;
        let minute = snapshot.minute;
        let open_pending = pending_boundaries.contains(&self.open);
        let close_pending = pending_boundaries.contains(&self.close);
        // 同分钟内可能停在较早的事件，边界是否已执行取决于排程中是否仍有该事件。
        let opened = !open_pending && minute >= self.window.start;
        let before_close = close_pending && minute <= self.window.end;
        let closed = !close_pending && minute >= self.window.end;
        let valid = match state {
            State::Waiting => open_pending && minute <= self.window.start && before_close,
            State::Open => opened && before_close,
            State::Resolved | State::Invalid => opened && (before_close || closed),
            State::Expired => opened && closed,
        };
        if !valid {
            return Err(DomainError::InvalidCheckpoint(
                "anchor state does not match its window boundaries",
            ));
        }
        if let (State::Invalid, InvalidPolicy::End(ending)) = (state, &self.on_invalid)
            && (!self.window.contains(&minute)
                || !matches!(&snapshot.phase, Phase::Ended { key } if key == ending))
        {
            return Err(DomainError::InvalidCheckpoint("invalid anchor ending"));
        }
        Ok(state)
    }
}
