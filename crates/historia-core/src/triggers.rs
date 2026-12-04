use std::collections::{BTreeMap, BTreeSet};
use std::mem::discriminant;

use crate::model::validate_fact_value;
use crate::{DomainError, Fact, Id, Minute, Snapshot, World};

pub(super) const RANDOM_VERSION: u32 = 1;

/// 会话初始化时和每次事件成功求值后检查的条件。
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Condition {
    FactIs { fact: Id, value: Fact },
    RelationshipAtLeast { person: Id, minimum: i32 },
    MinuteAtLeast(Minute),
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
        let mut trigger_ids = BTreeSet::new();
        for trigger in &self.conditional {
            if !trigger_ids.insert(&trigger.id) {
                return Err(DomainError::DuplicateTrigger(trigger.id.clone()));
            }
            validate_event(&trigger.event, world)
                .and_then(|()| validate_conditions(&trigger.conditions, world))
                .map_err(|error| DomainError::InvalidConditionalTrigger {
                    trigger: trigger.id.clone(),
                    error: Box::new(error),
                })?;
        }
        for (pool, candidates) in &self.pools {
            let mut total: u64 = 0;
            for (index, candidate) in candidates.iter().enumerate() {
                candidate
                    .validate(world)
                    .map_err(|error| DomainError::InvalidWeightedEvent {
                        pool: pool.clone(),
                        position: index + 1,
                        error: Box::new(error),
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
    fn validate(&self, world: &World) -> Result<(), DomainError> {
        if self.weight == 0 {
            return Err(DomainError::ZeroEventWeight);
        }
        if let Some(event) = &self.event {
            validate_event(event, world)?;
        }
        validate_conditions(&self.conditions, world)
    }
}

fn validate_event(event: &Id, world: &World) -> Result<(), DomainError> {
    if !world.events.contains(event) {
        return Err(DomainError::UnknownEvent(event.clone()));
    }
    Ok(())
}

fn validate_conditions(conditions: &[Condition], world: &World) -> Result<(), DomainError> {
    for condition in conditions {
        match condition {
            Condition::FactIs { fact, value } => {
                let current = world
                    .facts
                    .get(fact)
                    .ok_or_else(|| DomainError::UnknownFact(fact.clone()))?;
                if discriminant(current) != discriminant(value) {
                    return Err(DomainError::FactTypeMismatch(fact.clone()));
                }
                validate_fact_value(value, &world.people, &world.events, &world.choices)?;
            }
            Condition::RelationshipAtLeast { person, .. } if !world.people.contains(person) => {
                return Err(DomainError::UnknownPerson(person.clone()));
            }
            Condition::RelationshipAtLeast { .. } | Condition::MinuteAtLeast(_) => {}
        }
    }
    Ok(())
}

pub(super) fn matches_conditions(conditions: &[Condition], snapshot: &Snapshot) -> bool {
    conditions.iter().all(|condition| match condition {
        Condition::FactIs { fact, value } => snapshot.facts.get(fact) == Some(value),
        Condition::RelationshipAtLeast { person, minimum } => {
            snapshot
                .relationships
                .get(person)
                .copied()
                .unwrap_or_default()
                >= *minimum
        }
        Condition::MinuteAtLeast(minute) => snapshot.minute >= *minute,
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
