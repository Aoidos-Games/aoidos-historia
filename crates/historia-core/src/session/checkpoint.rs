use std::collections::{BTreeMap, BTreeSet};

use crate::model::DeclarationView;
use crate::triggers::RANDOM_VERSION;
use crate::{ChoiceInstance, DomainError, Id, Minute, Phase, Snapshot, TriggerRules, World};

use super::schedule::{EventQueue, QueuedEvent};
use super::{ChoiceOrigin, Session, State};

/// 恢复已提交会话所需的完整数据，使用外层存档版本区分语义。
#[derive(Clone, Debug, Eq, PartialEq)]
#[cfg_attr(
    feature = "checkpoint-serde",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct SessionCheckpoint {
    pub snapshot: Snapshot,
    /// 按执行顺序排列的待办事件。
    pub pending: Vec<QueuedEventCheckpoint>,
    /// 首个未分配的事件插入序号。
    pub next_sequence: u64,
    /// 首个未分配的选择实例。
    pub next_choice: ChoiceInstance,
    pub choice_origin: Option<ChoiceOriginCheckpoint>,
    #[cfg_attr(feature = "checkpoint-serde", serde(default))]
    pub triggered: BTreeSet<Id>,
    #[cfg_attr(feature = "checkpoint-serde", serde(default))]
    pub rng: Option<RngCheckpoint>,
}

/// 排程中的待办事件。同一分钟内按唯一的插入序号处理。
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
#[cfg_attr(
    feature = "checkpoint-serde",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct QueuedEventCheckpoint {
    pub minute: Minute,
    pub sequence: u64,
    pub event: Id,
    pub source: Option<Id>,
}

/// 当前待选操作的事件和安排该事件的来源，用于恢复选择回调。
#[derive(Clone, Debug, Eq, PartialEq)]
#[cfg_attr(
    feature = "checkpoint-serde",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct ChoiceOriginCheckpoint {
    pub event: Id,
    pub source: Option<Id>,
}

/// 可恢复的随机状态及其算法版本。
#[derive(Clone, Debug, Eq, PartialEq)]
#[cfg_attr(
    feature = "checkpoint-serde",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct RngCheckpoint {
    pub version: u32,
    pub state: u64,
}

impl From<QueuedEvent> for QueuedEventCheckpoint {
    fn from(entry: QueuedEvent) -> Self {
        Self {
            minute: entry.minute,
            sequence: entry.sequence,
            event: entry.event,
            source: entry.source,
        }
    }
}

impl From<QueuedEventCheckpoint> for QueuedEvent {
    fn from(entry: QueuedEventCheckpoint) -> Self {
        Self {
            minute: entry.minute,
            sequence: entry.sequence,
            event: entry.event,
            source: entry.source,
        }
    }
}

impl From<ChoiceOrigin> for ChoiceOriginCheckpoint {
    fn from(origin: ChoiceOrigin) -> Self {
        Self {
            event: origin.event,
            source: origin.source,
        }
    }
}

impl From<ChoiceOriginCheckpoint> for ChoiceOrigin {
    fn from(origin: ChoiceOriginCheckpoint) -> Self {
        Self {
            event: origin.event,
            source: origin.source,
        }
    }
}

impl Session {
    /// 复制当前已提交的会话状态，用于稍后恢复。
    pub fn checkpoint(&self) -> SessionCheckpoint {
        let (pending, next_sequence) = self.state.queue.checkpoint();
        SessionCheckpoint {
            snapshot: self.state.snapshot.clone(),
            pending: pending
                .into_iter()
                .map(QueuedEventCheckpoint::from)
                .collect(),
            next_sequence,
            next_choice: self.state.next_choice,
            choice_origin: self
                .state
                .choice_origin
                .clone()
                .map(ChoiceOriginCheckpoint::from),
            triggered: self.state.triggered.clone(),
            rng: (!self.declarations.triggers.pools.is_empty()).then_some(RngCheckpoint {
                version: RANDOM_VERSION,
                state: self.state.random,
            }),
        }
    }

    /// 用同一份剧本声明恢复检查点。调用方负责核对剧本内容摘要和存档格式版本。
    ///
    /// # Errors
    ///
    /// 声明非法、检查点违反领域状态约束或随机算法版本不受支持时返回错误。
    pub fn restore(
        world: World,
        triggers: TriggerRules,
        checkpoint: SessionCheckpoint,
    ) -> Result<Self, DomainError> {
        let mut session = Self::with_triggers(world, triggers, 0)?;
        checkpoint.validate(&session)?;
        session.state = State {
            context: session.state.context,
            snapshot: checkpoint.snapshot,
            queue: EventQueue::restore(
                checkpoint
                    .pending
                    .into_iter()
                    .map(QueuedEvent::from)
                    .collect(),
                checkpoint.next_sequence,
            ),
            next_choice: checkpoint.next_choice,
            choice_origin: checkpoint.choice_origin.map(ChoiceOrigin::from),
            triggered: checkpoint.triggered,
            // 检查点可能在无事件的分钟保存。首次事件须覆盖恢复时已满足的条件。
            checked_at: None,
            random: checkpoint.rng.map_or(0, |rng| rng.state),
        };
        Ok(session)
    }
}

impl SessionCheckpoint {
    /// 逐条检查时间线的分钟边界，首条记录的前序分钟传入零。
    ///
    /// # Errors
    ///
    /// 记录早于前一条或晚于当前快照时返回无效检查点错误。同一分钟可有多条记录。
    pub fn validate_timeline_minute(
        &self,
        previous: Minute,
        minute: Minute,
    ) -> Result<(), DomainError> {
        if minute < previous || minute > self.snapshot.minute {
            return Err(DomainError::InvalidCheckpoint(
                "timeline minute is out of order",
            ));
        }
        Ok(())
    }

