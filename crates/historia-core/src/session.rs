use std::collections::{BTreeMap, BTreeSet};
use std::mem::discriminant;

use crate::model::validate_fact_value;
use crate::triggers::matches_conditions;
use crate::{
    ApplyError, ChoiceInstance, Command, Context, DomainError, Event, Id, Intent, Minute, Moment,
    Phase, Rules, Snapshot, TraceStep, TriggerRules, World,
};

mod checkpoint;
mod schedule;

pub use checkpoint::{
    ChoiceOriginCheckpoint, QueuedEventCheckpoint, RngCheckpoint, SessionCheckpoint,
};
use schedule::EventQueue;

/// 单条推进意图允许处理的事件数。
pub const MAX_EVENTS_PER_INTENT: usize = 256;

/// 单次规则求值允许返回的命令数。
pub const MAX_COMMANDS_PER_EVENT: usize = 64;

/// 一次经历的模拟会话，统一持有已提交的状态与排程。
#[derive(Debug)]
pub struct Session {
    declarations: Declarations,
    state: State,
}

#[derive(Debug)]
struct Declarations {
    protagonist: Id,
    people: BTreeSet<Id>,
    events: BTreeSet<Id>,
    choices: BTreeMap<Id, BTreeSet<Id>>,
    messages: BTreeSet<String>,
    triggers: TriggerRules,
}

#[derive(Clone, Debug)]
struct State {
    snapshot: Snapshot,
    queue: EventQueue,
    next_choice: ChoiceInstance,
    choice_origin: Option<ChoiceOriginCheckpoint>,
    triggered: BTreeSet<Id>,
    random: u64,
}

impl Session {
    /// 从剧本起点创建会话，按声明顺序安排初始事件。
    ///
    /// # Errors
    ///
    /// 初始世界有非法声明或排程序号超出范围时返回错误。
    pub fn new(world: World) -> Result<Self, DomainError> {
        Self::with_triggers(world, TriggerRules::default(), 0)
    }

    /// 初始化会话并用给定种子建立随机状态。初始排程之后检查条件规则。
    ///
    /// # Errors
    ///
    /// 初始世界或规则有非法声明，或初始事件的排程序号超出范围时返回错误。
    pub fn with_triggers(
        world: World,
        triggers: TriggerRules,
        seed: u64,
    ) -> Result<Self, DomainError> {
        world.validate()?;
        triggers.validate(&world)?;
        let mut queue = EventQueue::default();
        for scheduled in world.schedule {
            queue.push(scheduled.minute, scheduled.event, None)?;
        }

        let mut session = Self {
            declarations: Declarations {
                protagonist: world.protagonist,
                people: world.people,
                events: world.events,
                choices: world.choices,
                messages: world.messages,
                triggers,
            },
            state: State {
                snapshot: Snapshot {
                    minute: Minute(0),
                    facts: world.facts,
                    relationships: world.relationships,
                    phase: Phase::Running,
                    timeline: Vec::new(),
                },
                queue,
                next_choice: ChoiceInstance(1),
                choice_origin: None,
                triggered: BTreeSet::new(),
                random: seed,
            },
        };
        session
            .state
            .check_conditions(&session.declarations.triggers, None)?;
        Ok(session)
    }

    /// 读取最后一次成功提交后的快照。
    pub fn snapshot(&self) -> &Snapshot {
        &self.state.snapshot
    }

    /// 查询排程中最早的分钟，可能与当前分钟相同。
    pub fn next_event_minute(&self) -> Option<Minute> {
        self.state.queue.next_minute()
    }

    /// 在候选状态中执行意图，成功后一次提交。
    ///
    /// # Errors
    ///
    /// 意图或命令非法、超过处理上限或规则求值失败时，保留上一次成功的状态和排程。
    pub fn apply<R: Rules>(
        &mut self,
        intent: Intent,
        rules: &mut R,
    ) -> Result<(), ApplyError<R::Error>> {
        self.apply_with_trace(intent, rules, &mut None)
    }

    /// 执行意图，将尝试过的规则回调追加到轨迹，意图回滚时也保留轨迹。
    ///
    /// # Errors
    ///
    /// 与 [`Self::apply`] 一致。返回错误时，轨迹中的命令均未提交。
    pub fn apply_traced<R: Rules>(
        &mut self,
        intent: Intent,
        rules: &mut R,
        trace: &mut Vec<TraceStep>,
    ) -> Result<(), ApplyError<R::Error>> {
        self.apply_with_trace(intent, rules, &mut Some(trace))
    }

