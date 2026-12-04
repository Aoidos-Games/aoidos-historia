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
    let corruptions: [(&str, Corrupt); 25] = [
        ("missing fact", |saved| {
            saved.snapshot.facts.remove(&id("delivered"));
        }),
        ("undeclared fact", |saved| {
            saved
                .snapshot
                .facts
                .insert(id("unknown"), Fact::Bool(false));
        }),
        ("wrong fact type", |saved| {
            saved
                .snapshot
                .facts
                .insert(id("delivered"), Fact::Integer(1));
        }),
        ("unknown fact value", |saved| {
            saved
                .snapshot
                .facts
                .insert(id("route"), Fact::Id(id("unknown")));
        }),
        ("missing relationship", |saved| {
            saved.snapshot.relationships.remove(&id("neighbor"));
        }),
        ("unknown relationship", |saved| {
            saved.snapshot.relationships.insert(id("unknown"), 3);
        }),
        ("future timeline minute", |saved| {
            saved.snapshot.timeline[0].minute = Minute(2)
        }),
        ("unordered timeline", |saved| {
            saved.snapshot.timeline.push(Moment {
                minute: Minute(0),
                key: "timeline.arrival".to_owned(),
            })
        }),
        ("unknown timeline message", |saved| {
            saved.snapshot.timeline[0].key = "timeline.unknown".to_owned()
        }),
        ("zero choice counter", |saved| {
            saved.next_choice = ChoiceInstance(0)
        }),
        ("stale choice counter", |saved| {
            saved.next_choice = ChoiceInstance(3)
        }),
        ("wrong choice options", |saved| {
            if let Phase::AwaitingChoice { options, .. } = &mut saved.snapshot.phase {
                options.reverse();
            }
        }),
        ("missing choice origin", |saved| saved.choice_origin = None),
        ("choice origin for running phase", |saved| {
            saved.snapshot.phase = Phase::Running
        }),
        ("unknown choice origin event", |saved| {
            saved.choice_origin.as_mut().expect("pending choice").event = id("unknown")
        }),
        ("unknown choice origin source", |saved| {
            saved.choice_origin.as_mut().expect("pending choice").source = Some(id("unknown"))
        }),
        ("unordered pending", |saved| saved.pending.swap(0, 1)),
        ("past pending event", |saved| {
            saved.pending[0].minute = Minute(0)
        }),
        ("used pending sequence", |saved| {
            saved.pending[0].sequence = saved.next_sequence
        }),
        ("missing initial event", |saved| {
            saved.pending.pop();
        }),
        ("unknown scheduled source", |saved| {
            saved.pending[0].source = Some(id("unknown"))
        }),
        ("missing runtime event source", |saved| {
            saved.pending[0].source = None
        }),
        ("unknown trigger", |saved| {
            saved.triggered.insert(id("unknown"));
        }),
        ("missing initial trigger", |saved| {
            saved.triggered.remove(&id("initial"));
        }),
        ("missing random state", |saved| saved.rng = None),
    ];
    for (case, corrupt) in corruptions {
        let mut changed = saved.clone();
        corrupt(&mut changed);
        assert!(
            Session::restore(world.clone(), triggers.clone(), changed).is_err(),
            "accepted {case}"
        );
    }

    let mut changed = saved;
    changed
        .rng
        .as_mut()
        .expect("random state is enabled")
        .version = 2;
    assert!(matches!(
        Session::restore(world, triggers, changed),
        Err(DomainError::UnsupportedRandomVersion(2))
    ));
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

    let mut invalid = saved;
    invalid.snapshot.phase = Phase::Ended {
        key: "ending.unknown".to_owned(),
    };
    assert!(matches!(
        Session::restore(world, TriggerRules::default(), invalid),
        Err(DomainError::UnknownMessage(_))
    ));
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
