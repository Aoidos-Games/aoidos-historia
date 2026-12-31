//! 条件规则通过校验后，按事实、人物和时间边界整理声明下标。

use crate::{Id, Minute};

use super::{Condition, ConditionalTrigger};

#[derive(Debug)]
pub(crate) struct ConditionIndex {
    rule_count: usize,
    facts: ByKey<Id>,
    relationships: ByKey<Id>,
    minutes: ByKey<Minute>,
}

pub(crate) enum Candidates<'a> {
    All,
    Selected(&'a [usize]),
}

impl ConditionIndex {
    pub(crate) fn new(triggers: &[ConditionalTrigger]) -> Self {
        let mut dependencies = Dependencies::default();
        for (rule, trigger) in triggers.iter().enumerate() {
            for condition in &trigger.conditions {
                dependencies.record(condition, rule);
            }
        }
        Self {
            rule_count: triggers.len(),
            facts: ByKey::new(dependencies.facts),
            relationships: ByKey::new(dependencies.relationships),
            minutes: ByKey::new(dependencies.minutes),
        }
    }

    pub(crate) fn candidates<'a>(
        &self,
        previous: Option<Minute>,
        now: Minute,
        changes: (&[Id], &[Id]),
        scratch: &'a mut Vec<usize>,
    ) -> Candidates<'a> {
        scratch.clear();
        let Some(previous) = previous else {
            return Candidates::All;
        };
        if now < previous {
            return Candidates::All;
        }

        // 多个条件或重复写入可能命中同一规则。累计条数过半便直接顺序扫描，
        // 避免为密集变更分配大型缓冲区并排序。
        let (facts, relationships) = changes;
        let hits = facts
            .iter()
            .map(|key| self.facts.at(key))
            .chain(relationships.iter().map(|key| self.relationships.at(key)))
            .chain(std::iter::once(self.minutes.crossed(&previous, &now)));
        for rules in hits {
            if scratch.len().saturating_add(rules.len()) > self.rule_count / 2 {
                return Candidates::All;
            }
            scratch.extend_from_slice(rules);
        }
        scratch.sort_unstable();
        scratch.dedup();
        Candidates::Selected(scratch)
    }
}

// 只在建表期间借用声明。一个键可以被多条规则和同一规则中任意分支引用。
#[derive(Default)]
struct Dependencies<'a> {
    facts: Vec<(&'a Id, usize)>,
    relationships: Vec<(&'a Id, usize)>,
    minutes: Vec<(&'a Minute, usize)>,
}

impl<'a> Dependencies<'a> {
    fn record(&mut self, condition: &'a Condition, rule: usize) {
        match condition {
            Condition::FactIs { fact, .. }
            | Condition::FactAtLeast { fact, .. }
            | Condition::FactAtMost { fact, .. } => self.facts.push((fact, rule)),
            Condition::RelationshipAtLeast { person, .. }
            | Condition::RelationshipAtMost { person, .. } => {
                self.relationships.push((person, rule))
            }
            Condition::MinuteAtLeast(minute) | Condition::MinuteBefore(minute) => {
                self.minutes.push((minute, rule));
            }
            Condition::Any(conditions) => {
                for condition in conditions {
                    self.record(condition, rule);
                }
            }
            Condition::Not(condition) => self.record(condition, rule),
        }
    }
}

// 每个键只持有一份，起点指向连续的规则下标。相邻起点之差就是当前键的命中数。
#[derive(Debug)]
struct ByKey<K> {
    starts: Vec<(K, usize)>,
    rules: Vec<usize>,
}

impl<K: Ord + Clone> ByKey<K> {
    fn new(mut entries: Vec<(&K, usize)>) -> Self {
        entries.sort_unstable();
        entries.dedup();
        let mut starts = Vec::new();
        let mut rules = Vec::with_capacity(entries.len());
        for group in entries.chunk_by(|a, b| a.0 == b.0) {
            starts.push((group[0].0.clone(), rules.len()));
            rules.extend(group.iter().map(|(_, index)| index));
        }
        Self { starts, rules }
    }

    fn offset(&self, i: usize) -> usize {
        self.starts
            .get(i)
            .map_or(self.rules.len(), |&(_, start)| start)
    }

    fn at(&self, key: &K) -> &[usize] {
        match self.starts.binary_search_by(|(item, _)| item.cmp(key)) {
            Ok(i) => &self.rules[self.offset(i)..self.offset(i + 1)],
            Err(_) => &[],
        }
    }

    fn crossed(&self, previous: &K, now: &K) -> &[usize] {
        let after = |bound| self.offset(self.starts.partition_point(|(key, _)| key <= bound));
        &self.rules[after(previous)..after(now)]
    }
}

#[cfg(test)]
mod tests;