    fn apply_with_trace<R: Rules>(
        &mut self,
        intent: Intent,
        rules: &mut R,
        trace: &mut Option<&mut Vec<TraceStep>>,
    ) -> Result<(), ApplyError<R::Error>> {
        let candidate = match intent {
            Intent::AdvanceTo(target) => {
                if self.snapshot().phase != Phase::Running {
                    return Err(DomainError::AdvanceUnavailable.into());
                }
                self.state.validate_minute(target)?;
                let mut candidate = self.state.clone();
                candidate.advance(target, rules, &self.declarations, trace)?;
                candidate
            }
            Intent::Choose { instance, option } => {
                let event = self.state.choice_event(instance, option)?;
                let mut candidate = self.state.clone();
                candidate.choice_origin = None;
                candidate.snapshot.phase = Phase::Running;
                candidate.evaluate(&event, rules, &self.declarations, trace)?;
                candidate
            }
        };
        self.state = candidate;
        Ok(())
    }
}

impl State {
    fn validate_minute(&self, target: Minute) -> Result<(), DomainError> {
        if target < self.snapshot.minute {
            return Err(DomainError::PastMinute {
                current: self.snapshot.minute,
                requested: target,
            });
        }
        Ok(())
    }

    fn choice_event(&self, received: ChoiceInstance, option: Id) -> Result<Event, DomainError> {
        let (
            Phase::AwaitingChoice {
                instance,
                choice,
                options,
            },
            Some(origin),
        ) = (&self.snapshot.phase, &self.choice_origin)
        else {
            return Err(DomainError::ChooseUnavailable);
        };
        if received != *instance {
            return Err(DomainError::StaleChoice {
                expected: *instance,
                received,
            });
        }
        if options.binary_search(&option).is_err() {
            return Err(DomainError::UnknownOption {
                choice: choice.clone(),
                option,
            });
        }

        Ok(Event::ChoiceMade {
            event: origin.event.clone(),
            minute: self.snapshot.minute,
            source: origin.source.clone(),
            choice: choice.clone(),
            option,
        })
    }

    fn advance<R: Rules>(
        &mut self,
        target: Minute,
        rules: &mut R,
        declarations: &Declarations,
        trace: &mut Option<&mut Vec<TraceStep>>,
    ) -> Result<(), ApplyError<R::Error>> {
        for _ in 0..MAX_EVENTS_PER_INTENT {
            let Some(queued) = self.queue.pop_due(target) else {
                self.snapshot.minute = target;
                return Ok(());
            };
            self.snapshot.minute = queued.minute;
            let event = Event::ScheduledEvent {
                event: queued.event,
                minute: queued.minute,
                source: queued.source,
            };
            self.evaluate(&event, rules, declarations, trace)?;
            if self.snapshot.phase != Phase::Running {
                return Ok(());
            }
        }
        if self
            .queue
            .next_minute()
            .is_some_and(|minute| minute <= target)
        {
            return Err(DomainError::EventLimitExceeded {
                limit: MAX_EVENTS_PER_INTENT,
            }
            .into());
        }
        self.snapshot.minute = target;
        Ok(())
    }

    fn evaluate<R: Rules>(
        &mut self,
        event: &Event,
        rules: &mut R,
        declarations: &Declarations,
        trace: &mut Option<&mut Vec<TraceStep>>,
    ) -> Result<(), ApplyError<R::Error>> {
        let context = Context {
            protagonist: &declarations.protagonist,
            facts: &self.snapshot.facts,
            relationships: &self.snapshot.relationships,
        };
        let evaluated = rules.evaluate(event, context);
        if let Some(trace) = trace {
            trace.push(TraceStep {
                event: event.clone(),
                commands: evaluated.as_ref().ok().cloned(),
            });
        }
        let commands = evaluated.map_err(|error| ApplyError::Rules {
            event: event.id().clone(),
            error,
        })?;
        if commands.len() > MAX_COMMANDS_PER_EVENT {
            return Err(ApplyError::CommandLimitExceeded {
                event: event.id().clone(),
                count: commands.len(),
                limit: MAX_COMMANDS_PER_EVENT,
            });
        }
        for (index, command) in commands.into_iter().enumerate() {
            self.apply_command(command, event, declarations)
                .map_err(|error| ApplyError::InvalidCommand {
                    event: event.id().clone(),
                    position: index + 1,
                    error,
                })?;
        }
        self.check_conditions(&declarations.triggers, Some(event.id()))?;
        Ok(())
    }

