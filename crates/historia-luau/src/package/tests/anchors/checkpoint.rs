use super::*;
use historia_core::{MAX_EVENTS_PER_INTENT, QueuedEventCheckpoint, SessionCheckpoint};
use std::fmt::Write as _;
use yuki_platform::staging::Staging;

fn ferry_scenario() -> Scenario {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/luau/fixtures/positive/packages/anchor-window");
    load(&fixture).expect("load ferry anchor fixture")
}

fn ferry_choice(scenario: &Scenario) -> SessionCheckpoint {
    let mut session = scenario.new_session(0).expect("start ferry session");
    let mut script = Script::new(scenario).expect("assemble ferry rules");
    session
        .apply(Intent::AdvanceTo(Minute(6)), &mut script)
        .expect("reach ferry choice");
    session.checkpoint()
}

#[track_caller]
fn assert_invalid_checkpoint(scenario: &Scenario, checkpoint: SessionCheckpoint, detail: &str) {
    let result = scenario.restore_session(checkpoint);
    assert!(
        matches!(&result, Err(DomainError::InvalidCheckpoint(actual)) if *actual == detail),
        "expected {detail:?}, got {result:?}"
    );
}

#[test]
fn ferry_choice_requires_its_offer_and_open_stage() {
    let scenario = ferry_scenario();
    let original = ferry_choice(&scenario);
    let restored = scenario
        .restore_session(original.clone())
        .expect("restore untouched ferry choice");
    assert_eq!(restored.checkpoint(), original);

    let mut wrong_origin = original.clone();
    wrong_origin
        .choice_origin
        .as_mut()
        .expect("pending choice must have an origin")
        .event = Id::new("lose-seal").expect("declared event ID");
    assert_invalid_checkpoint(
        &scenario,
        wrong_origin,
        "invalid anchor choice origin or state",
    );

    let fact = Id::new("anchor-ferry-permit-state").expect("declared anchor fact");
    let mut waiting = original.clone();
    waiting
        .snapshot
        .facts
        .insert(fact.clone(), Fact::Integer(0));
    assert_invalid_checkpoint(
        &scenario,
        waiting,
        "anchor state does not match its window boundaries",
    );

    let mut resolved = original;
    resolved.snapshot.facts.insert(fact, Fact::Integer(2));
    assert_invalid_checkpoint(&scenario, resolved, "invalid anchor choice origin or state");
}

#[test]
fn an_anchor_cannot_be_resolved_before_any_choice_was_issued() {
    let scenario = ferry_scenario();
    let mut session = scenario.new_session(0).expect("start ferry session");
    let mut script = Script::new(&scenario).expect("assemble ferry rules");
    session
        .apply(Intent::AdvanceTo(Minute(4)), &mut script)
        .expect("advance to the opening before the offer");
    let mut checkpoint = session.checkpoint();
    assert_eq!(checkpoint.snapshot.phase, Phase::Running);
    assert_eq!(checkpoint.next_choice.0, 1);
    let fact = Id::new("anchor-ferry-permit-state").expect("declared anchor fact");
    assert_eq!(
        checkpoint.snapshot.facts.insert(fact, Fact::Integer(2)),
        Some(Fact::Integer(1))
    );
    assert_invalid_checkpoint(
        &scenario,
        checkpoint,
        "anchor resolutions exceed the issued choice count",
    );
}

#[test]
fn ferry_choice_cannot_be_pending_in_the_closing_minute() {
    let scenario = ferry_scenario();
    let mut checkpoint = ferry_choice(&scenario);
    let close = Minute(10);
    checkpoint.snapshot.minute = close;
    checkpoint.pending.retain(|entry| entry.minute >= close);
    assert_invalid_checkpoint(
        &scenario,
        checkpoint,
        "invalid anchor choice origin or state",
    );
}

#[test]
fn dynamically_queued_boundaries_and_outcomes_cannot_be_restored() {
    let scenario = ferry_scenario();
    let original = scenario
        .new_session(0)
        .expect("start ferry session")
        .checkpoint();
    for (event, minute, detail) in [
        (
            "anchor-ferry-permit-open",
            4,
            "invalid queued anchor boundary",
        ),
        (
            "anchor-ferry-permit-close",
            10,
            "invalid queued anchor boundary",
        ),
        ("approve-permit", 6, "queued anchor outcome"),
    ] {
        let mut checkpoint = original.clone();
        checkpoint.pending.push(QueuedEventCheckpoint {
            event: Id::new(event).expect("declared event ID"),
            minute: Minute(minute),
            sequence: checkpoint.next_sequence,
            source: Some(Id::new("lose-seal").expect("declared event ID")),
        });
        checkpoint.next_sequence += 1;
        checkpoint.pending.sort();
        assert_invalid_checkpoint(&scenario, checkpoint, detail);
    }
}