    fn validate(&self, initial: &Session) -> Result<(), DomainError> {
        let declarations = initial.declarations.view(&initial.state.snapshot.facts);
        self.validate_snapshot(initial, declarations)?;
        self.validate_choice(declarations)?;
        self.validate_queue(initial, declarations)?;
        self.validate_triggers(initial)
    }

    fn validate_snapshot(
        &self,
        initial: &Session,
        declarations: DeclarationView<'_>,
    ) -> Result<(), DomainError> {
        let initial_snapshot = &initial.state.snapshot;
        for (fact, value) in &self.snapshot.facts {
            declarations.validate_fact_assignment(fact, value)?;
        }
        if self.snapshot.facts.len() != initial_snapshot.facts.len() {
            return Err(DomainError::InvalidCheckpoint("missing declared fact"));
        }
        for person in self.snapshot.relationships.keys() {
            declarations.validate_person(person)?;
        }
        if !initial_snapshot
            .relationships
            .keys()
            .all(|person| self.snapshot.relationships.contains_key(person))
        {
            return Err(DomainError::InvalidCheckpoint(
                "missing initial relationship",
            ));
        }
        let mut previous = Minute(0);
        for entry in &self.snapshot.timeline {
            self.validate_timeline_minute(previous, entry.minute)?;
            declarations.validate_message(&entry.key)?;
            previous = entry.minute;
        }
        Ok(())
    }

    fn validate_choice(&self, declarations: DeclarationView<'_>) -> Result<(), DomainError> {
        if self.next_choice.0 == 0 {
            return Err(DomainError::InvalidCheckpoint("choice counter is zero"));
        }
        match (&self.snapshot.phase, &self.choice_origin) {
            (
                Phase::AwaitingChoice {
                    instance,
                    choice,
                    options,
                },
                Some(origin),
            ) => {
                if instance.0 == 0 || instance.0.checked_add(1) != Some(self.next_choice.0) {
                    return Err(DomainError::InvalidCheckpoint(
                        "choice instance does not match its counter",
                    ));
                }
                let declared = declarations
                    .choices
                    .get(choice)
                    .ok_or_else(|| DomainError::UnknownChoice(choice.clone()))?;
                if !options.iter().eq(declared) {
                    return Err(DomainError::InvalidCheckpoint(
                        "choice options differ from the declaration",
                    ));
                }
                declarations.validate_event(&origin.event)?;
                if let Some(source) = &origin.source {
                    declarations.validate_event(source)?;
                }
            }
            (Phase::Ended { key }, None) => declarations.validate_message(key)?,
            (Phase::Running, None) => {}
            _ => {
                return Err(DomainError::InvalidCheckpoint(
                    "choice origin does not match the phase",
                ));
            }
        }
        Ok(())
    }

    fn validate_queue(
        &self,
        initial: &Session,
        declarations: DeclarationView<'_>,
    ) -> Result<(), DomainError> {
        let (initial_queue, initial_next_sequence) = initial.state.queue.checkpoint();
        if self.next_sequence < initial_next_sequence {
            return Err(DomainError::InvalidCheckpoint(
                "event sequence counter precedes the initial queue",
            ));
        }
        let initial_queue: BTreeMap<_, _> = initial_queue
            .into_iter()
            .map(QueuedEventCheckpoint::from)
            .map(|entry| (entry.sequence, entry))
            .collect();
        let mut sequences = BTreeSet::new();
        let minute = self.snapshot.minute;
        let mut previous = None;
        for entry in &self.pending {
            let key = (entry.minute, entry.sequence);
            if entry.minute < minute || previous.is_some_and(|previous| previous >= key) {
                return Err(DomainError::InvalidCheckpoint(
                    "pending events are out of order",
                ));
            }
            if entry.sequence >= self.next_sequence || !sequences.insert(entry.sequence) {
                return Err(DomainError::InvalidCheckpoint(
                    "invalid pending event sequence",
                ));
            }
            declarations.validate_event(&entry.event)?;
            if let Some(source) = &entry.source {
                declarations.validate_event(source)?;
            }
            if let Some(initial_entry) = initial_queue.get(&entry.sequence) {
                if entry != initial_entry {
                    return Err(DomainError::InvalidCheckpoint(
                        "initial pending event was changed",
                    ));
                }
            } else if entry.source.is_none() {
                return Err(DomainError::InvalidCheckpoint("queued event has no source"));
            }
            previous = Some(key);
        }
        for entry in initial_queue.values() {
            let still_due =
                entry.minute > minute || self.pending.first().is_some_and(|first| first <= entry);
            if still_due && !sequences.contains(&entry.sequence) {
                return Err(DomainError::InvalidCheckpoint(
                    "missing pending initial event",
                ));
            }
        }
        Ok(())
    }

    fn validate_triggers(&self, initial: &Session) -> Result<(), DomainError> {
        let rules = &initial.declarations.triggers;
        let declared: BTreeSet<_> = rules
            .conditional
            .iter()
            .map(|trigger| &trigger.id)
            .collect();
        if self.triggered.iter().any(|id| !declared.contains(id))
            || !initial.state.triggered.is_subset(&self.triggered)
        {
            return Err(DomainError::InvalidCheckpoint(
                "triggered IDs differ from the initial state or declarations",
            ));
        }
        match (rules.pools.is_empty(), &self.rng) {
            (true, None) => Ok(()),
            (false, Some(rng)) if rng.version == RANDOM_VERSION => Ok(()),
            (false, Some(rng)) => Err(DomainError::UnsupportedRandomVersion(rng.version)),
            _ => Err(DomainError::InvalidCheckpoint(
                "random state does not match the declarations",
            )),
        }
    }
}
