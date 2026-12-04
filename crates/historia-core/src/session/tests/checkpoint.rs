use super::triggers::{delivered, draw, trigger, weighted};
use super::*;

fn fixture() -> (World, TriggerRules) {
    let mut world = world(&[("open", 1), ("same", 2), ("later", 4)]);
    world.relationships.insert(id("neighbor"), 3);
    let rules = TriggerRules {
        conditional: vec![
            trigger("initial", "same", vec![]),
            trigger("delivery", "later", vec![delivered()]),
        ],
        pools: BTreeMap::from([(
            id("weighted"),
            vec![weighted(Some("same"), 1, vec![]), weighted(None, 3, vec![])],
        )]),
    };
    (world, rules)
}

fn waiting(world: World, triggers: TriggerRules) -> Session {
    let mut session = Session::with_triggers(world, triggers, 6).expect("valid declarations");
    session
        .apply(
            Intent::AdvanceTo(Minute(4)),
            &mut rule(|event, _| {
                Ok(match event.id().as_str() {
                    "open" => vec![
                        schedule("chained", 1),
                        deliver(),
                        draw("weighted"),
                        record(),
                    ],
                    "chained" => vec![offer()],
                    _ => vec![],
                })
            }),
        )
        .expect("session reaches a pending choice");
    session
}

#[test]
fn restored_choice_keeps_origin_rng_and_trigger_state() {
    let (world, triggers) = fixture();
    let mut original = waiting(world.clone(), triggers.clone());
    let saved = original.checkpoint();
    let instance = pending(&saved.snapshot);
    let mut restored =
        Session::restore(world, triggers, saved.clone()).expect("restore pending session");
    assert_eq!(restored.checkpoint(), saved);
    assert_eq!(restored.next_event_minute(), Some(Minute(1)));

    let run = |session: &mut Session| {
        let mut trace = Vec::new();
        session
            .apply_traced(
                choose(instance, "self"),
                &mut rule(|event, _| {
                    assert_eq!(
                        event,
                        &Event::ChoiceMade {
                            event: id("chained"),
                            minute: Minute(1),
                            source: Some(id("open")),
                            choice: id("delivery"),
                            option: id("self"),
                        }
                    );
                    Ok(vec![draw("weighted"), record()])
                }),
                &mut trace,
            )
            .expect("restored choice can continue");
        session
            .apply_traced(
                Intent::AdvanceTo(Minute(4)),
                &mut rule(|event, _| {
                    if event.id() == &id("later") && event.source().is_none() {
                        return Ok(vec![Command::EndSession {
                            key: "ending.done".to_owned(),
                        }]);
                    }
                    Ok(vec![record()])
                }),
                &mut trace,
            )
            .expect("restored queue reaches ending");
        (session.checkpoint(), trace)
    };
    let (finished, trace) = run(&mut original);
    assert_eq!(
        trace
            .iter()
            .map(|step| step.event.id().as_str())
            .collect::<Vec<_>>(),
        ["chained", "same", "later", "same", "later",]
    );
    assert_eq!(
        finished
            .rng
            .as_ref()
            .expect("random state is enabled")
            .state,
        0x3c6e_f372_fe94_f830
    );
    assert_eq!(
        finished.snapshot.phase,
        Phase::Ended {
            key: "ending.done".to_owned()
        }
    );
    assert_eq!(run(&mut restored), (finished, trace));
}

