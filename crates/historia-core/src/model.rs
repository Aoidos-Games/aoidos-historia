use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::DomainError;

/// 剧本内的稳定标识。
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
#[cfg_attr(
    feature = "checkpoint-serde",
    derive(serde::Serialize, serde::Deserialize)
)]
#[cfg_attr(feature = "checkpoint-serde", serde(try_from = "String"))]
pub struct Id(String);

impl Id {
    /// 构造由 ASCII 字母、数字、下划线和连字符组成的非空标识。
    ///
    /// # Errors
    ///
    /// 输入为空或包含其他字符时返回 [`DomainError::InvalidId`]。
    pub fn new(value: impl Into<String>) -> Result<Self, DomainError> {
        let value = value.into();
        if value.is_empty()
            || !value
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
        {
            return Err(DomainError::InvalidId(value));
        }
        Ok(Self(value))
    }

    /// 借用标识原文。
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[cfg(feature = "checkpoint-serde")]
impl TryFrom<String> for Id {
    type Error = DomainError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}

impl fmt::Display for Id {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// 自剧本起点经过的整分钟。
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
#[cfg_attr(
    feature = "checkpoint-serde",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct Minute(pub u32);

/// 会话内单次待选操作的身份。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[cfg_attr(
    feature = "checkpoint-serde",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct ChoiceInstance(pub u64);

/// 剧本声明的事实值，类型在会话期间固定。
#[derive(Clone, Debug, Eq, PartialEq)]
#[cfg_attr(
    feature = "checkpoint-serde",
    derive(serde::Serialize, serde::Deserialize)
)]
pub enum Fact {
    Bool(bool),
    Integer(i32),
    Id(Id),
}

/// 剧本声明及会话的初始状态。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct World {
    pub protagonist: Id,
    pub people: BTreeSet<Id>,
    pub facts: BTreeMap<Id, Fact>,
    pub relationships: BTreeMap<Id, i32>,
    pub events: BTreeSet<Id>,
    pub choices: BTreeMap<Id, BTreeSet<Id>>,
    pub messages: BTreeSet<String>,
    pub schedule: Vec<Schedule>,
}

impl World {
    /// 校验角色、选择及初始排程声明。
    ///
    /// # Errors
    ///
    /// 主角或初始关系引用未知人物、选择缺少选项或初始排程引用未知事件时返回错误。
    pub fn validate(&self) -> Result<(), DomainError> {
        for person in std::iter::once(&self.protagonist).chain(self.relationships.keys()) {
            if !self.people.contains(person) {
                return Err(DomainError::UnknownPerson(person.clone()));
            }
        }
        for (choice, options) in &self.choices {
            if options.is_empty() {
                return Err(DomainError::EmptyChoice(choice.clone()));
            }
        }
        for scheduled in &self.schedule {
            if !self.events.contains(&scheduled.event) {
                return Err(DomainError::UnknownEvent(scheduled.event.clone()));
            }
        }
        for value in self.facts.values() {
            validate_fact_value(value, &self.people, &self.events, &self.choices)?;
        }
        Ok(())
    }
}

pub(super) fn validate_fact_value(
    value: &Fact,
    people: &BTreeSet<Id>,
    events: &BTreeSet<Id>,
    choices: &BTreeMap<Id, BTreeSet<Id>>,
) -> Result<(), DomainError> {
    if let Fact::Id(id) = value
        && !people.contains(id)
        && !events.contains(id)
        && !choices.contains_key(id)
        && !choices.values().any(|options| options.contains(id))
    {
        return Err(DomainError::UnknownFactValue(id.clone()));
    }
    Ok(())
}

/// 初始排程中的一个事件。同一分钟按声明顺序处理。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Schedule {
    pub event: Id,
    pub minute: Minute,
}

/// 宿主提交的会话动作。
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Intent {
    AdvanceTo(Minute),
    Choose {
        instance: ChoiceInstance,
        option: Id,
    },
}

/// 已提交的会话状态和叙事记录。
#[derive(Clone, Debug, Eq, PartialEq)]
#[cfg_attr(
    feature = "checkpoint-serde",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct Snapshot {
    pub minute: Minute,
    pub facts: BTreeMap<Id, Fact>,
    pub relationships: BTreeMap<Id, i32>,
    pub phase: Phase,
    pub timeline: Vec<Moment>,
}

/// 当前会话阶段。选项按稳定标识排序。
#[derive(Clone, Debug, Eq, PartialEq)]
#[cfg_attr(
    feature = "checkpoint-serde",
    derive(serde::Serialize, serde::Deserialize)
)]
pub enum Phase {
    Running,
    AwaitingChoice {
        instance: ChoiceInstance,
        choice: Id,
        options: Vec<Id>,
    },
    Ended {
        key: String,
    },
}

/// 时间线中的词条引用。
#[derive(Clone, Debug, Eq, PartialEq)]
#[cfg_attr(
    feature = "checkpoint-serde",
    derive(serde::Serialize, serde::Deserialize)
)]
pub struct Moment {
    pub minute: Minute,
    pub key: String,
}
