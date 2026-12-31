//! 已校验的意图独占状态。在显式提交之前，返回错误或展开都会执行撤销。

use std::mem;

use crate::triggers::{Candidates, matches_conditions};
use crate::{
    ApplyError, ChoiceInstance, Command, Context, DomainError, Event, Fact, Id, Minute, Moment,
    Phase, RuleEvaluation, Rules, TraceStep,
};

use super::schedule::QueueUndo;
use super::{
    Advance, ChoiceOrigin, Declarations, MAX_COMMANDS_PER_EVENT, MAX_EVENTS_PER_INTENT, State,
};

#[must_use = "未显式提交的事务将在离开作用域时撤销"]
pub(super) struct Transaction<'a> {
    state: &'a mut State,
    declarations: &'a Declarations,
    before: Option<Before>,
    queue: QueueUndo,
    facts: Vec<(Id, Fact)>,
    relationships: Vec<(Id, Option<i32>)>,
    triggered: Vec<usize>,
    candidates: Vec<usize>,
}

struct Before {
    checked_at: Option<Minute>,
    minute: Minute,
    phase: Phase,
    timeline_len: usize,
    next_choice: ChoiceInstance,
    choice_origin: Option<ChoiceOrigin>,
    random: u64,
}

impl Drop for Transaction<'_> {
    fn drop(&mut self) {
        let Some(before) = self.before.take() else {
            return;
        };
        let state = &mut *self.state;
        // 回调可能已观察到本次意图的中间写入，回滚后的首次求值必须重建上下文。
        state.context.invalidate();
        state.checked_at = before.checked_at;
        state.snapshot.minute = before.minute;
        state.snapshot.phase = before.phase;
        state.snapshot.timeline.truncate(before.timeline_len);
        state.next_choice = before.next_choice;
        state.choice_origin = before.choice_origin;
        state.random = before.random;
        self.queue.rollback(&mut state.queue);
        for &index in &self.triggered {
            state
                .triggered
                .remove(&self.declarations.triggers.conditional[index].id);
        }
        // 每次写入记录紧邻的旧值。逆序恢复同一个键的多次修改，关系缺省和显式零值须区分。
        for (fact, previous) in self.facts.drain(..).rev() {
            state.snapshot.facts.insert(fact, previous);
        }
        for (person, previous) in self.relationships.drain(..).rev() {
            if let Some(value) = previous {
                state.snapshot.relationships.insert(person, value);
            } else {
                state.snapshot.relationships.remove(&person);
            }
        }
    }
}

impl<'a> Transaction<'a> {
    // 初始检查和通过校验的意图从运行态开始。若正在选择，将原阶段和来源移入日志。
    pub(super) fn begin(state: &'a mut State, declarations: &'a Declarations) -> Self {
        let before = Before {
            checked_at: state.checked_at,
            minute: state.snapshot.minute,
            phase: mem::replace(&mut state.snapshot.phase, Phase::Running),
            timeline_len: state.snapshot.timeline.len(),
            next_choice: state.next_choice,
            choice_origin: state.choice_origin.take(),
            random: state.random,
        };
        Self {
            queue: state.queue.begin_undo(),
            state,
            declarations,
            before: Some(before),
            facts: Vec::new(),
            relationships: Vec::new(),
            triggered: Vec::new(),
            candidates: Vec::new(),
        }
    }

    pub(super) fn commit(mut self) {
        self.before = None;
    }

