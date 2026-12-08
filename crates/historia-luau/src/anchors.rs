//! 将编译后的锚点转换为同一次领域求值中的命令。

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use historia_core::{Command, Condition, Context, Event, Fact, Id, Minute};

mod checkpoint;

#[derive(Debug, Default)]
pub(crate) struct AnchorProgram {
    anchors: Vec<Anchor>,
    events: BTreeMap<Id, ManagedEvent>,
    choices: BTreeSet<Id>,
    facts: BTreeSet<Id>,
}

#[derive(Clone, Copy, Debug)]
enum ManagedEvent {
    Open(usize),
    Close(usize),
    Offer(usize),
    Outcome,
}

#[derive(Debug)]
pub(crate) struct Anchor {
    pub(crate) fact: Id,
    pub(crate) open: Id,
    pub(crate) close: Id,
    pub(crate) offer: Id,
    pub(crate) choice: Id,
    pub(crate) window: Range<Minute>,
    pub(crate) requires: Vec<Condition>,
    pub(crate) options: BTreeMap<Id, Id>,
    pub(crate) on_expire: Id,
    pub(crate) on_invalid: InvalidPolicy,
}

#[derive(Debug)]
pub(crate) enum InvalidPolicy {
    System(Id),
    End(String),
}

// 这些编码随快照持久化，脚本可以读取该事实。
#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Waiting = 0,
    Open = 1,
    Resolved = 2,
    Expired = 3,
    Invalid = 4,
}

impl State {
    fn fact(self) -> Fact {
        Fact::Integer(self as i32)
    }

    fn read(value: Option<&Fact>) -> Option<Self> {
        [
            Self::Waiting,
            Self::Open,
            Self::Resolved,
            Self::Expired,
            Self::Invalid,
        ]
        .into_iter()
        .find(|state| value == Some(&state.fact()))
    }
}

pub(crate) enum Evaluation {
    Luau,
    Noop,
    Command(Command),
    End {
        transition: Command,
        ending: Command,
    },
    Outcome {
        transition: Command,
        callback: Event,
    },
}

impl AnchorProgram {
    pub(crate) fn add(
        &mut self,
        anchor: Anchor,
        outcomes: impl IntoIterator<Item = Id>,
    ) -> Result<(), String> {
        let index = self.anchors.len();
        if !self.choices.insert(anchor.choice.clone()) {
            return Err(format!(
                "choice {} is already controlled by an anchor",
                anchor.choice
            ));
        }
        for (id, purpose) in [
            (anchor.open.clone(), ManagedEvent::Open(index)),
            (anchor.close.clone(), ManagedEvent::Close(index)),
            (anchor.offer.clone(), ManagedEvent::Offer(index)),
        ]
        .into_iter()
        .chain(outcomes.into_iter().map(|id| (id, ManagedEvent::Outcome)))
        {
            if self.events.insert(id.clone(), purpose).is_some() {
                return Err(format!("event {id} has conflicting anchor roles"));
            }
        }
        self.facts.insert(anchor.fact.clone());
        self.anchors.push(anchor);
        Ok(())
    }

    pub(crate) fn is_outcome(&self, event: &Id) -> bool {
        matches!(self.events.get(event), Some(ManagedEvent::Outcome))
    }

    pub(crate) fn is_boundary(&self, event: &Id) -> bool {
        matches!(
            self.events.get(event),
            Some(ManagedEvent::Open(_) | ManagedEvent::Close(_))
        )
    }

    pub(crate) fn validate_command(&self, command: &Command) -> Result<(), String> {
        match command {
            Command::SetFact { fact, .. } | Command::AdjustFact { fact, .. }
                if self.facts.contains(fact) =>
            {
                Err(format!("禁止写入锚点状态事实 {fact}"))
            }
            Command::ScheduleEvent { event, .. }
                if matches!(
                    self.events.get(event),
                    Some(ManagedEvent::Open(_) | ManagedEvent::Close(_) | ManagedEvent::Outcome)
                ) =>
            {
                Err(format!("禁止安排受管锚点事件 {event}"))
            }
            Command::OfferChoice { choice } if self.choices.contains(choice) => {
                Err(format!("禁止直接发出锚点选择 {choice}"))
            }
            _ => Ok(()),
        }
    }