#[test]
fn checkpoint_rejects_corrupt_state_before_publishing() {
    let (world, triggers) = fixture();
    let saved = waiting(world.clone(), triggers.clone()).checkpoint();
    type Corrupt = fn(&mut SessionCheckpoint);
    let corruptions: [(&str, Corrupt, DomainError); 32] = [
        (
            "missing fact",
            |saved| {
                saved.snapshot.facts.remove(&id("delivered"));
            },
            DomainError::InvalidCheckpoint("missing declared fact"),
        ),
        (
            "undeclared fact",
            |saved| {
                saved
                    .snapshot
                    .facts
                    .insert(id("unknown"), Fact::Bool(false));
            },
            DomainError::UnknownFact(id("unknown")),
        ),
        (
            "wrong fact type",
            |saved| {
                saved
                    .snapshot
                    .facts
                    .insert(id("delivered"), Fact::Integer(1));
            },
            DomainError::FactTypeMismatch(id("delivered")),
        ),
        (
            "unknown fact value",
            |saved| {
                saved
                    .snapshot
                    .facts
                    .insert(id("route"), Fact::Id(id("unknown")));
            },
            DomainError::UnknownFactValue(id("unknown")),
        ),
        (
            "missing relationship",
            |saved| {
                saved.snapshot.relationships.remove(&id("neighbor"));
            },
            DomainError::InvalidCheckpoint("missing initial relationship"),
        ),
        (
            "unknown relationship",
            |saved| {
                saved.snapshot.relationships.insert(id("unknown"), 3);
            },
            DomainError::UnknownPerson(id("unknown")),
        ),
        (
            "future timeline minute",
            |saved| saved.snapshot.timeline[0].minute = Minute(2),
            DomainError::InvalidCheckpoint("timeline minute is out of order"),
        ),
        (
            "unordered timeline",
            |saved| {
                saved.snapshot.timeline.push(Moment {
                    minute: Minute(0),
                    key: "timeline.arrival".to_owned(),
                })
            },
            DomainError::InvalidCheckpoint("timeline minute is out of order"),
        ),
        (
            "unknown timeline message",
            |saved| saved.snapshot.timeline[0].key = "timeline.unknown".to_owned(),
            DomainError::UnknownMessage("timeline.unknown".to_owned()),
        ),
        (
            "zero choice counter",
            |saved| saved.next_choice = ChoiceInstance(0),
            DomainError::InvalidCheckpoint("choice counter is zero"),
        ),
        (
            "zero choice instance with counter one",
            |saved| {
                saved.next_choice = ChoiceInstance(1);
                if let Phase::AwaitingChoice { instance, .. } = &mut saved.snapshot.phase {
                    *instance = ChoiceInstance(0);
                }
            },
            DomainError::InvalidCheckpoint("choice instance does not match its counter"),
        ),
        (
            "stale choice counter",
            |saved| saved.next_choice = ChoiceInstance(3),
            DomainError::InvalidCheckpoint("choice instance does not match its counter"),
        ),
        (
            "unknown choice declaration",
            |saved| {
                if let Phase::AwaitingChoice { choice, .. } = &mut saved.snapshot.phase {
                    *choice = id("unknown");
                }
            },
            DomainError::UnknownChoice(id("unknown")),
        ),
        (
            "wrong choice options",
            |saved| {
                if let Phase::AwaitingChoice { options, .. } = &mut saved.snapshot.phase {
                    options.reverse();
                }
            },
            DomainError::InvalidCheckpoint("choice options differ from the declaration"),
        ),
        (
            "missing choice origin",
            |saved| saved.choice_origin = None,
            DomainError::InvalidCheckpoint("choice origin does not match the phase"),
        ),
        (
            "choice origin for running phase",
            |saved| saved.snapshot.phase = Phase::Running,
            DomainError::InvalidCheckpoint("choice origin does not match the phase"),
        ),
        (
            "unknown choice origin event",
            |saved| saved.choice_origin.as_mut().expect("pending choice").event = id("unknown"),
            DomainError::UnknownEvent(id("unknown")),
        ),
        (
            "unknown choice origin source",
            |saved| {
                saved.choice_origin.as_mut().expect("pending choice").source = Some(id("unknown"))
            },
            DomainError::UnknownEvent(id("unknown")),
        ),
        (
            "sequence counter precedes initial queue",
            |saved| saved.next_sequence = 0,
            DomainError::InvalidCheckpoint("event sequence counter precedes the initial queue"),
        ),
        (
            "unordered pending",
            |saved| saved.pending.swap(0, 1),
            DomainError::InvalidCheckpoint("pending events are out of order"),
        ),
        (
            "past pending event",
            |saved| saved.pending[0].minute = Minute(0),
            DomainError::InvalidCheckpoint("pending events are out of order"),
        ),
        (
            "used pending sequence",
            |saved| saved.pending[0].sequence = saved.next_sequence,
            DomainError::InvalidCheckpoint("invalid pending event sequence"),
        ),
        (
            "duplicate pending sequence",
            |saved| {
                let first_sequence = saved.pending[0].sequence;
                saved.pending.last_mut().expect("pending entries").sequence = first_sequence;
            },
            DomainError::InvalidCheckpoint("invalid pending event sequence"),
        ),
        (
            "unknown pending event",
            |saved| saved.pending[0].event = id("unknown"),
            DomainError::UnknownEvent(id("unknown")),
        ),
        (
            "changed initial pending event",
            |saved| {
                let initial_entry = saved
                    .pending
                    .iter_mut()
                    .find(|entry| entry.source.is_none())
                    .expect("remaining initial pending event");
                initial_entry.event = id("open");
            },
            DomainError::InvalidCheckpoint("initial pending event was changed"),
        ),
        (
            "missing initial event",
            |saved| {
                saved.pending.pop();
            },
            DomainError::InvalidCheckpoint("missing pending initial event"),
        ),
        (
            "unknown scheduled source",
            |saved| saved.pending[0].source = Some(id("unknown")),
            DomainError::UnknownEvent(id("unknown")),
        ),
        (
            "missing runtime event source",
            |saved| saved.pending[0].source = None,
            DomainError::InvalidCheckpoint("queued event has no source"),
        ),
        (
            "unknown trigger",
            |saved| {
                saved.triggered.insert(id("unknown"));
            },
            DomainError::InvalidCheckpoint(
                "triggered IDs differ from the initial state or declarations",
            ),
        ),
        (
            "missing initial trigger",
            |saved| {
                saved.triggered.remove(&id("initial"));
            },
            DomainError::InvalidCheckpoint(
                "triggered IDs differ from the initial state or declarations",
            ),
        ),
        (
            "missing random state",
            |saved| saved.rng = None,
            DomainError::InvalidCheckpoint("random state does not match the declarations"),
        ),
        (
            "unsupported random version",
            |saved| {
                saved.rng.as_mut().expect("random state is enabled").version = 2;
            },
            DomainError::UnsupportedRandomVersion(2),
        ),
    ];
    for (case, corrupt, expected) in corruptions {
        let mut changed = saved.clone();
        corrupt(&mut changed);
        let actual = Session::restore(world.clone(), triggers.clone(), changed).expect_err(case);
        assert_eq!(actual, expected, "unexpected error for {case}");
    }
}