    pub(super) fn advance<R: Rules>(
        &mut self,
        advance: Advance,
        rules: &mut R,
        trace: &mut Option<&mut Vec<TraceStep>>,
    ) -> Result<(), ApplyError<R::Error>> {
        let mut stop_at = match advance {
            Advance::Fixed(target) => Some(target),
            Advance::StoryPoint => None,
        };
        for _ in 0..MAX_EVENTS_PER_INTENT {
            let next = self.queue.pop(&mut self.state.queue, stop_at);
            let Some(queued) = next else {
                if let Some(target) = stop_at {
                    self.state.snapshot.minute = target;
                }
                return Ok(());
            };
            self.state.snapshot.minute = queued.minute;
            let moment_count = self.state.snapshot.timeline.len();
            let event = Event::ScheduledEvent {
                event: queued.event,
                minute: queued.minute,
                source: queued.source,
            };
            self.evaluate(&event, rules, trace)?;
            if self.state.snapshot.phase != Phase::Running {
                return Ok(());
            }
            if stop_at.is_none()
                && (self.state.snapshot.timeline.len() > moment_count
                    || rules.is_story_event(&event))
            {
                stop_at = Some(queued.minute);
            }
        }
        if let Advance::Fixed(target) = advance {
            if self
                .state
                .queue
                .next_minute()
                .is_some_and(|minute| minute <= target)
            {
                return Err(DomainError::EventLimitExceeded {
                    limit: MAX_EVENTS_PER_INTENT,
                }
                .into());
            }
            self.state.snapshot.minute = target;
        }
        Ok(())
    }

    pub(super) fn evaluate<R: Rules>(
        &mut self,
        event: &Event,
        rules: &mut R,
        trace: &mut Option<&mut Vec<TraceStep>>,
    ) -> Result<(), ApplyError<R::Error>> {
        let context = Context {
            protagonist: &self.declarations.protagonist,
            facts: &self.state.snapshot.facts,
            relationships: &self.state.snapshot.relationships,
        };
        let evaluated = self.state.context.evaluate(rules, event, context);
        if let Some(trace) = trace {
            evaluated.append_trace(event, trace);
        }
        let (delegation, commands) = match evaluated {
            RuleEvaluation::Direct(commands) => (None, commands),
            RuleEvaluation::Host(commands) => (None, Ok(commands)),
            RuleEvaluation::Delegated {
                transition,
                callback,
                commands,
            } => (Some((callback, transition)), commands),
        };
        let (origin, transition) = match delegation {
            Some((ref callback, transition)) => (callback, Some(transition)),
            None => (event, None),
        };
        if transition.is_some() {
            if !matches!(origin, Event::ScheduledEvent { minute, source: Some(source), .. }
                if *minute == self.state.snapshot.minute && source == event.id())
            {
                return Err(ApplyError::InvalidCallback {
                    event: event.id().clone(),
                    callback: origin.id().clone(),
                });
            }
            self.declarations
                .view(&self.state.snapshot.facts)
                .validate_event(origin.id())?;
        }
        let commands = commands.map_err(|error| ApplyError::Rules {
            event: origin.id().clone(),
            error,
        })?;
        let limit = MAX_COMMANDS_PER_EVENT - usize::from(transition.is_some());
        if commands.len() > limit {
            return Err(ApplyError::CommandLimitExceeded {
                event: origin.id().clone(),
                count: commands.len(),
                limit,
            });
        }
        if let Some(transition) = transition {
            self.apply_command(transition, event)
                .map_err(|error| ApplyError::InvalidCommand {
                    event: event.id().clone(),
                    position: 1,
                    error,
                })?;
        }
        for (index, command) in commands.into_iter().enumerate() {
            self.apply_command(command, origin)
                .map_err(|error| ApplyError::InvalidCommand {
                    event: origin.id().clone(),
                    position: index + 1,
                    error,
                })?;
        }
        self.check_conditions(Some(origin.id()))?;
        Ok(())
    }

    pub(super) fn check_conditions(&mut self, source: Option<&Id>) -> Result<(), DomainError> {
        let state = &mut *self.state;
        let triggers = &self.declarations.triggers.conditional;
        let minute = state.snapshot.minute;
        let candidates = self.declarations.conditions.candidates(
            state.checked_at,
            minute,
            state.context.pending(),
            &mut self.candidates,
        );
        // 只缩小候选范围。完整条件和入队顺序仍以原声明为准。
        let check = |index: usize| -> Result<(), DomainError> {
            let trigger = &triggers[index];
            if !state.triggered.contains(&trigger.id)
                && matches_conditions(&trigger.conditions, &state.snapshot)
            {
                state
                    .queue
                    .push(minute, trigger.event.clone(), source.cloned())?;
                state.triggered.insert(trigger.id.clone());
                self.triggered.push(index);
            }
            Ok(())
        };
        match candidates {
            Candidates::All => (0..triggers.len()).try_for_each(check)?,
            Candidates::Selected(indices) => indices.iter().copied().try_for_each(check)?,
        }
        state.checked_at = Some(minute);
        Ok(())
    }