    fn check_conditions(
        &mut self,
        rules: &TriggerRules,
        source: Option<&Id>,
    ) -> Result<(), DomainError> {
        for trigger in &rules.conditional {
            if !self.triggered.contains(&trigger.id)
                && matches_conditions(&trigger.conditions, &self.snapshot)
            {
                self.queue
                    .push(self.snapshot.minute, trigger.event.clone(), source.cloned())?;
                self.triggered.insert(trigger.id.clone());
            }
        }
        Ok(())
    }

    fn apply_command(
        &mut self,
        command: Command,
        source: &Event,
        declarations: &Declarations,
    ) -> Result<(), DomainError> {
        match command {
            Command::SetFact { fact, value } => {
                let Some(current) = self.snapshot.facts.get_mut(&fact) else {
                    return Err(DomainError::UnknownFact(fact));
                };
                if discriminant(current) != discriminant(&value) {
                    return Err(DomainError::FactTypeMismatch(fact));
                }
                validate_fact_value(
                    &value,
                    &declarations.people,
                    &declarations.events,
                    &declarations.choices,
                )?;
                *current = value;
            }
            Command::AdjustRelationship { person, delta } => {
                if !declarations.people.contains(&person) {
                    return Err(DomainError::UnknownPerson(person));
                }
                let current = self
                    .snapshot
                    .relationships
                    .entry(person.clone())
                    .or_default();
                *current = current
                    .checked_add(delta)
                    .ok_or(DomainError::RelationshipOverflow(person))?;
            }
            Command::ScheduleEvent { event, minute } => {
                declarations.validate_event(&event)?;
                self.validate_minute(minute)?;
                self.queue.push(minute, event, Some(source.id().clone()))?;
            }
            Command::DrawEvent { pool } => {
                if let Some(event) =
                    declarations
                        .triggers
                        .draw(&pool, &self.snapshot, &mut self.random)?
                {
                    self.queue.push(
                        self.snapshot.minute,
                        event.clone(),
                        Some(source.id().clone()),
                    )?;
                }
            }
            Command::OfferChoice { choice } => {
                self.validate_transition()?;
                let Some(options) = declarations.choices.get(&choice) else {
                    return Err(DomainError::UnknownChoice(choice));
                };
                let instance = self.next_choice;
                self.next_choice = ChoiceInstance(
                    instance
                        .0
                        .checked_add(1)
                        .ok_or(DomainError::ChoiceInstanceOverflow)?,
                );
                self.choice_origin = Some(ChoiceOriginCheckpoint {
                    event: source.id().clone(),
                    source: source.source().cloned(),
                });
                self.snapshot.phase = Phase::AwaitingChoice {
                    instance,
                    choice,
                    options: options.iter().cloned().collect(),
                };
            }
            Command::RecordMoment { key } => {
                declarations.validate_message(&key)?;
                self.snapshot.timeline.push(Moment {
                    minute: self.snapshot.minute,
                    key,
                });
            }
            Command::EndSession { key } => {
                self.validate_transition()?;
                declarations.validate_message(&key)?;
                self.snapshot.phase = Phase::Ended { key };
            }
        }
        Ok(())
    }

    fn validate_transition(&self) -> Result<(), DomainError> {
        if self.snapshot.phase != Phase::Running {
            return Err(DomainError::TransitionUnavailable);
        }
        Ok(())
    }
}

impl Declarations {
    fn validate_event(&self, id: &Id) -> Result<(), DomainError> {
        if !self.events.contains(id) {
            return Err(DomainError::UnknownEvent(id.clone()));
        }
        Ok(())
    }

    fn validate_message(&self, key: &str) -> Result<(), DomainError> {
        if !self.messages.contains(key) {
            return Err(DomainError::UnknownMessage(key.to_owned()));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
