use std::collections::BTreeMap;
use std::error::Error;

use crate::{Fact, Id, Minute};

mod updates;
pub(crate) use updates::ContextTracker;
pub use updates::{ContextRevision, ContextUpdate};

/// 交给规则求值的领域事件。`source` 为安排或委派该事件的事件标识。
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

/// 本次求值可读取的事务内状态，包含同一意图中此前事件的结果。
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
    AdjustFact { fact: Id, delta: i32 },
    AdjustRelationship { person: Id, delta: i32 },
    ScheduleEvent { event: Id, minute: Minute },
    DrawEvent { pool: Id },
    OfferChoice { choice: Id },
    RecordMoment { key: String },
    EndSession { key: String },
}

/// 一次规则处理的输入和命令。委派时宿主转换与回调各占一条，回调失败时没有返回命令。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TraceStep {
    pub event: Event,
    pub commands: Option<Vec<Command>>,
    /// 该条轨迹是否记录宿主管理的命令。
    pub host: bool,
}

/// 本次规则求值的结果。同步委派的回调随触发它的意图一同提交或回滚。
#[derive(Debug)]
pub enum RuleEvaluation<E> {
    /// 当前事件直接返回的命令或错误。
    Direct(Result<Vec<Command>, E>),
    /// 当前事件由宿主管理时产生的命令。
    Host(Vec<Command>),
    Delegated {
        /// 归属触发事件的宿主命令，先于回调命令应用。
        transition: Command,
        /// 实际交给回调的已声明定时事件，分钟和 `source` 对应触发事件。
        callback: Event,
        /// 回调返回的命令或错误。宿主命令占用同一命令预算。
        commands: Result<Vec<Command>, E>,
    },
}

impl<E> RuleEvaluation<E> {
    pub(super) fn append_trace(&self, event: &Event, trace: &mut Vec<TraceStep>) {
        let (event, commands, host) = match self {
            Self::Direct(commands) => (event, commands.as_ref().ok().cloned(), false),
            Self::Host(commands) => (event, Some(commands.clone()), true),
            Self::Delegated {
                transition,
                callback,
                commands,
            } => {
                trace.push(TraceStep {
                    event: event.clone(),
                    commands: Some(vec![transition.clone()]),
                    host: true,
                });
                (callback, commands.as_ref().ok().cloned(), false)
            }
        };
        trace.push(TraceStep {
            event: event.clone(),
            commands,
            host,
        });
    }
}

impl<E> From<Result<Vec<Command>, E>> for RuleEvaluation<E> {
    fn from(result: Result<Vec<Command>, E>) -> Self {
        Self::Direct(result)
    }
}

/// 会话调用的叙事规则。需要持久化的状态通过领域命令提交。
pub trait Rules {
    type Error: Error + 'static;

    /// 标记可作为剧情推进停点的事件。其他事件仍会求值，产生纪事或阶段变化时也会停下。
    fn is_story_event(&self, _event: &Event) -> bool {
        true
    }

    /// 根据事件和只读上下文生成直接或委派的结果。求值失败时，会话回滚本条意图的全部变更。
    fn evaluate(&mut self, event: &Event, context: Context<'_>) -> RuleEvaluation<Self::Error>;

    /// 会话求值入口。默认实现将本次完整上下文交给 [`Self::evaluate`]。
    ///
    /// 缓存消费者须先用 [`ContextUpdate::follows`] 核对前一版本，失配时从完整上下文重建。
    /// 包装规则若要保留增量信息，需将事件和更新一同转发。
    fn evaluate_updated(
        &mut self,
        event: &Event,
        update: ContextUpdate<'_>,
    ) -> RuleEvaluation<Self::Error> {
        self.evaluate(event, update.context())
    }
}
