use std::collections::{BTreeMap, BTreeSet};

use crate::model::DeclarationView;
use crate::{DomainError, Fact, Id, Minute, Snapshot, World};

mod index;
pub(crate) use index::{Candidates, ConditionIndex};

pub(super) const RANDOM_VERSION: u32 = 1;

/// 组合条件允许的最大嵌套深度。
pub const MAX_CONDITION_DEPTH: usize = 16;

/// 对当前模拟分钟、事实或关系求值的条件。
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Condition {
    FactIs { fact: Id, value: Fact },
    FactAtLeast { fact: Id, minimum: i32 },
    FactAtMost { fact: Id, maximum: i32 },
    RelationshipAtLeast { person: Id, minimum: i32 },
    RelationshipAtMost { person: Id, maximum: i32 },
    MinuteAtLeast(Minute),
    MinuteBefore(Minute),
    Any(Vec<Condition>),
    Not(Box<Condition>),
}

impl Condition {
    /// 校验条件引用、事实类型和组合嵌套深度。
    ///
    /// # Errors
    ///
    /// 引用未声明的事实、事实值或人物，条件与事实类型不符，存在空 `Any` 分支，
    /// 或组合嵌套超过 [`MAX_CONDITION_DEPTH`] 时返回错误。
    pub fn validate(&self, world: &World) -> Result<(), DomainError> {
        self.validate_declarations(world.declarations())
    }

    fn validate_declarations(&self, declarations: DeclarationView<'_>) -> Result<(), DomainError> {
        self.validate_declarations_at_depth(declarations, 0)
    }

    fn validate_declarations_at_depth(
        &self,
        declarations: DeclarationView<'_>,
        depth: usize,
    ) -> Result<(), DomainError> {
        if depth > MAX_CONDITION_DEPTH {
            return Err(DomainError::ConditionDepthExceeded {
                limit: MAX_CONDITION_DEPTH,
            });
        }
        match self {
            Self::FactIs { fact, value } => declarations.validate_fact_assignment(fact, value),
            Self::FactAtLeast {
                fact,
                minimum: threshold,
            }
            | Self::FactAtMost {
                fact,
                maximum: threshold,
            } => declarations.validate_fact_assignment(fact, &Fact::Integer(*threshold)),
            Self::RelationshipAtLeast { person, .. } | Self::RelationshipAtMost { person, .. } => {
                declarations.validate_person(person)
            }
            Self::MinuteAtLeast(_) | Self::MinuteBefore(_) => Ok(()),
            Self::Any(branches) => {
                if branches.is_empty() {
                    return Err(DomainError::EmptyAnyCondition);
                }
                branches.iter().try_for_each(|branch| {
                    branch.validate_declarations_at_depth(declarations, depth + 1)
                })
            }
            Self::Not(inner) => inner.validate_declarations_at_depth(declarations, depth + 1),
        }
    }

    /// 对提供的模拟状态求值。缺失的关系按零计算，缺失或类型不符的事实使条件不满足。
    #[must_use]
    pub fn matches(
        &self,
        minute: Minute,
        facts: &BTreeMap<Id, Fact>,
        relationships: &BTreeMap<Id, i32>,
    ) -> bool {
        let relationship = |person: &Id| relationships.get(person).copied().unwrap_or_default();
        match self {
            Self::FactIs { fact, value } => facts.get(fact) == Some(value),
            Self::FactAtLeast { fact, minimum } => {
                matches!(facts.get(fact), Some(Fact::Integer(value)) if value >= minimum)
            }
            Self::FactAtMost { fact, maximum } => {
                matches!(facts.get(fact), Some(Fact::Integer(value)) if value <= maximum)
            }
            Self::RelationshipAtLeast { person, minimum } => relationship(person) >= *minimum,
            Self::RelationshipAtMost { person, maximum } => relationship(person) <= *maximum,
            Self::MinuteAtLeast(start) => minute >= *start,
            Self::MinuteBefore(end) => minute < *end,
            Self::Any(branches) => branches
                .iter()
                .any(|branch| branch.matches(minute, facts, relationships)),
            Self::Not(inner) => !inner.matches(minute, facts, relationships),
        }
    }
}

/// 按声明顺序检查，每条规则在会话内最多安排一次目标事件。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConditionalTrigger {
    pub id: Id,
    pub event: Id,
    pub conditions: Vec<Condition>,
}

