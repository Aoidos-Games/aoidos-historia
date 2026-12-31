#![allow(clippy::expect_used)]

use std::io;

use crate::{Command, Context, Fact, Moment, RuleEvaluation, Schedule};

use super::*;

mod atomicity;
mod checkpoint;
mod indexed_triggers;
mod rollback;
mod triggers;

struct RuleFn<F>(F);

impl<F, T> Rules for RuleFn<F>
where
    F: FnMut(&Event, Context<'_>) -> T,
    T: Into<RuleEvaluation<io::Error>>,
{
    type Error = io::Error;

    fn evaluate(&mut self, event: &Event, context: Context<'_>) -> RuleEvaluation<Self::Error> {
        (self.0)(event, context).into()
    }
}

fn rule(
    f: impl FnMut(&Event, Context<'_>) -> Result<Vec<Command>, io::Error>,
) -> impl Rules<Error = io::Error> {
    RuleFn(f)
}

fn id(value: &str) -> Id {
    Id::new(value).expect("valid fixture ID")
}

fn world(schedule: &[(&str, u32)]) -> World {
    World {
        protagonist: id("postman"),
        people: BTreeSet::from([id("postman"), id("neighbor")]),
        facts: BTreeMap::from([
            (id("delivered"), Fact::Bool(false)),
            (id("route"), Fact::Id(id("neighbor"))),
        ]),
        relationships: BTreeMap::new(),
        events: BTreeSet::from([id("open"), id("same"), id("later"), id("chained")]),
        choices: BTreeMap::from([(id("delivery"), BTreeSet::from([id("self"), id("delegate")]))]),
        messages: BTreeSet::from(["timeline.arrival".to_owned(), "ending.done".to_owned()]),
        schedule: schedule
            .iter()
            .map(|(event, minute)| Schedule {
                event: id(event),
                minute: Minute(*minute),
            })
            .collect(),
    }
}

fn start(schedule: &[(&str, u32)]) -> Session {
    Session::new(world(schedule)).expect("valid world")
}

fn deliver() -> Command {
    Command::SetFact {
        fact: id("delivered"),
        value: Fact::Bool(true),
    }
}

fn record() -> Command {
    Command::RecordMoment {
        key: "timeline.arrival".to_owned(),
    }
}

fn delegated(callback: Event, commands: Vec<Command>) -> impl Rules<Error = io::Error> {
    RuleFn(move |_: &Event, _: Context<'_>| RuleEvaluation::Delegated {
        transition: deliver(),
        callback: callback.clone(),
        commands: Ok(commands.clone()),
    })
}

fn offer() -> Command {
    Command::OfferChoice {
        choice: id("delivery"),
    }
}

fn schedule(event: &str, minute: u32) -> Command {
    Command::ScheduleEvent {
        event: id(event),
        minute: Minute(minute),
    }
}

fn choose(instance: ChoiceInstance, option: &str) -> Intent {
    Intent::Choose {
        instance,
        option: id(option),
    }
}

fn pending(snapshot: &Snapshot) -> ChoiceInstance {
    let Phase::AwaitingChoice { instance, .. } = snapshot.phase else {
        panic!("expected a pending choice");
    };
    instance
}

#[test]
fn advance_orders_by_minute_and_insertion_and_reads_prior_candidate_changes() {
    let schedule_input = [("later", 4), ("same", 3), ("open", 2), ("later", 3)];
    let run = || {
        let mut session = start(&schedule_input);
        let mut events = Vec::new();
        session
            .apply(
                Intent::AdvanceTo(Minute(3)),
                &mut rule(|event, context| {
                    events.push(event.clone());
                    assert_eq!(context.protagonist, &id("postman"));
                    if event.id() == &id("open") {
                        assert_eq!(context.facts[&id("delivered")], Fact::Bool(false));
                        return Ok(vec![deliver(), schedule("chained", 3)]);
                    }
                    assert_eq!(context.facts[&id("delivered")], Fact::Bool(true));
                    Ok(vec![record()])
                }),
            )
            .expect("valid advance");
        assert_eq!(session.next_event_minute(), Some(Minute(4)));
        assert_eq!(session.snapshot().timeline.len(), 3);
        (events, session.snapshot().clone())
    };

    let (events, snapshot) = run();
    assert_eq!(
        events
            .iter()
            .map(|event| event.id().as_str())
            .collect::<Vec<_>>(),
        ["open", "same", "later", "chained"]
    );
    assert_eq!(events[3].source(), Some(&id("open")));
    assert_eq!(run(), (events, snapshot));
}

#[test]
fn story_advance_preserves_order_and_finishes_only_the_story_minute() {
    let mut session = start(&[("later", 4), ("open", 3), ("same", 3)]);
    let mut trace = Vec::new();
    session
        .apply_traced(
            Intent::AdvanceToStoryPoint,
            &mut rule(|event, _| {
                if event.id().as_str() == "open" {
                    return Ok(vec![schedule("chained", 3)]);
                }
                Ok(vec![])
            }),
            &mut trace,
        )
        .expect("advance through the first story minute");
    assert_eq!(
        trace
            .iter()
            .map(|step| step.event.id().as_str())
            .collect::<Vec<_>>(),
        ["open", "same", "chained"]
    );
    assert_eq!(session.snapshot().minute, Minute(3));
    assert_eq!(session.next_event_minute(), Some(Minute(4)));
}

#[test]
fn story_advance_commits_at_the_limit_and_resumes_a_dynamically_extended_minute() {
    let mut session = start(&[("chained", 1), ("later", 2)]);
    let neighbor = id("neighbor");
    let limit = i32::try_from(MAX_EVENTS_PER_INTENT).expect("event budget fits in a relationship");
    let mut rules = rule(|event, context| {
        let count = context.relationships.get(&neighbor).copied().unwrap_or(0);
        if event.id().as_str() == "chained" && count < limit {
            return Ok(vec![
                Command::AdjustRelationship {
                    person: neighbor.clone(),
                    delta: 1,
                },
                schedule("chained", 1),
            ]);
        }
        Ok(vec![])
    });
    let before = session.checkpoint();
    assert_domain_error(
        session.apply(Intent::AdvanceTo(Minute(1)), &mut rules),
        DomainError::EventLimitExceeded {
            limit: MAX_EVENTS_PER_INTENT,
        },
        "fixed advance over event budget",
    );
    assert_eq!(session.checkpoint(), before);

    session
        .apply(Intent::AdvanceToStoryPoint, &mut rules)
        .expect("commit the events within the story advance budget");
    assert_eq!(session.snapshot().minute, Minute(1));
    assert_eq!(session.snapshot().relationships[&neighbor], limit);
    assert_eq!(session.next_event_minute(), Some(Minute(1)));

    session
        .apply(Intent::AdvanceToStoryPoint, &mut rules)
        .expect("resume the same minute");
    assert_eq!(session.snapshot().minute, Minute(1));
    assert_eq!(session.next_event_minute(), Some(Minute(2)));
}

#[test]
fn story_advance_rolls_back_if_an_event_at_the_story_minute_fails() {
    let mut session = start(&[("open", 3), ("same", 3)]);
    let before = session.checkpoint();
    let result = session.apply(
        Intent::AdvanceToStoryPoint,
        &mut rule(|event, _| match event.id().as_str() {
            "open" => Ok(vec![deliver(), record()]),
            _ => Err(io::Error::other("missing record")),
        }),
    );
    assert!(matches!(
        result,
        Err(ApplyError::Rules { event, error })
            if event.as_str() == "same" && error.to_string() == "missing record"
    ));
    assert_eq!(session.checkpoint(), before);
}

fn start_awaiting_choice() -> (Session, ChoiceInstance) {
    let mut session = start(&[("open", 5), ("later", 6)]);
    session
        .apply(
            Intent::AdvanceTo(Minute(10)),
            &mut rule(|event, _| match event.id().as_str() {
                "open" => Ok(vec![schedule("chained", 5)]),
                "chained" => Ok(vec![offer(), schedule("same", 5)]),
                id => panic!("unexpected event {id}"),
            }),
        )
        .expect("offer stops advance");
    let first = pending(session.snapshot());
    (session, first)
}

fn assert_domain_error(
    result: Result<(), ApplyError<io::Error>>,
    expected: DomainError,
    context: &str,
) {
    match result {
        Err(ApplyError::Domain(actual)) => {
            assert_eq!(actual, expected, "unexpected domain error for {context}");
        }
        other => panic!("expected Domain({expected:?}) for {context}, got {other:?}"),
    }
}

fn assert_invalid_command(
    result: Result<(), ApplyError<io::Error>>,
    expected_event: &str,
    expected_position: usize,
    expected_error: DomainError,
    context: &str,
) {
    match result {
        Err(ApplyError::InvalidCommand {
            event,
            position,
            error,
        }) => {
            assert_eq!(event, id(expected_event), "unexpected event for {context}");
            assert_eq!(
                position, expected_position,
                "unexpected position for {context}"
            );
            assert_eq!(error, expected_error, "unexpected error for {context}");
        }
        other => panic!(
            "expected InvalidCommand({expected_event}, {expected_position}, {expected_error:?}) \
             for {context}, got {other:?}"
        ),
    }
}

#[test]
fn choice_offer_pauses_advance_and_rejects_advance_or_unknown_option() {
    let (mut session, first) = start_awaiting_choice();
    let awaiting = session.snapshot().clone();
    assert_eq!(awaiting.minute, Minute(5));
    assert_eq!(session.next_event_minute(), Some(Minute(5)));
    assert_eq!(
        awaiting.phase,
        Phase::AwaitingChoice {
            instance: first,
            choice: id("delivery"),
            options: vec![id("delegate"), id("self")],
        }
    );

    let mut no_rule = rule(|_, _| panic!("rejected intent must not invoke rules"));
    assert_domain_error(
        session.apply(Intent::AdvanceTo(Minute(5)), &mut no_rule),
        DomainError::AdvanceUnavailable,
        "advance while awaiting choice",
    );
    assert_domain_error(
        session.apply(choose(first, "missing"), &mut no_rule),
        DomainError::UnknownOption {
            choice: id("delivery"),
            option: id("missing"),
        },
        "unknown choice option",
    );
    assert_eq!(session.snapshot(), &awaiting);
}

#[test]
fn chained_choice_issues_fresh_instance_and_rejects_stale_or_repeated_choice() {
    let (mut session, first) = start_awaiting_choice();
    let mut no_rule = rule(|_, _| panic!("rejected intent must not invoke rules"));

    session
        .apply(
            choose(first, "self"),
            &mut rule(|event, _| {
                assert_eq!(
                    event,
                    &Event::ChoiceMade {
                        event: id("chained"),
                        minute: Minute(5),
                        source: Some(id("open")),
                        choice: id("delivery"),
                        option: id("self"),
                    }
                );
                Ok(vec![offer()])
            }),
        )
        .expect("choice offers fresh instance");
    let second = pending(session.snapshot());
    assert_ne!(first, second);
    assert_domain_error(
        session.apply(choose(first, "self"), &mut no_rule),
        DomainError::StaleChoice {
            expected: second,
            received: first,
        },
        "stale choice instance",
    );

    session
        .apply(choose(second, "delegate"), &mut rule(|_, _| Ok(Vec::new())))
        .expect("second choice resumes session");
    assert_domain_error(
        session.apply(choose(second, "delegate"), &mut no_rule),
        DomainError::ChooseUnavailable,
        "repeated choice after resuming",
    );
}

#[test]
fn same_minute_advance_resumes_queue_and_ended_session_blocks_further_advance() {
    let (mut session, first) = start_awaiting_choice();
    let mut no_rule = rule(|_, _| panic!("rejected intent must not invoke rules"));
    session
        .apply(choose(first, "delegate"), &mut rule(|_, _| Ok(Vec::new())))
        .expect("choice resumes session");

    session
        .apply(
            Intent::AdvanceTo(Minute(5)),
            &mut rule(|event, _| {
                assert_eq!(event.id(), &id("same"));
                Ok(vec![Command::EndSession {
                    key: "ending.done".to_owned(),
                }])
            }),
        )
        .expect("same minute advance resumes queue");
    assert_eq!(
        session.snapshot().phase,
        Phase::Ended {
            key: "ending.done".to_owned(),
        }
    );
    assert_eq!(session.next_event_minute(), Some(Minute(6)));
    assert_domain_error(
        session.apply(Intent::AdvanceTo(Minute(6)), &mut no_rule),
        DomainError::AdvanceUnavailable,
        "advance after session ended",
    );
}

#[test]
fn invalid_command_from_second_event_rolls_back_whole_advance() {
    let mut session = start(&[("open", 1), ("later", 2)]);
    let before = session.snapshot().clone();
    let error = session
        .apply(
            Intent::AdvanceTo(Minute(2)),
            &mut rule(|event, context| {
                if event.id() == &id("open") {
                    return Ok(vec![
                        deliver(),
                        record(),
                        schedule("chained", 2),
                        Command::AdjustRelationship {
                            person: id("neighbor"),
                            delta: 3,
                        },
                    ]);
                }
                assert_eq!(event.id(), &id("later"));
                assert_eq!(context.relationships[&id("neighbor")], 3);
                assert_eq!(context.facts[&id("delivered")], Fact::Bool(true));
                Ok(vec![record(), schedule("missing", 2)])
            }),
        )
        .expect_err("second event returns invalid event ID");

    assert!(matches!(
        error,
        ApplyError::InvalidCommand { event, position: 2, error: DomainError::UnknownEvent(missing) }
            if event == id("later") && missing == id("missing")
    ));
    assert_eq!(session.snapshot(), &before);
    assert_eq!(session.next_event_minute(), Some(Minute(1)));
    let mut replay = Vec::new();
    session
        .apply(
            Intent::AdvanceTo(Minute(2)),
            &mut rule(|event, context| {
                replay.push(event.id().clone());
                assert_eq!(context.facts[&id("delivered")], Fact::Bool(false));
                Ok(Vec::new())
            }),
        )
        .expect("retry uses original queue");
    assert_eq!(replay, [id("open"), id("later")]);
    assert!(session.snapshot().timeline.is_empty());
    assert_eq!(session.next_event_minute(), None);
}

#[test]
fn rule_failure_keeps_choice_available_for_retry() {
    let mut session = start(&[("open", 1)]);
    session
        .apply(
            Intent::AdvanceTo(Minute(1)),
            &mut rule(|_, _| Ok(vec![offer()])),
        )
        .expect("valid choice offer");
    let before = session.snapshot().clone();
    let intent = choose(pending(&before), "self");
    let mut attempted = None;
    let error = session
        .apply(
            intent.clone(),
            &mut rule(|event, _| {
                attempted = Some(event.clone());
                Err(io::Error::other("script failure"))
            }),
        )
        .expect_err("script fails");
    assert!(matches!(error, ApplyError::Rules { event, .. } if event == id("open")));
    assert_eq!(session.snapshot(), &before);

    session
        .apply(
            intent,
            &mut rule(|event, _| {
                assert_eq!(Some(event), attempted.as_ref());
                Ok(vec![deliver(), record()])
            }),
        )
        .expect("choice may be retried");
    assert_eq!(session.snapshot().phase, Phase::Running);
    assert_eq!(session.snapshot().facts[&id("delivered")], Fact::Bool(true));
    assert_eq!(session.snapshot().timeline[0].minute, Minute(1));
}

#[test]
fn command_limit_accepts_boundary_and_rejects_excess_before_applying() {
    let mut session = start(&[("open", 0)]);
    let before = session.snapshot().clone();
    assert!(matches!(
        session.apply(
            Intent::AdvanceTo(Minute(0)),
            &mut rule(|_, _| Ok(vec![record(); MAX_COMMANDS_PER_EVENT + 1]))
        ),
        Err(ApplyError::CommandLimitExceeded { event, count, limit })
            if event == id("open") && limit == MAX_COMMANDS_PER_EVENT && count == limit + 1
    ));
    assert_eq!(session.snapshot(), &before);
    assert_eq!(session.next_event_minute(), Some(Minute(0)));
    session
        .apply(
            Intent::AdvanceTo(Minute(0)),
            &mut rule(|_, _| Ok(vec![record(); MAX_COMMANDS_PER_EVENT])),
        )
        .expect("accept exact command limit");
    assert_eq!(session.snapshot().timeline.len(), MAX_COMMANDS_PER_EVENT);
}

#[test]
fn event_limit_rolls_back_a_same_minute_cycle() {
    let mut session = start(&[("open", 0)]);
    let before = session.snapshot().clone();
    let mut calls = 0;
    assert!(matches!(
        session.apply(
            Intent::AdvanceTo(Minute(0)),
            &mut rule(|_, _| {
                calls += 1;
                Ok(vec![record(), schedule("open", 0)])
            }),
        ),
        Err(ApplyError::Domain(DomainError::EventLimitExceeded { limit }))
            if limit == MAX_EVENTS_PER_INTENT
    ));
    assert_eq!(calls, MAX_EVENTS_PER_INTENT);
    assert_eq!(session.snapshot(), &before);
    assert_eq!(session.next_event_minute(), Some(Minute(0)));

    calls = 0;
    session
        .apply(
            Intent::AdvanceTo(Minute(1)),
            &mut rule(|_, _| {
                calls += 1;
                if calls < MAX_EVENTS_PER_INTENT {
                    return Ok(vec![schedule("open", 0)]);
                }
                Ok(Vec::new())
            }),
        )
        .expect("accept exact event limit when no more events are due");
    assert_eq!(calls, MAX_EVENTS_PER_INTENT);
    assert_eq!(session.snapshot().minute, Minute(1));
    assert_eq!(session.next_event_minute(), None);
}

#[test]
fn initial_world_rejects_invalid_references() {
    assert!(matches!(Id::new(""), Err(DomainError::InvalidId(_))));
    assert!(matches!(Id::new(" bad/字"), Err(DomainError::InvalidId(_))));

    let mut invalid = world(&[]);
    invalid.protagonist = id("missing");
    assert_eq!(
        invalid.validate(),
        Err(DomainError::UnknownPerson(id("missing")))
    );

    let mut invalid = world(&[]);
    invalid.relationships.insert(id("missing"), 1);
    assert_eq!(
        invalid.validate(),
        Err(DomainError::UnknownPerson(id("missing")))
    );

    let mut invalid = world(&[]);
    invalid.choices.insert(id("empty"), BTreeSet::new());
    assert_eq!(
        invalid.validate(),
        Err(DomainError::EmptyChoice(id("empty")))
    );

    let invalid = world(&[("missing", 1)]);
    assert_eq!(
        invalid.validate(),
        Err(DomainError::UnknownEvent(id("missing")))
    );

    let mut invalid = world(&[]);
    invalid.facts.insert(id("route"), Fact::Id(id("missing")));
    assert_eq!(
        invalid.validate(),
        Err(DomainError::UnknownFactValue(id("missing")))
    );
}

#[test]
fn invalid_commands_preserve_snapshot_and_schedule() {
    let mut world = world(&[("open", 1)]);
    world.relationships.insert(id("neighbor"), i32::MAX);
    let mut session = Session::new(world).expect("valid world");
    let before = session.snapshot().clone();
    let cases = [
        (
            "unknown fact",
            Command::SetFact {
                fact: id("missing"),
                value: Fact::Integer(3),
            },
            DomainError::UnknownFact(id("missing")),
        ),
        (
            "fact type mismatch",
            Command::SetFact {
                fact: id("delivered"),
                value: Fact::Integer(3),
            },
            DomainError::FactTypeMismatch(id("delivered")),
        ),
        (
            "unknown fact value",
            Command::SetFact {
                fact: id("route"),
                value: Fact::Id(id("missing")),
            },
            DomainError::UnknownFactValue(id("missing")),
        ),
        (
            "unknown person",
            Command::AdjustRelationship {
                person: id("missing"),
                delta: 1,
            },
            DomainError::UnknownPerson(id("missing")),
        ),
        (
            "relationship overflow",
            Command::AdjustRelationship {
                person: id("neighbor"),
                delta: 1,
            },
            DomainError::RelationshipOverflow(id("neighbor")),
        ),
        (
            "past scheduled minute",
            schedule("chained", 0),
            DomainError::PastMinute {
                current: Minute(1),
                requested: Minute(0),
            },
        ),
        (
            "unknown pool",
            Command::DrawEvent {
                pool: id("missing"),
            },
            DomainError::UnknownPool(id("missing")),
        ),
        (
            "unknown choice",
            Command::OfferChoice {
                choice: id("missing"),
            },
            DomainError::UnknownChoice(id("missing")),
        ),
        (
            "unknown timeline message",
            Command::RecordMoment {
                key: "timeline.missing".to_owned(),
            },
            DomainError::UnknownMessage("timeline.missing".to_owned()),
        ),
        (
            "unknown ending message",
            Command::EndSession {
                key: "ending.missing".to_owned(),
            },
            DomainError::UnknownMessage("ending.missing".to_owned()),
        ),
    ];
    for (case, command, expected) in cases {
        assert_invalid_command(
            session.apply(
                Intent::AdvanceTo(Minute(1)),
                &mut rule(|_, _| Ok(vec![command.clone()])),
            ),
            "open",
            1,
            expected,
            case,
        );
        assert_eq!(session.snapshot(), &before, "snapshot changed for {case}");
        assert_eq!(
            session.next_event_minute(),
            Some(Minute(1)),
            "schedule changed for {case}"
        );
    }
}

#[test]
fn second_phase_transition_in_same_event_is_rejected() {
    let mut session = start(&[("open", 1)]);
    let before = session.snapshot().clone();
    assert_invalid_command(
        session.apply(
            Intent::AdvanceTo(Minute(1)),
            &mut rule(|_, _| Ok(vec![offer(), offer()])),
        ),
        "open",
        2,
        DomainError::TransitionUnavailable,
        "second offer in same event",
    );
    assert_eq!(session.snapshot(), &before);
    assert_eq!(session.next_event_minute(), Some(Minute(1)));
}

#[test]
fn choice_option_is_valid_fact_id_after_offering_choice() {
    let mut session = start(&[("open", 1)]);
    session
        .apply(
            Intent::AdvanceTo(Minute(1)),
            &mut rule(|_, _| {
                Ok(vec![
                    offer(),
                    Command::SetFact {
                        fact: id("route"),
                        value: Fact::Id(id("delegate")),
                    },
                ])
            }),
        )
        .expect("a choice option is a valid fact ID");
    assert_eq!(pending(session.snapshot()), ChoiceInstance(1));
    assert_eq!(
        session.snapshot().facts[&id("route")],
        Fact::Id(id("delegate"))
    );
}

#[test]
fn time_bounds_and_choice_counter_overflow_are_checked() {
    let mut no_rule = rule(|_, _| panic!("no event is due"));
    let mut empty = start(&[]);
    empty
        .apply(Intent::AdvanceTo(Minute(u32::MAX)), &mut no_rule)
        .expect("largest supported minute");
    assert!(matches!(
        empty.apply(Intent::AdvanceTo(Minute(u32::MAX - 1)), &mut no_rule),
        Err(ApplyError::Domain(DomainError::PastMinute { .. }))
    ));
    assert_eq!(empty.snapshot().minute, Minute(u32::MAX));

    let mut session = start(&[("open", 1)]);
    session.state.next_choice = ChoiceInstance(u64::MAX);
    let before = session.snapshot().clone();
    assert!(matches!(
        session.apply(
            Intent::AdvanceTo(Minute(1)),
            &mut rule(|_, _| Ok(vec![offer()]))
        ),
        Err(ApplyError::InvalidCommand {
            error: DomainError::ChoiceInstanceOverflow,
            ..
        })
    ));
    assert_eq!(session.snapshot(), &before);
    assert_eq!(session.next_event_minute(), Some(Minute(1)));
}

#[test]
fn traced_apply_includes_rejected_callbacks_without_committing() {
    let mut session = start(&[("open", 1), ("later", 2)]);
    let before = session.checkpoint();
    let mut trace = Vec::new();
    assert!(matches!(session.apply_traced(
        Intent::AdvanceTo(Minute(2)),
        &mut rule(|event, _| match event.id().as_str() {
            "open" => Ok(vec![record()]),
            _ => Err(io::Error::other("failed callback")),
        }),
        &mut trace,
    ), Err(ApplyError::Rules { event, .. }) if event == id("later")));
    assert_eq!(session.checkpoint(), before);
    assert_eq!(
        trace,
        [
            TraceStep {
                event: Event::ScheduledEvent {
                    event: id("open"),
                    minute: Minute(1),
                    source: None
                },
                commands: Some(vec![record()]),
                host: false,
            },
            TraceStep {
                event: Event::ScheduledEvent {
                    event: id("later"),
                    minute: Minute(2),
                    source: None
                },
                commands: None,
                host: false,
            },
        ]
    );

    let invalid = schedule("missing", 1);
    assert!(matches!(
        session.apply_traced(
            Intent::AdvanceTo(Minute(2)),
            &mut rule(|_, _| Ok(vec![record(), invalid.clone()])),
            &mut trace,
        ),
        Err(ApplyError::InvalidCommand { position: 2, .. })
    ));
    assert_eq!(session.checkpoint(), before);
    assert_eq!(trace[2].commands, Some(vec![record(), invalid]));

    assert!(matches!(
        session.apply_traced(
            choose(ChoiceInstance(1), "self"),
            &mut rule(|_, _| panic!("rejected intent cannot call rules")),
            &mut trace,
        ),
        Err(ApplyError::Domain(DomainError::ChooseUnavailable))
    ));
    assert_eq!(trace.len(), 3);
}

#[test]
fn delegation_rejects_callbacks_with_the_wrong_shape_minute_or_source() {
    let mut session = start(&[("open", 1)]);
    let before = session.checkpoint();
    let malformed = [
        Event::ScheduledEvent {
            event: id("same"),
            minute: Minute(2),
            source: Some(id("open")),
        },
        Event::ScheduledEvent {
            event: id("same"),
            minute: Minute(1),
            source: Some(id("later")),
        },
        Event::ChoiceMade {
            event: id("same"),
            minute: Minute(1),
            source: Some(id("open")),
            choice: id("delivery"),
            option: id("self"),
        },
    ];
    for callback in malformed {
        for evaluation in [Ok(vec![offer()]), Err(io::Error::other("callback failed"))] {
            let mut evaluation = Some(evaluation);
            let mut rules = RuleFn(|_: &Event, _: Context<'_>| RuleEvaluation::Delegated {
                transition: deliver(),
                callback: callback.clone(),
                commands: evaluation.take().expect("每次只调用一次规则"),
            });
            let result = session.apply(Intent::AdvanceTo(Minute(1)), &mut rules);
            assert!(
                matches!(
                    &result,
                    Err(ApplyError::InvalidCallback { event, callback })
                        if event == &id("open") && callback == &id("same")
                ),
                "{callback:?} 应被拒绝，实际结果为 {result:?}"
            );
            assert_eq!(session.checkpoint(), before, "{callback:?}");
        }
    }
}