#[test]
fn ordinary_world_restores_without_random_state_or_triggers() {
    let world = world(&[("open", 3)]);
    let mut session = Session::new(world.clone()).expect("valid world");
    session
        .apply(
            Intent::AdvanceTo(Minute(3)),
            &mut rule(|_, _| {
                Ok(vec![
                    record(),
                    Command::EndSession {
                        key: "ending.done".to_owned(),
                    },
                ])
            }),
        )
        .expect("ordinary world ends");
    let saved = session.checkpoint();
    assert!(saved.rng.is_none());
    assert!(saved.triggered.is_empty());
    let restored = Session::restore(world.clone(), TriggerRules::default(), saved.clone())
        .expect("ordinary world restores");
    assert_eq!(restored.checkpoint(), saved);

    let mut invalid_ending = saved.clone();
    invalid_ending.snapshot.phase = Phase::Ended {
        key: "ending.unknown".to_owned(),
    };
    assert_eq!(
        Session::restore(world.clone(), TriggerRules::default(), invalid_ending)
            .expect_err("unknown ending message"),
        DomainError::UnknownMessage("ending.unknown".to_owned())
    );

    let mut unexpected_rng = saved;
    unexpected_rng.rng = Some(RngCheckpoint {
        version: 1,
        state: 0,
    });
    assert_eq!(
        Session::restore(world, TriggerRules::default(), unexpected_rng)
            .expect_err("unexpected random state"),
        DomainError::InvalidCheckpoint("random state does not match the declarations")
    );
}

#[cfg(feature = "checkpoint-serde")]
#[test]
fn serde_decoding_preserves_id_validation() {
    use serde::Deserialize;
    use serde::de::value::{Error, StrDeserializer};

    assert_eq!(
        Id::deserialize(StrDeserializer::<Error>::new("valid-id")).expect("decode valid ID"),
        id("valid-id")
    );
    assert!(Id::deserialize(StrDeserializer::<Error>::new("bad/id")).is_err());
}
