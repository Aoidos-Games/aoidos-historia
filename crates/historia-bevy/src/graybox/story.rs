//! 用一条推进意图提交灰盒抵达事件。

use std::convert::Infallible;

use bevy::prelude::Resource;
use historia_core::{
    ApplyError, Command, Context, DomainError, Event, Id, Intent, Minute, Moment, RuleEvaluation,
    Rules, Schedule, Session, World,
};

use super::room::{ARRIVAL_TRIGGER, TriggerId};

const ARRIVAL_EVENT: &str = "arrival";
const ARRIVAL_KEY: &str = "event.arrival";
const ARRIVAL_MINUTE: Minute = Minute(1);

#[derive(Resource)]
pub(super) struct Story {
    session: Session,
    attempt: Option<Result<(), ApplyError<Infallible>>>,
}

impl Story {
    pub fn new() -> Result<Self, DomainError> {
        let protagonist = Id::new("visitor")?;
        let arrival = Id::new(ARRIVAL_EVENT)?;
        let session = Session::new(World {
            protagonist: protagonist.clone(),
            people: [protagonist].into(),
            facts: Default::default(),
            relationships: Default::default(),
            events: [arrival.clone()].into(),
            choices: Default::default(),
            messages: [ARRIVAL_KEY.to_owned()].into(),
            schedule: vec![Schedule {
                event: arrival,
                minute: ARRIVAL_MINUTE,
            }],
        })?;
        Ok(Self {
            session,
            attempt: None,
        })
    }

    pub fn waiting(&self) -> bool {
        self.attempt.is_none()
    }

    pub fn enter(&mut self, trigger: TriggerId) {
        if trigger == ARRIVAL_TRIGGER && self.waiting() {
            // 只消费一次进入。L1 校验失败时保留诊断，由 HUD 显示。
            self.attempt = Some(
                self.session
                    .apply(Intent::AdvanceTo(ARRIVAL_MINUTE), &mut ArrivalRules),
            );
        }
    }

    pub fn arrival_moment(&self) -> Option<&Moment> {
        match self.session.snapshot().timeline.as_slice() {
            [arrival] if arrival.key == ARRIVAL_KEY && arrival.minute == ARRIVAL_MINUTE => {
                Some(arrival)
            }
            _ => None,
        }
    }

    pub fn feedback(&self) -> String {
        if let Some(Err(error)) = &self.attempt {
            return format!("Arrival event failed. {error}");
        }
        if let Some(moment) = self.arrival_moment() {
            return format!("Minute {} | You reached the marked area.", moment.minute.0);
        }
        "Enter the cyan zone to trigger the arrival event.".to_owned()
    }
}

struct ArrivalRules;

impl Rules for ArrivalRules {
    type Error = Infallible;

    fn evaluate(&mut self, event: &Event, _: Context<'_>) -> RuleEvaluation<Self::Error> {
        let commands = match event {
            Event::ScheduledEvent { event, .. } if event.as_str() == ARRIVAL_EVENT => {
                vec![Command::RecordMoment {
                    key: ARRIVAL_KEY.to_owned(),
                }]
            }
            _ => Vec::new(),
        };
        Ok(commands).into()
    }
}