    pub(crate) fn evaluate(
        &self,
        event: &Event,
        context: Context<'_>,
    ) -> Result<Evaluation, String> {
        let (id, minute) = match event {
            Event::ScheduledEvent { event, minute, .. }
            | Event::ChoiceMade { event, minute, .. } => (event, *minute),
        };
        let Some(purpose) = self.events.get(id) else {
            if let Event::ChoiceMade { choice, .. } = event
                && self.choices.contains(choice)
            {
                return Err(format!("锚点选择 {choice} 的来源事件无效"));
            }
            return Ok(Evaluation::Luau);
        };
        let index = match *purpose {
            ManagedEvent::Open(index) | ManagedEvent::Close(index) | ManagedEvent::Offer(index) => {
                index
            }
            ManagedEvent::Outcome => {
                if matches!(event, Event::ChoiceMade { choice, .. } if !self.choices.contains(choice))
                {
                    return Ok(Evaluation::Luau);
                }
                return Err(format!("结局回调 {id} 须由锚点触发"));
            }
        };
        let anchor = &self.anchors[index];
        let state = State::read(context.facts.get(&anchor.fact))
            .ok_or_else(|| format!("锚点状态事实 {} 无效", anchor.fact))?;
        let eligible = || {
            anchor
                .requires
                .iter()
                .all(|condition| condition.matches(minute, context.facts, context.relationships))
        };
        Ok(match (purpose, event) {
            (ManagedEvent::Open(_), Event::ScheduledEvent { source: None, .. })
                if minute == anchor.window.start =>
            {
                if state != State::Waiting {
                    Evaluation::Noop
                } else if eligible() {
                    Evaluation::Command(anchor.transition(State::Open))
                } else {
                    anchor.invalid(id, minute)
                }
            }
            (ManagedEvent::Close(_), Event::ScheduledEvent { source: None, .. })
                if minute == anchor.window.end =>
            {
                if state == State::Open {
                    anchor.outcome(State::Expired, &anchor.on_expire, id, minute)
                } else {
                    Evaluation::Noop
                }
            }
            (ManagedEvent::Offer(_), Event::ScheduledEvent { .. }) => {
                if state != State::Open || !anchor.window.contains(&minute) {
                    Evaluation::Noop
                } else if eligible() {
                    Evaluation::Command(Command::OfferChoice {
                        choice: anchor.choice.clone(),
                    })
                } else {
                    anchor.invalid(id, minute)
                }
            }
            (ManagedEvent::Offer(_), Event::ChoiceMade { choice, option, .. })
                if *choice == anchor.choice =>
            {
                if state != State::Open || !anchor.window.contains(&minute) {
                    Evaluation::Noop
                } else if eligible() {
                    let outcome = anchor
                        .options
                        .get(option)
                        .ok_or_else(|| format!("锚点选择 {choice} 的选项 {option} 缺少结局"))?;
                    anchor.outcome(State::Resolved, outcome, id, minute)
                } else {
                    anchor.invalid(id, minute)
                }
            }
            _ => return Err(format!("受管锚点事件 {id} 的求值输入无效")),
        })
    }
}

impl Anchor {
    pub(crate) fn waiting_fact(&self) -> Fact {
        State::Waiting.fact()
    }

    fn transition(&self, state: State) -> Command {
        Command::SetFact {
            fact: self.fact.clone(),
            value: state.fact(),
        }
    }

    fn invalid(&self, source: &Id, minute: Minute) -> Evaluation {
        match &self.on_invalid {
            InvalidPolicy::System(event) => self.outcome(State::Invalid, event, source, minute),
            InvalidPolicy::End(key) => Evaluation::End {
                transition: self.transition(State::Invalid),
                ending: Command::EndSession { key: key.clone() },
            },
        }
    }

    fn outcome(&self, state: State, event: &Id, source: &Id, minute: Minute) -> Evaluation {
        Evaluation::Outcome {
            transition: self.transition(state),
            callback: Event::ScheduledEvent {
                event: event.clone(),
                minute,
                source: Some(source.clone()),
            },
        }
    }
}
