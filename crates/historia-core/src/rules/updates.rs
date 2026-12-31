//! 会话内的更新只覆盖前一次求值之后写入的键。版本和变更集都不进入检查点。

use std::sync::Arc;

use crate::Id;

use super::{Context, Event, RuleEvaluation, Rules};

/// 规则上下文的会话内版本。不同会话的版本即使计数相同也不相等。
#[derive(Clone, Debug, Default)]
pub struct ContextRevision {
    session: Arc<()>,
    generation: u64,
}

impl ContextRevision {
    fn advance(&mut self) {
        if let Some(next) = self.generation.checked_add(1) {
            self.generation = next;
        } else {
            *self = Self::default();
        }
    }
}

/// 一次规则求值使用的完整上下文及相对变更信息。
#[derive(Debug)]
pub struct ContextUpdate<'a> {
    context: Context<'a>,
    previous_generation: u64,
    revision: &'a ContextRevision,
    changed_facts: &'a [Id],
    changed_relationships: &'a [Id],
}

impl<'a> ContextUpdate<'a> {
    /// 返回本次求值可读取的完整上下文。
    pub fn context(&self) -> Context<'a> {
        self.context
    }

    /// 返回本次上下文版本。
    pub fn revision(&self) -> &ContextRevision {
        self.revision
    }

    /// 判断本次更新是否紧接给定版本，且属于同一会话。
    pub fn follows(&self, previous: &ContextRevision) -> bool {
        Arc::ptr_eq(&self.revision.session, &previous.session)
            && self.previous_generation == previous.generation
    }

    /// 返回自上次求值以来写入的事实键，可能包含重复项。
    pub fn changed_facts(&self) -> &[Id] {
        self.changed_facts
    }

    /// 返回自上次求值以来写入的关系键，可能包含重复项。
    pub fn changed_relationships(&self) -> &[Id] {
        self.changed_relationships
    }
}

/// 汇总事务内上下文变更，并为每个事件构造规则更新。
#[derive(Debug, Default)]
pub(crate) struct ContextTracker {
    revision: ContextRevision,
    changed_facts: Vec<Id>,
    changed_relationships: Vec<Id>,
}

impl ContextTracker {
    pub(crate) fn record_fact(&mut self, id: &Id) {
        self.changed_facts.push(id.clone());
    }

    pub(crate) fn record_relationship(&mut self, id: &Id) {
        self.changed_relationships.push(id.clone());
    }

    /// 每次求值后清空变更，应用本事件的全部命令后这里恰好是本轮条件依赖的写入键。
    pub(crate) fn pending(&self) -> (&[Id], &[Id]) {
        (&self.changed_facts, &self.changed_relationships)
    }

    /// 回滚时更换版本身份并丢弃尚未交付的变更。
    pub(crate) fn invalidate(&mut self) {
        self.revision = ContextRevision::default();
        self.changed_facts.clear();
        self.changed_relationships.clear();
    }

    pub(crate) fn evaluate<R: Rules>(
        &mut self,
        rules: &mut R,
        event: &Event,
        context: Context<'_>,
    ) -> RuleEvaluation<R::Error> {
        let changed = !self.changed_facts.is_empty() || !self.changed_relationships.is_empty();
        let revision = &mut self.revision;
        let previous_generation = revision.generation;
        if changed {
            revision.advance();
        }
        let result = {
            let update = ContextUpdate {
                context,
                previous_generation,
                revision: &self.revision,
                changed_facts: &self.changed_facts,
                changed_relationships: &self.changed_relationships,
            };
            rules.evaluate_updated(event, update)
        };
        self.changed_facts.clear();
        self.changed_relationships.clear();
        result
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::collections::BTreeMap;
    use std::convert::Infallible;

    use super::*;

    struct Inspect<'a> {
        previous: &'a ContextRevision,
        follows: bool,
        facts: &'a [Id],
        relationships: &'a [Id],
    }

    impl Rules for Inspect<'_> {
        type Error = Infallible;

        fn evaluate(&mut self, _: &Event, _: Context<'_>) -> RuleEvaluation<Self::Error> {
            panic!("会话应转发变更信息")
        }

        fn evaluate_updated(
            &mut self,
            _: &Event,
            update: ContextUpdate<'_>,
        ) -> RuleEvaluation<Self::Error> {
            assert_eq!(update.follows(self.previous), self.follows);
            assert_eq!(update.changed_facts(), self.facts);
            assert_eq!(update.changed_relationships(), self.relationships);
            RuleEvaluation::Host(Vec::new())
        }
    }

    fn deliver(tracker: &mut ContextTracker, mut expected: Inspect<'_>) {
        let event = Event::ScheduledEvent {
            event: Id::new("event").unwrap(),
            minute: crate::Minute(0),
            source: None,
        };
        let context = Context {
            protagonist: &Id::new("hero").unwrap(),
            facts: &BTreeMap::new(),
            relationships: &BTreeMap::new(),
        };
        tracker.evaluate(&mut expected, &event, context);
    }

    #[test]
    fn writes_are_delivered_once_and_skipped_versions_require_rebuild() {
        let mut tracker = ContextTracker::default();
        let first = tracker.revision.clone();
        let fact = [Id::new("fact").unwrap()];
        tracker.record_fact(&fact[0]);
        deliver(
            &mut tracker,
            Inspect {
                previous: &first,
                follows: true,
                facts: &fact,
                relationships: &[],
            },
        );
        let second = tracker.revision.clone();
        deliver(
            &mut tracker,
            Inspect {
                previous: &first,
                follows: false,
                facts: &[],
                relationships: &[],
            },
        );
        deliver(
            &mut tracker,
            Inspect {
                previous: &second,
                follows: true,
                facts: &[],
                relationships: &[],
            },
        );
    }

    #[test]
    fn invalidation_and_overflow_replace_the_session_identity() {
        let mut tracker = ContextTracker::default();
        let first = tracker.revision.clone();
        let person = [Id::new("person").unwrap()];
        tracker.record_relationship(&person[0]);
        tracker.invalidate();
        deliver(
            &mut tracker,
            Inspect {
                previous: &first,
                follows: false,
                facts: &[],
                relationships: &[],
            },
        );
        tracker.revision.generation = u64::MAX;
        let last = tracker.revision.clone();
        tracker.record_relationship(&person[0]);
        deliver(
            &mut tracker,
            Inspect {
                previous: &last,
                follows: false,
                facts: &[],
                relationships: &person,
            },
        );
        assert_eq!(tracker.revision.generation, 0);
    }
}
