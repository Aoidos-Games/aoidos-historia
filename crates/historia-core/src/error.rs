use std::error::Error;
use std::fmt;

use crate::{ChoiceInstance, Id, Minute};

/// 数据、意图或命令违反领域约束时的诊断。
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DomainError {
    InvalidId(String),
    UnknownPerson(Id),
    UnknownEvent(Id),
    UnknownFact(Id),
    UnknownFactValue(Id),
    UnknownChoice(Id),
    UnknownMessage(String),
    EmptyChoice(Id),
    FactTypeMismatch(Id),
    DuplicateTrigger(Id),
    UnknownPool(Id),
    ZeroEventWeight,
    WeightOverflow(Id),
    EmptyAnyCondition,
    ConditionDepthExceeded {
        limit: usize,
    },
    InvalidConditionalTrigger {
        trigger: Id,
        error: Box<DomainError>,
    },
    InvalidWeightedEvent {
        pool: Id,
        position: usize,
        error: Box<DomainError>,
    },
    InvalidCheckpoint(&'static str),
    UnsupportedRandomVersion(u32),
    PastMinute {
        current: Minute,
        requested: Minute,
    },
    FactOverflow(Id),
    RelationshipOverflow(Id),
    SequenceOverflow,
    ChoiceInstanceOverflow,
    AdvanceUnavailable,
    ChooseUnavailable,
    TransitionUnavailable,
    StaleChoice {
        expected: ChoiceInstance,
        received: ChoiceInstance,
    },
    UnknownOption {
        choice: Id,
        option: Id,
    },
    EventLimitExceeded {
        limit: usize,
    },
}

impl fmt::Display for DomainError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidId(value) => write!(formatter, "invalid ID {value:?}"),
            Self::UnknownPerson(id) => write!(formatter, "undeclared person {id}"),
            Self::UnknownEvent(id) => write!(formatter, "undeclared event {id}"),
            Self::UnknownFact(id) => write!(formatter, "undeclared fact {id}"),
            Self::UnknownFactValue(id) => write!(formatter, "undeclared fact value {id}"),
            Self::UnknownChoice(id) => write!(formatter, "undeclared choice {id}"),
            Self::UnknownMessage(key) => write!(formatter, "undeclared message key {key:?}"),
            Self::EmptyChoice(id) => write!(formatter, "choice {id} has no options"),
            Self::FactTypeMismatch(id) => write!(formatter, "value type differs for fact {id}"),
            Self::DuplicateTrigger(id) => write!(formatter, "duplicate conditional trigger {id}"),
            Self::UnknownPool(id) => write!(formatter, "undeclared random pool {id}"),
            Self::ZeroEventWeight => formatter.write_str("event weight must be positive"),
            Self::WeightOverflow(id) => write!(formatter, "total weight overflows in pool {id}"),
            Self::EmptyAnyCondition => {
                formatter.write_str("any condition must contain at least one branch")
            }
            Self::ConditionDepthExceeded { limit } => {
                write!(formatter, "condition nesting exceeds limit of {limit}")
            }
            Self::InvalidConditionalTrigger { trigger, error } => {
                write!(formatter, "conditional trigger {trigger}: {error}")
            }
            Self::InvalidWeightedEvent {
                pool,
                position,
                error,
            } => {
                write!(
                    formatter,
                    "candidate {position} in random pool {pool}: {error}"
                )
            }
            Self::InvalidCheckpoint(reason) => write!(formatter, "invalid checkpoint: {reason}"),
            Self::UnsupportedRandomVersion(version) => {
                write!(formatter, "unsupported random algorithm version {version}")
            }
            Self::PastMinute { current, requested } => write!(
                formatter,
                "minute {} precedes current minute {}",
                requested.0, current.0
            ),
            Self::FactOverflow(id) => write!(formatter, "fact overflow for {id}"),
            Self::RelationshipOverflow(id) => write!(formatter, "relationship overflow for {id}"),
            Self::SequenceOverflow => formatter.write_str("event sequence exhausted"),
            Self::ChoiceInstanceOverflow => formatter.write_str("choice instances exhausted"),
            Self::AdvanceUnavailable => formatter.write_str("session is not running"),
            Self::ChooseUnavailable => formatter.write_str("session is not waiting for a choice"),
            Self::TransitionUnavailable => {
                formatter.write_str("only a running session can enter a new phase")
            }
            Self::StaleChoice { expected, received } => write!(
                formatter,
                "choice instance {} is stale, expected {}",
                received.0, expected.0
            ),
            Self::UnknownOption { choice, option } => {
                write!(formatter, "undeclared option {option} for choice {choice}")
            }
            Self::EventLimitExceeded { limit } => {
                write!(formatter, "intent exceeds the event limit of {limit}")
            }
        }
    }
}

impl Error for DomainError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::InvalidConditionalTrigger { error, .. }
            | Self::InvalidWeightedEvent { error, .. } => Some(error),
            _ => None,
        }
    }
}

/// 意图失败的原因。事件与命令位置随规则错误或非法命令返回。
#[derive(Debug)]
pub enum ApplyError<E> {
    Domain(DomainError),
    Rules {
        event: Id,
        error: E,
    },
    InvalidCallback {
        event: Id,
        callback: Id,
    },
    CommandLimitExceeded {
        event: Id,
        count: usize,
        limit: usize,
    },
    InvalidCommand {
        event: Id,
        /// 命令在本次回调中的位置，从 1 开始。
        position: usize,
        error: DomainError,
    },
}

impl<E> From<DomainError> for ApplyError<E> {
    fn from(error: DomainError) -> Self {
        Self::Domain(error)
    }
}

impl<E: fmt::Display> fmt::Display for ApplyError<E> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Domain(error) => error.fmt(formatter),
            Self::Rules { event, error } => write!(formatter, "rules for {event}: {error}"),
            Self::InvalidCallback { event, callback } => write!(
                formatter,
                "callback {callback} must be scheduled at the minute of event {event} and identify it as the source"
            ),
            Self::CommandLimitExceeded {
                event,
                count,
                limit,
            } => write!(
                formatter,
                "event {event} returned {count} commands, limit {limit}"
            ),
            Self::InvalidCommand {
                event,
                position,
                error,
            } => write!(formatter, "command {position} from event {event}: {error}"),
        }
    }
}

impl<E: Error + 'static> Error for ApplyError<E> {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Domain(error) | Self::InvalidCommand { error, .. } => Some(error),
            Self::Rules { error, .. } => Some(error),
            Self::InvalidCallback { .. } | Self::CommandLimitExceeded { .. } => None,
        }
    }
}