    fn apply_command(&mut self, command: Command, source: &Event) -> Result<(), DomainError> {
        match command {
            Command::SetFact { fact, value } => {
                self.declarations
                    .view(&self.state.snapshot.facts)
                    .validate_fact_assignment(&fact, &value)?;
                let Some(current) = self.state.snapshot.facts.get_mut(&fact) else {
                    return Err(DomainError::UnknownFact(fact));
                };
                self.state.context.record_fact(&fact);
                self.facts.push((fact, mem::replace(current, value)));
            }
            Command::AdjustFact { fact, delta } => {
                let Some(current) = self.state.snapshot.facts.get_mut(&fact) else {
                    return Err(DomainError::UnknownFact(fact));
                };
                let Fact::Integer(value) = current else {
                    return Err(DomainError::FactTypeMismatch(fact));
                };
                let Some(next) = value.checked_add(delta) else {
                    return Err(DomainError::FactOverflow(fact));
                };
                self.state.context.record_fact(&fact);
                self.facts.push((fact, Fact::Integer(*value)));
                *value = next;
            }
            Command::AdjustRelationship { person, delta } => {
                self.declarations
                    .view(&self.state.snapshot.facts)
                    .validate_person(&person)?;
                self.state.context.record_relationship(&person);
                let relationships = &mut self.state.snapshot.relationships;
                if let Some(current) = relationships.get_mut(&person) {
                    let Some(next) = current.checked_add(delta) else {
                        return Err(DomainError::RelationshipOverflow(person));
                    };
                    self.relationships.push((person, Some(*current)));
                    *current = next;
                } else {
                    relationships.insert(person.clone(), delta);
                    self.relationships.push((person, None));
                }
            }
            Command::ScheduleEvent { event, minute } => {
                self.declarations
                    .view(&self.state.snapshot.facts)
                    .validate_event(&event)?;
                self.state.validate_minute(minute)?;
                self.state
                    .queue
                    .push(minute, event, Some(source.id().clone()))?;
            }
            Command::DrawEvent { pool } => {
                if let Some(event) = self.declarations.triggers.draw(
                    &pool,
                    &self.state.snapshot,
                    &mut self.state.random,
                )? {
                    self.state.queue.push(
                        self.state.snapshot.minute,
                        event.clone(),
                        Some(source.id().clone()),
                    )?;
                }
            }
            Command::OfferChoice { choice } => {
                self.validate_transition()?;
                let Some(options) = self.declarations.choices.get(&choice) else {
                    return Err(DomainError::UnknownChoice(choice));
                };
                let instance = self.state.next_choice;
                self.state.next_choice = ChoiceInstance(
                    instance
                        .0
                        .checked_add(1)
                        .ok_or(DomainError::ChoiceInstanceOverflow)?,
                );
                self.state.choice_origin = Some(ChoiceOrigin {
                    event: source.id().clone(),
                    source: source.source().cloned(),
                });
                self.state.snapshot.phase = Phase::AwaitingChoice {
                    instance,
                    choice,
                    options: options.iter().cloned().collect(),
                };
            }
            Command::RecordMoment { key } => {
                self.declarations
                    .view(&self.state.snapshot.facts)
                    .validate_message(&key)?;
                self.state.snapshot.timeline.push(Moment {
                    minute: self.state.snapshot.minute,
                    key,
                });
            }
            Command::EndSession { key } => {
                self.validate_transition()?;
                self.declarations
                    .view(&self.state.snapshot.facts)
                    .validate_message(&key)?;
                self.state.snapshot.phase = Phase::Ended { key };
            }
        }
        Ok(())
    }

    fn validate_transition(&self) -> Result<(), DomainError> {
        if self.state.snapshot.phase != Phase::Running {
            return Err(DomainError::TransitionUnavailable);
        }
        Ok(())
    }
}
