use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::mem::discriminant;

use crate::DomainError;

/// 剧本内的稳定标识。
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
#[cfg_attr(
    feature = "checkpoint-serde",
    derive(serde::Serialize, serde::Deserialize)
)]
#[cfg_attr(feature = "checkpoint-serde", serde(try_from = "String"))]
pub struct Id(Box<str>);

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
        Ok(Self(value.into_boxed_str()))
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
    pub(crate) fn declarations(&self) -> DeclarationView<'_> {
        DeclarationView {
            people: &self.people,
            events: &self.events,
            choices: &self.choices,
            facts: &self.facts,
            messages: &self.messages,
        }
    }

    /// 校验角色、选择及初始排程声明。
    ///
    /// # Errors
    ///
    /// 主角或初始关系引用未知人物、选择缺少选项或初始排程引用未知事件时返回错误。
    pub fn validate(&self) -> Result<(), DomainError> {
        let declarations = self.declarations();
        for person in std::iter::once(&self.protagonist).chain(self.relationships.keys()) {
            declarations.validate_person(person)?;
        }
        for (choice, options) in &self.choices {
            if options.is_empty() {
                return Err(DomainError::EmptyChoice(choice.clone()));
            }
        }
        for scheduled in &self.schedule {
            declarations.validate_event(&scheduled.event)?;
        }
        for value in self.facts.values() {
            declarations.validate_fact_value(value)?;
        }
        Ok(())
    }
}

/// 剧本声明的只读视图，统一提供实体引用与事实赋值校验。
#[derive(Clone, Copy, Debug)]
pub(crate) struct DeclarationView<'a> {
    pub(crate) people: &'a BTreeSet<Id>,
    pub(crate) events: &'a BTreeSet<Id>,
    pub(crate) choices: &'a BTreeMap<Id, BTreeSet<Id>>,
    pub(crate) facts: &'a BTreeMap<Id, Fact>,
    pub(crate) messages: &'a BTreeSet<String>,
}

impl DeclarationView<'_> {
    pub(crate) fn validate_person(&self, person: &Id) -> Result<(), DomainError> {
        if !self.people.contains(person) {
            return Err(DomainError::UnknownPerson(person.clone()));
        }
        Ok(())
    }

    pub(crate) fn validate_event(&self, event: &Id) -> Result<(), DomainError> {
        if !self.events.contains(event) {
            return Err(DomainError::UnknownEvent(event.clone()));
        }
        Ok(())
    }

    pub(crate) fn validate_message(&self, key: &str) -> Result<(), DomainError> {
        if !self.messages.contains(key) {
            return Err(DomainError::UnknownMessage(key.to_owned()));
        }
        Ok(())
    }

    pub(crate) fn validate_fact_value(&self, value: &Fact) -> Result<(), DomainError> {
        if let Fact::Id(id) = value
            && !self.people.contains(id)
            && !self.events.contains(id)
            && !self.choices.contains_key(id)
            && !self.choices.values().any(|options| options.contains(id))
        {
            return Err(DomainError::UnknownFactValue(id.clone()));
        }
        Ok(())
    }

    pub(crate) fn validate_fact_assignment(
        &self,
        fact: &Id,
        value: &Fact,
    ) -> Result<(), DomainError> {
        let declared = self
            .facts
            .get(fact)
            .ok_or_else(|| DomainError::UnknownFact(fact.clone()))?;
        if discriminant(declared) != discriminant(value) {
            return Err(DomainError::FactTypeMismatch(fact.clone()));
        }
        self.validate_fact_value(value)
    }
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
    /// 推进到下一段剧情，或在本次可处理的事件额度用完后停下。
    AdvanceToStoryPoint,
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