#[test]
fn delegated_commands_share_the_core_limit_with_the_host_transition() {
    let mut session = start(&[("open", 1)]);
    let before = session.checkpoint();
    let callback = Event::ScheduledEvent {
        event: id("same"),
        minute: Minute(1),
        source: Some(id("open")),
    };
    let result = session.apply(
        Intent::AdvanceTo(Minute(1)),
        &mut delegated(callback.clone(), vec![record(); MAX_COMMANDS_PER_EVENT]),
    );
    assert!(matches!(
        result,
        Err(ApplyError::CommandLimitExceeded { event, count, limit })
            if event == id("same") && count == MAX_COMMANDS_PER_EVENT && limit + 1 == count
    ));
    assert_eq!(session.checkpoint(), before);

    session
        .apply(
            Intent::AdvanceTo(Minute(1)),
            &mut delegated(callback, vec![record(); MAX_COMMANDS_PER_EVENT - 1]),
        )
        .expect("宿主和脚本命令总数达到上限时仍可提交");
    assert_eq!(
        session.snapshot().timeline.len(),
        MAX_COMMANDS_PER_EVENT - 1
    );
    assert_eq!(session.snapshot().facts[&id("delivered")], Fact::Bool(true));
}

#[test]
fn adjust_fact_applies_positive_negative_zero_and_boundary_deltas() {
    let mut boundary_world = world(&[("open", 1), ("same", 2), ("later", 3)]);
    boundary_world.facts.insert(id("score"), Fact::Integer(10));
    let mut session = Session::new(boundary_world).expect("valid world");

    session
        .apply(
            Intent::AdvanceTo(Minute(3)),
            &mut rule(|event, _| match event.id().as_str() {
                "open" => Ok(vec![
                    Command::AdjustFact {
                        fact: id("score"),
                        delta: 5,
                    },
                    Command::AdjustFact {
                        fact: id("score"),
                        delta: -20,
                    },
                    Command::AdjustFact {
                        fact: id("score"),
                        delta: 0,
                    },
                ]),
                "same" => Ok(vec![
                    Command::SetFact {
                        fact: id("score"),
                        value: Fact::Integer(i32::MAX),
                    },
                    Command::AdjustFact {
                        fact: id("score"),
                        delta: 0,
                    },
                ]),
                "later" => Ok(vec![
                    Command::SetFact {
                        fact: id("score"),
                        value: Fact::Integer(i32::MIN),
                    },
                    Command::AdjustFact {
                        fact: id("score"),
                        delta: 0,
                    },
                ]),
                other => panic!("unexpected event {other}"),
            }),
        )
        .expect("valid adjust_fact deltas");

    assert_eq!(
        session.snapshot().facts[&id("score")],
        Fact::Integer(i32::MIN)
    );

    // 单独验证正负与零增量结果精确生效。
    let mut delta_world = world(&[("open", 1)]);
    delta_world.facts.insert(id("score"), Fact::Integer(10));
    let mut session = Session::new(delta_world).expect("valid world");
    session
        .apply(
            Intent::AdvanceTo(Minute(1)),
            &mut rule(|_, _| {
                Ok(vec![
                    Command::AdjustFact {
                        fact: id("score"),
                        delta: 5,
                    },
                    Command::AdjustFact {
                        fact: id("score"),
                        delta: -20,
                    },
                    Command::AdjustFact {
                        fact: id("score"),
                        delta: 0,
                    },
                ])
            }),
        )
        .expect("positive, negative, and zero deltas");
    assert_eq!(session.snapshot().facts[&id("score")], Fact::Integer(-5));
}

