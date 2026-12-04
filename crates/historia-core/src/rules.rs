use std::collections::BTreeMap;
use std::error::Error;

use crate::{Fact, Id, Minute};

/// 交给规则求值的领域事件。`source` 为安排该事件的事件标识。
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Event {
    ScheduledEvent {
        event: Id,
        minute: Minute,
        source: Option<Id>,
    },
    ChoiceMade {
        event: Id,
        minute: Minute,
        source: Option<Id>,
        choice: Id,
        option: Id,
    },
}

impl Event {
    pub(super) fn id(&self) -> &Id {
        match self {
            Self::ScheduledEvent { event, .. } | Self::ChoiceMade { event, .. } => event,
        }
    }

    pub(super) fn source(&self) -> Option<&Id> {
        match self {
            Self::ScheduledEvent { source, .. } | Self::ChoiceMade { source, .. } => {
                source.as_ref()
            }
        }
    }
}

/// 本次求值可读取的候选状态，包含同一意图中此前事件的结果。
#[derive(Clone, Copy, Debug)]
pub struct Context<'a> {
    pub protagonist: &'a Id,
    pub facts: &'a BTreeMap<Id, Fact>,
    pub relationships: &'a BTreeMap<Id, i32>,
}

/// 规则返回的待校验命令，按返回顺序应用。
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Command {
    SetFact { fact: Id, value: Fact },
    AdjustRelationship { person: Id, delta: i32 },
    ScheduleEvent { event: Id, minute: Minute },
    DrawEvent { pool: Id },
    OfferChoice { choice: Id },
    RecordMoment { key: String },
    EndSession { key: String },
}

/// 一次规则回调的输入和返回命令。回调失败时没有命令。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TraceStep {
    pub event: Event,
    pub commands: Option<Vec<Command>>,
}

/// 会话调用的叙事规则。需要持久化的状态通过领域命令提交。
pub trait Rules {
    type Error: Error + 'static;

    /// 根据事件和只读上下文生成本次命令。
    ///
    /// # Errors
    ///
    /// 规则求值失败时返回实现定义的错误，会话丢弃本条意图的候选变更。
    fn evaluate(
        &mut self,
        event: &Event,
        context: Context<'_>,
    ) -> Result<Vec<Command>, Self::Error>;
}
