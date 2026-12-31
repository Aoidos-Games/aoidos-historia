use std::collections::{BTreeMap, BTreeSet};

use crate::model::DeclarationView;
use crate::rules::ContextTracker;
use crate::triggers::ConditionIndex;
use crate::{
    ApplyError, ChoiceInstance, DomainError, Event, Fact, Id, Intent, Minute, Phase, Rules,
    Snapshot, TraceStep, TriggerRules, World,
};

mod checkpoint;
mod schedule;
mod transaction;

pub use checkpoint::{
    ChoiceOriginCheckpoint, QueuedEventCheckpoint, RngCheckpoint, SessionCheckpoint,
};
use schedule::EventQueue;
use transaction::Transaction;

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

enum Advance {
    Fixed(Minute),
    StoryPoint,
}

#[derive(Debug)]
struct Declarations {
    protagonist: Id,
    people: BTreeSet<Id>,
    events: BTreeSet<Id>,
    choices: BTreeMap<Id, BTreeSet<Id>>,
    messages: BTreeSet<String>,
    triggers: TriggerRules,
    conditions: ConditionIndex,
}

/// 当前待选操作的事件和安排该事件的来源。
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct ChoiceOrigin {
    pub(super) event: Id,
    pub(super) source: Option<Id>,
}

#[derive(Debug)]
struct State {
    context: ContextTracker,
    snapshot: Snapshot,
    queue: EventQueue,
    next_choice: ChoiceInstance,
    choice_origin: Option<ChoiceOrigin>,
    triggered: BTreeSet<Id>,
    // 上次实际检查条件的分钟。仅时钟空转时保留原值。
    checked_at: Option<Minute>,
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
                conditions: ConditionIndex::new(&triggers.conditional),
                triggers,
            },
            state: State {
                context: ContextTracker::default(),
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
                checked_at: None,
                random: seed,
            },
        };
        let mut initial = Transaction::begin(&mut session.state, &session.declarations);
        initial.check_conditions(None)?;
        initial.commit();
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

    /// 在事务内按顺序执行意图，成功后一次提交。
    /// 剧情推进到达事件处理上限时，提交已处理的事件并保留剩余排程。
    ///
    /// # Errors
    ///
    /// 意图或命令非法、定时推进超过处理上限或规则求值失败时，保留上一次成功的状态和排程。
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
        match intent {
            Intent::AdvanceTo(target) => self.advance(Advance::Fixed(target), rules, trace),
            Intent::AdvanceToStoryPoint => self.advance(Advance::StoryPoint, rules, trace),
            Intent::Choose { instance, option } => {
                let event = self.state.choice_event(instance, option)?;
                let mut transaction = Transaction::begin(&mut self.state, &self.declarations);
                transaction.evaluate(&event, rules, trace)?;
                transaction.commit();
                Ok(())
            }
        }
    }

    fn advance<R: Rules>(
        &mut self,
        advance: Advance,
        rules: &mut R,
        trace: &mut Option<&mut Vec<TraceStep>>,
    ) -> Result<(), ApplyError<R::Error>> {
        if self.snapshot().phase != Phase::Running {
            return Err(DomainError::AdvanceUnavailable.into());
        }
        if let Advance::Fixed(target) = advance {
            self.state.validate_minute(target)?;
        }
        let mut transaction = Transaction::begin(&mut self.state, &self.declarations);
        transaction.advance(advance, rules, trace)?;
        transaction.commit();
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
}

impl Declarations {
    pub(super) fn view<'a>(&'a self, facts: &'a BTreeMap<Id, Fact>) -> DeclarationView<'a> {
        DeclarationView {
            people: &self.people,
            events: &self.events,
            choices: &self.choices,
            facts,
            messages: &self.messages,
        }
    }
}

#[cfg(test)]
mod tests;