#[test]
fn adjust_fact_rejects_invalid_targets_and_overflow_with_atomic_rollback() {
    let mut world = world(&[("open", 1)]);
    world.facts.insert(id("high"), Fact::Integer(i32::MAX));
    world.facts.insert(id("low"), Fact::Integer(i32::MIN));
    let mut session = Session::new(world).expect("valid world");
    let before_snapshot = session.snapshot().clone();
    let before_checkpoint = session.checkpoint();

    let cases = [
        (
            "integer overflow",
            Command::AdjustFact {
                fact: id("high"),
                delta: 1,
            },
            DomainError::FactOverflow(id("high")),
        ),
        (
            "integer underflow",
            Command::AdjustFact {
                fact: id("low"),
                delta: -1,
            },
            DomainError::FactOverflow(id("low")),
        ),
        (
            "unknown fact",
            Command::AdjustFact {
                fact: id("missing"),
                delta: 1,
            },
            DomainError::UnknownFact(id("missing")),
        ),
        (
            "bool fact type mismatch",
            Command::AdjustFact {
                fact: id("delivered"),
                delta: 1,
            },
            DomainError::FactTypeMismatch(id("delivered")),
        ),
        (
            "id fact type mismatch",
            Command::AdjustFact {
                fact: id("route"),
                delta: 1,
            },
            DomainError::FactTypeMismatch(id("route")),
        ),
    ];

    for (case, command, expected) in cases {
        // 先执行合法命令再执行非法 AdjustFact，确认整个意图原子回滚。
        assert_invalid_command(
            session.apply(
                Intent::AdvanceTo(Minute(1)),
                &mut rule(|_, _| Ok(vec![deliver(), command.clone()])),
            ),
            "open",
            2,
            expected,
            case,
        );
        assert_eq!(
            session.snapshot(),
            &before_snapshot,
            "snapshot changed for {case}"
        );
        assert_eq!(
            session.checkpoint(),
            before_checkpoint,
            "checkpoint changed for {case}"
        );
        assert_eq!(
            session.next_event_minute(),
            Some(Minute(1)),
            "schedule changed for {case}"
        );
    }
}
