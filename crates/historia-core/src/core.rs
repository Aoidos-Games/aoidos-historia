//! 确定性的会话状态、事件排程与规则命令协议。

mod error;
mod model;
mod rules;
mod session;

pub use error::{ApplyError, DomainError};
pub use model::{
    ChoiceInstance, Fact, Id, Intent, Minute, Moment, Phase, Schedule, Snapshot, World,
};
pub use rules::{Command, Context, Event, Rules};
pub use session::{MAX_COMMANDS_PER_EVENT, MAX_EVENTS_PER_INTENT, Session};