const PREAMBLE: &str = r#"
[[anchor]]
id = "preamble"
title_key = "scene.title"
choice = "prompt"
offer_event = "arrive-early"
window = { opens = 8, closes = 10, nominal = 8 }
on_expire = { outcome = "early" }
on_invalid = { policy = "system", outcome = "early" }
evidence = [{ fiction = true, note = "虚构验证数据" }]

[[anchor.outcomes]]
id = "early"
option = "stay"
event = "stand-in-early"
"#;

fn same_minute_scenario(window: &str, command: &str) -> Scenario {
    let anchor = ANCHORS.replace("opens = 10, closes = 12, nominal = 10", window);
    let world = world()
        .replace(
            "\"stand-in\"]",
            "\"stand-in\", \"arrive-early\", \"stand-in-early\"]",
        )
        .replace(
            "[choices]",
            "[choices]\nprompt = [\"stay\"]\nnote = [\"stay\"]",
        );
    checkpoint_scenario(
        &format!("{PREAMBLE}{anchor}"),
        &world,
        "\"choice.prompt\" = \"询问\"\n\"choice.note\" = \"确认\"\n\"ending.preamble\" = \"结束\"",
        &format!(
            "return function(event)\n\
            if event.event == 'stand-in-early' and event.kind == 'ScheduledEvent' then\n\
            return {{ {command} }}\nend\nreturn {{}}\nend"
        ),
    )
}

fn checkpoint_scenario(anchors: &str, world: &str, labels: &str, source: &str) -> Scenario {
    let scratch = Staging::create(&std::env::temp_dir(), "historia package test")
        .expect("create test directory");
    let root = package(scratch.path());
    set_api(&root, 3);
    fs::write(scene_root(&root).join(ANCHORS_FILE), anchors).expect("write anchors");
    fs::write(scene_root(&root).join(WORLD_FILE), world).expect("write world");
    fs::write(
        scene_root(&root).join("locales/zh-Hans.toml"),
        format!("{DEFAULT_CATALOG}\n{labels}"),
    )
    .expect("write labels");
    fs::write(scene_root(&root).join("script files/main.luau"), source).expect("write rules");
    load(&root).expect("load checkpoint scenario")
}

#[test]
fn a_choice_can_pause_and_resume_before_a_boundary_in_the_same_minute() {
    for (window, waiting_boundary, stage) in [
        (
            "opens = 10, closes = 12, nominal = 10",
            "anchor-crossing-open",
            0,
        ),
        (
            "opens = 9, closes = 10, nominal = 9",
            "anchor-crossing-close",
            1,
        ),
    ] {
        let scenario = same_minute_scenario(window, "{ kind = 'OfferChoice', choice = 'note' }");
        let mut session = scenario.new_session(0).expect("start same-minute session");
        let mut script = Script::new(&scenario).expect("assemble earlier outcome rules");
        session
            .apply(Intent::AdvanceTo(Minute(14)), &mut script)
            .expect("pause at earlier expiry choice");
        let checkpoint = session.checkpoint();
        assert_eq!(checkpoint.snapshot.minute, Minute(10));
        assert_eq!(checkpoint.pending[0].event.as_str(), waiting_boundary);
        assert_eq!(
            checkpoint
                .snapshot
                .facts
                .get(&Id::new("anchor-crossing-state").expect("declared anchor fact")),
            Some(&Fact::Integer(stage)),
        );
        let Phase::AwaitingChoice {
            ref choice,
            instance,
            ..
        } = checkpoint.snapshot.phase
        else {
            panic!("earlier outcome should offer an ordinary choice");
        };
        assert_eq!(choice.as_str(), "note");
        let mut restored = scenario
            .restore_session(checkpoint.clone())
            .expect("restore with the same-minute boundary still queued");
        assert_eq!(restored.checkpoint(), checkpoint);
        let mut wrong_source = checkpoint;
        wrong_source
            .choice_origin
            .as_mut()
            .expect("ordinary choice origin")
            .source = Some(Id::new(waiting_boundary).expect("declared anchor boundary"));
        assert_invalid_checkpoint(
            &scenario,
            wrong_source,
            "invalid anchor choice origin or state",
        );

        restored
            .apply(
                Intent::Choose {
                    instance,
                    option: Id::new("stay").expect("declared option"),
                },
                &mut script,
            )
            .expect("answer the ordinary outcome choice");
        let resumed = restored.checkpoint();
        assert_eq!(resumed.snapshot.phase, Phase::Running);
        assert_eq!(resumed.pending[0].event.as_str(), waiting_boundary);
        let mut restored = scenario
            .restore_session(resumed)
            .expect("restore after the ordinary choice");
        restored
            .apply(Intent::AdvanceTo(Minute(10)), &mut script)
            .expect("process the remaining same-minute events");
        let completed = restored.checkpoint();
        let advanced_stage = if stage == 0 { 1 } else { 3 };
        assert_eq!(
            completed
                .snapshot
                .facts
                .get(&Id::new("anchor-crossing-state").expect("declared anchor fact")),
            Some(&Fact::Integer(advanced_stage)),
        );
        assert_eq!(
            scenario
                .restore_session(completed.clone())
                .expect("restore after the boundary")
                .checkpoint(),
            completed,
        );
    }
}