/// 随机池的有序候选。空事件占用正常权重，抽中时排程保持原样。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WeightedEvent {
    pub event: Option<Id>,
    pub weight: u64,
    pub conditions: Vec<Condition>,
}

/// 剧本的条件事件和按 ID 查找的随机池。
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct TriggerRules {
    pub conditional: Vec<ConditionalTrigger>,
    pub pools: BTreeMap<Id, Vec<WeightedEvent>>,
}

impl TriggerRules {
    /// 校验触发规则引用、条件类型和随机候选权重。
    ///
    /// # Errors
    ///
    /// 存在重复规则 ID、未知引用、类型冲突、零权重或池总权重溢出时返回错误。
    pub fn validate(&self, world: &World) -> Result<(), DomainError> {
        let declarations = world.declarations();
        let mut trigger_ids = BTreeSet::new();
        for trigger in &self.conditional {
            if !trigger_ids.insert(&trigger.id) {
                return Err(DomainError::DuplicateTrigger(trigger.id.clone()));
            }
            declarations
                .validate_event(&trigger.event)
                .and_then(|()| validate_conditions(&trigger.conditions, declarations))
                .map_err(|error| DomainError::InvalidConditionalTrigger {
                    trigger: trigger.id.clone(),
                    error: Box::new(error),
                })?;
        }
        for (pool, candidates) in &self.pools {
            let mut total: u64 = 0;
            for (index, candidate) in candidates.iter().enumerate() {
                candidate.validate(declarations).map_err(|error| {
                    DomainError::InvalidWeightedEvent {
                        pool: pool.clone(),
                        position: index + 1,
                        error: Box::new(error),
                    }
                })?;
                total = add_weight(total, candidate.weight, pool)?;
            }
        }
        Ok(())
    }

    pub(super) fn draw(
        &self,
        pool: &Id,
        snapshot: &Snapshot,
        state: &mut u64,
    ) -> Result<Option<&Id>, DomainError> {
        let candidates = self
            .pools
            .get(pool)
            .ok_or_else(|| DomainError::UnknownPool(pool.clone()))?;
        let eligible = || {
            candidates
                .iter()
                .filter(|candidate| matches_conditions(&candidate.conditions, snapshot))
        };
        let total = eligible().try_fold(0, |total, candidate| {
            add_weight(total, candidate.weight, pool)
        })?;
        if total == 0 {
            return Ok(None);
        }

        let mut ticket = random_below(state, total);
        for candidate in eligible() {
            if ticket < candidate.weight {
                return Ok(candidate.event.as_ref());
            }
            ticket -= candidate.weight;
        }
        unreachable!("ticket is within the total eligible weight")
    }
}

impl WeightedEvent {
    fn validate(&self, declarations: DeclarationView<'_>) -> Result<(), DomainError> {
        if self.weight == 0 {
            return Err(DomainError::ZeroEventWeight);
        }
        if let Some(event) = &self.event {
            declarations.validate_event(event)?;
        }
        validate_conditions(&self.conditions, declarations)
    }
}

fn validate_conditions(
    conditions: &[Condition],
    declarations: DeclarationView<'_>,
) -> Result<(), DomainError> {
    conditions
        .iter()
        .try_for_each(|condition| condition.validate_declarations(declarations))
}

pub(super) fn matches_conditions(conditions: &[Condition], snapshot: &Snapshot) -> bool {
    conditions.iter().all(|condition| {
        condition.matches(snapshot.minute, &snapshot.facts, &snapshot.relationships)
    })
}

fn add_weight(total: u64, weight: u64, pool: &Id) -> Result<u64, DomainError> {
    total
        .checked_add(weight)
        .ok_or_else(|| DomainError::WeightOverflow(pool.clone()))
}

fn random_below(state: &mut u64, exclusive: u64) -> u64 {
    // 去掉使余数分布不均的取值，使每张票对应相同数量的输出。
    let threshold = exclusive.wrapping_neg() % exclusive;
    loop {
        let value = splitmix64(state);
        if value >= threshold {
            return value % exclusive;
        }
    }
}

fn splitmix64(state: &mut u64) -> u64 {
    // 版本 1 参考 Sebastiano Vigna 于 2015 年贡献给公有领域的定增量 SplitMix64。
    // 原实现与授权见 https://prng.di.unimi.it/splitmix.c 。
    *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut value = *state;
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    value ^ (value >> 31)
}

#[cfg(test)]
mod tests;
