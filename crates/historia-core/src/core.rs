//! 确定性的会话状态、事件排程与规则命令协议。

mod error;
mod model;
mod rules;
mod session;
mod triggers;

pub use error::{ApplyError, DomainError};
pub use model::{
    ChoiceInstance, Fact, Id, Intent, Minute, Moment, Phase, Schedule, Snapshot, World,
};
pub use rules::{
    Command, Context, ContextRevision, ContextUpdate, Event, RuleEvaluation, Rules, TraceStep,
};
pub use session::{
    ChoiceOriginCheckpoint, MAX_COMMANDS_PER_EVENT, MAX_EVENTS_PER_INTENT, QueuedEventCheckpoint,
    RngCheckpoint, Session, SessionCheckpoint,
};
pub use triggers::{
    Condition, ConditionalTrigger, MAX_CONDITION_DEPTH, TriggerRules, WeightedEvent,
};