#[test]
fn ending_can_leave_a_boundary_queued_in_the_same_minute() {
    let scenario = same_minute_scenario(
        "opens = 10, closes = 12, nominal = 10",
        "{ kind = 'EndSession', key = 'ending.preamble' }",
    );
    let mut session = scenario.new_session(0).expect("start same-minute session");
    let mut script = Script::new(&scenario).expect("assemble earlier outcome rules");
    session
        .apply(Intent::AdvanceToStoryPoint, &mut script)
        .expect("end at the earlier expiry callback");
    let checkpoint = session.checkpoint();
    assert_eq!(checkpoint.snapshot.minute, Minute(10));
    assert_eq!(
        checkpoint.snapshot.phase,
        Phase::Ended {
            key: "ending.preamble".into()
        }
    );
    assert_eq!(checkpoint.pending[0].event.as_str(), "anchor-crossing-open");
    assert_eq!(
        scenario
            .restore_session(checkpoint.clone())
            .expect("restore the ending")
            .checkpoint(),
        checkpoint,
    );
}

#[test]
fn a_story_budget_can_leave_an_opening_queued_at_the_current_minute() {
    let mut anchors = String::new();
    let mut events = String::new();
    let mut choices = String::from("[choices]\n");
    let mut labels = String::new();
    for index in 0..MAX_EVENTS_PER_INTENT.div_ceil(2) {
        let anchor = PREAMBLE
            .replace("id = \"preamble\"", &format!("id = \"preamble-{index}\""))
            .replace("prompt", &format!("prompt-{index}"))
            .replace("-early", &format!("-early-{index}"));
        anchors.push_str(&anchor);
        write!(
            events,
            ", \"arrive-early-{index}\", \"stand-in-early-{index}\""
        )
        .expect("write event IDs");
        writeln!(choices, "prompt-{index} = [\"stay\"]").expect("write choices");
        writeln!(labels, "\"choice.prompt-{index}\" = \"询问\"").expect("write choice labels");
    }
    anchors.push_str(ANCHORS);
    let world = world()
        .replace("\"stand-in\"]", &format!("\"stand-in\"{events}]"))
        .replace("[choices]\n", &choices);
    let scenario =
        checkpoint_scenario(&anchors, &world, &labels, "return function() return {} end");
    let mut session = scenario.new_session(0).expect("start story session");
    let mut script = Script::new(&scenario).expect("assemble silent rules");
    session
        .apply(Intent::AdvanceToStoryPoint, &mut script)
        .expect("commit up to the story event budget");
    let checkpoint = session.checkpoint();
    assert_eq!(checkpoint.snapshot.minute, Minute(10));
    assert_eq!(checkpoint.snapshot.phase, Phase::Running);
    assert!(
        checkpoint
            .pending
            .iter()
            .any(|entry| entry.event.as_str() == "anchor-crossing-open")
    );
    let mut restored = scenario
        .restore_session(checkpoint)
        .expect("restore partial story advance");
    restored
        .apply(Intent::AdvanceToStoryPoint, &mut script)
        .expect("continue to the remaining offer");
    assert!(
        matches!(&restored.snapshot().phase, Phase::AwaitingChoice { choice, .. } if choice.as_str() == "reply")
    );
}

#[test]
fn an_invalid_anchor_with_an_end_policy_restores_its_authored_ending() {
    let anchors = ANCHORS.replace("minimum = 0", "minimum = 1").replace(
        "{ policy = \"system\", outcome = \"replacement\" }",
        "{ policy = \"end\", key = \"ending.invalid\" }",
    );
    let scenario = checkpoint_scenario(
        &anchors,
        &world(),
        "\"ending.invalid\" = \"前提失效\"",
        "return function() return {} end",
    );
    let mut session = scenario
        .new_session(0)
        .expect("start invalid anchor session");
    let mut script = Script::new(&scenario).expect("assemble rules");
    session
        .apply(Intent::AdvanceTo(Minute(10)), &mut script)
        .expect("finish at the invalid opening");
    let checkpoint = session.checkpoint();
    assert_eq!(
        checkpoint.snapshot.phase,
        Phase::Ended {
            key: "ending.invalid".into()
        }
    );
    assert_eq!(
        scenario
            .restore_session(checkpoint.clone())
            .expect("restore the invalid ending")
            .checkpoint(),
        checkpoint,
    );
    let mut missing_ending = checkpoint;
    missing_ending.snapshot.phase = Phase::Running;
    assert_invalid_checkpoint(&scenario, missing_ending, "invalid anchor ending");
}
