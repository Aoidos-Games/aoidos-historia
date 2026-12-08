//! 通过实际目录与 VM 验证事件顺序、脚本命令和提交边界。

use std::error::Error;
use std::path::{Path, PathBuf};
use std::{env, fs, io};

use historia_core::{
    ApplyError, Context, DomainError, Event, Fact, Id, Intent, Minute, Phase, RuleEvaluation,
    Rules, Session, Snapshot,
};
use historia_luau::{
    PackageError, RunReport, RunStop, Script, ScriptError, load, load_scene, measure_coverage,
    run_scenario,
};

const SCENARIO: &str = "scenarios/verification";
const ROLLBACK: &str = "tests/luau/fixtures/positive/packages/rollback";
const INCOMPATIBLE: &str = "tests/luau/fixtures/negative/packages/incompatible";
const LEGACY_FLAT: &str = "tests/luau/fixtures/negative/packages/legacy-flat-schema-1";

struct Recorded {
    script: Script,
    events: Vec<Event>,
}

impl Rules for Recorded {
    type Error = ScriptError;

    fn is_story_event(&self, event: &Event) -> bool {
        self.script.is_story_event(event)
    }

    fn evaluate(&mut self, event: &Event, context: Context<'_>) -> RuleEvaluation<Self::Error> {
        self.events.push(event.clone());
        self.script.evaluate(event, context)
    }
}

fn repository() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

fn letter() -> Result<historia_luau::Scenario, Box<dyn Error>> {
    Ok(load_scene(
        &repository().join(SCENARIO),
        Some(&Id::new("letter")?),
    )?)
}

fn play(option: &str) -> Result<(Snapshot, Vec<Event>), Box<dyn Error>> {
    let scenario = load(&repository().join(SCENARIO))?;
    let mut rules = Recorded {
        script: Script::new(&scenario)?,
        events: Vec::new(),
    };
    let mut session = Session::new(scenario.world)?;
    session.apply(Intent::AdvanceTo(Minute(10)), &mut rules)?;
    assert_eq!(session.snapshot().minute, Minute(5));
    let Phase::AwaitingChoice { instance, .. } = session.snapshot().phase else {
        return Err("渡口剧本应在第 5 分钟等待选择".into());
    };
    session.apply(
        Intent::Choose {
            instance,
            option: Id::new(option)?,
        },
        &mut rules,
    )?;
    session.apply(Intent::AdvanceTo(Minute(6)), &mut rules)?;
    Ok((session.snapshot().clone(), rules.events))
}

#[test]
fn directory_vms_trigger_deterministically_and_choice_changes_outcome() -> Result<(), Box<dyn Error>>
{
    let (stayed, events) = play("stay")?;
    assert_eq!(play("stay")?, (stayed.clone(), events.clone()));
    let (left, _) = play("leave")?;
    assert_eq!(
        stayed.phase,
        Phase::Ended {
            key: "ending.stay".into()
        }
    );
    assert_eq!(
        left.phase,
        Phase::Ended {
            key: "ending.leave".into()
        }
    );
    assert_eq!(stayed.relationships.get(&Id::new("host")?), Some(&1));
    assert_eq!(left.relationships.get(&Id::new("host")?), Some(&0));
    assert_eq!(
        events,
        [
            Event::ScheduledEvent {
                event: Id::new("arrival")?,
                minute: Minute(5),
                source: None
            },
            Event::ScheduledEvent {
                event: Id::new("conversation")?,
                minute: Minute(5),
                source: Some(Id::new("arrival")?)
            },
            Event::ChoiceMade {
                event: Id::new("conversation")?,
                minute: Minute(5),
                source: Some(Id::new("arrival")?),
                choice: Id::new("reply")?,
                option: Id::new("stay")?
            },
            Event::ScheduledEvent {
                event: Id::new("closing")?,
                minute: Minute(6),
                source: Some(Id::new("conversation")?)
            },
        ]
    );
    Ok(())
}

#[test]
fn an_invalid_later_callback_rolls_back_facts_timeline_and_queue() -> Result<(), Box<dyn Error>> {
    let scenario = load(&repository().join(ROLLBACK))?;
    let mut rules = Recorded {
        script: Script::new(&scenario)?,
        events: Vec::new(),
    };
    let mut session = Session::new(scenario.world)?;
    let before = session.snapshot().clone();

    let result = session.apply(Intent::AdvanceTo(Minute(4)), &mut rules);
    assert!(result.is_err_and(|error| error.to_string().contains("undeclared")));
    assert_eq!(rules.events.len(), 2);
    assert_eq!(session.snapshot(), &before);
    assert_eq!(session.next_event_minute(), Some(Minute(3)));

    session.apply(Intent::AdvanceTo(Minute(3)), &mut rules)?;
    assert_eq!(rules.events[2..], rules.events[..1]);
    assert_eq!(
        session.snapshot().facts.get(&Id::new("arrived")?),
        Some(&Fact::Bool(true))
    );
    assert_eq!(session.snapshot().timeline.len(), 1);
    assert_eq!(session.next_event_minute(), Some(Minute(4)));
    Ok(())
}

#[test]
fn an_incompatible_package_reports_its_manifest() {
    assert!(matches!(
        load(&repository().join(INCOMPATIBLE)),
        Err(PackageError::Version { field: "schema_version", found: 99, path, .. })
            if path.ends_with("incompatible/scenario.toml")
    ));
}

#[test]
fn a_legacy_flat_schema_1_package_reports_migration_guidance() {
    let Err(error) = load(&repository().join(LEGACY_FLAT)) else {
        panic!("legacy flat schema_version = 1 package must be rejected");
    };
    assert!(matches!(
        &error,
        PackageError::Version {
            field: "schema_version",
            found: 1,
            supported: 2,
            path,
        } if path.ends_with("legacy-flat-schema-1/scenario.toml")
    ));
    let message = error.to_string();
    assert!(
        message.contains("schema_version = 2") && message.contains("scenes/<id>/"),
        "expected migration guidance in error message, got: {message}"
    );
}

#[test]
fn embedded_product_paths_meet_the_line_baseline() -> Result<(), Box<dyn Error>> {
    let scenario = load(&repository().join(SCENARIO))?;
    let mut lines = measure_coverage(&scenario, &["stay"])?;
    assert!(lines.values().any(|&hits| hits == 0));
    for (line, hits) in measure_coverage(&scenario, &["leave"])? {
        *lines.entry(line).or_default() += hits;
    }
    assert!(!lines.is_empty());
    assert!(lines.values().filter(|&&hits| hits > 0).count() * 100 >= lines.len() * 85);
    Ok(())
}

fn event_order<'a>(report: &'a RunReport<'_>) -> Vec<(&'a str, u32, Option<&'a str>)> {
    report
        .events
        .iter()
        .map(|event| (event.event.as_str(), event.minute, event.source.as_deref()))
        .collect()
}

fn timeline_order<'a>(report: &'a RunReport<'_>) -> Vec<(u32, &'a str)> {
    report
        .timeline
        .iter()
        .map(|moment| (moment.minute, moment.key.as_str()))
        .collect()
}

#[test]
fn town_letter_keeps_fixed_events_and_branches_on_choice_and_seed() -> Result<(), Box<dyn Error>> {
    let scenario = letter()?;
    let deliver = run_scenario(&scenario, 0, &["deliver"]);
    let replay = run_scenario(&scenario, 0, &["deliver"]);
    let no_tip = run_scenario(&scenario, 1, &["deliver"]);
    let delegate = run_scenario(&scenario, 0, &["ask-neighbor"]);

    for (report, ending) in [
        (&deliver, "ending.ferry"),
        (&replay, "ending.ferry"),
        (&no_tip, "ending.ferry"),
        (&delegate, "ending.ford"),
    ] {
        assert_eq!(report.minute, Some(1080));
        assert_eq!(report.phase, Some("ended"));
        assert!(matches!(&report.stop, RunStop::Ended { key } if key == ending));
        assert!(report.events.iter().all(|event| event.committed));
        let choice = &report.events[1];
        assert_eq!(choice.choice.as_deref(), Some("delivery"));
        assert_eq!(choice.option.as_deref(), report.choices.first().copied());
    }

    assert_eq!(
        event_order(&deliver),
        [
            ("morning", 480, None),
            ("morning", 480, None),
            ("flood", 750, None),
            ("ferry_tip", 750, Some("flood")),
            ("ferry_departure", 960, None),
            ("evening", 1080, Some("ferry_departure")),
        ]
    );
    assert_eq!(event_order(&replay), event_order(&deliver));
    assert_eq!(timeline_order(&replay), timeline_order(&deliver));
    assert_eq!(
        event_order(&no_tip),
        event_order(&deliver)
            .into_iter()
            .filter(|(event, ..)| *event != "ferry_tip")
            .collect::<Vec<_>>()
    );
    assert_eq!(
        event_order(&delegate),
        [
            ("morning", 480, None),
            ("morning", 480, None),
            ("neighbor_offer", 480, Some("morning")),
            ("flood", 750, None),
            ("ferry_departure", 960, None),
            ("evening", 1080, Some("ferry_departure")),
        ]
    );
    assert_eq!(
        timeline_order(&deliver),
        [
            (480, "event.morning"),
            (480, "event.deliver"),
            (750, "event.flood"),
            (750, "event.tip"),
            (960, "event.board"),
        ]
    );
    assert_eq!(
        timeline_order(&no_tip),
        [
            (480, "event.morning"),
            (480, "event.deliver"),
            (750, "event.flood"),
            (960, "event.board"),
        ]
    );
    assert_eq!(
        timeline_order(&delegate),
        [
            (480, "event.morning"),
            (480, "event.delegate"),
            (480, "event.ford"),
            (750, "event.flood"),
            (960, "event.watch"),
        ]
    );
    Ok(())
}

#[test]
fn town_letter_restores_the_pending_choice_and_remaining_trace() -> Result<(), Box<dyn Error>> {
    let scenario = letter()?;
    for (seed, option) in [(0, "deliver"), (1, "deliver"), (0, "ask-neighbor")] {
        let mut original = scenario.new_session(seed)?;
        let mut script = Script::new(&scenario)?;
        original.apply(Intent::AdvanceTo(Minute(1080)), &mut script)?;
        assert_eq!(original.snapshot().minute, Minute(480));
        let Phase::AwaitingChoice {
            instance,
            choice,
            options,
        } = &original.snapshot().phase
        else {
            return Err("《小镇来信》应在第 480 分钟等待送信选择".into());
        };
        assert_eq!(choice.as_str(), "delivery");
        assert_eq!(options, &[Id::new("ask-neighbor")?, Id::new("deliver")?]);
        let choose = Intent::Choose {
            instance: *instance,
            option: Id::new(option)?,
        };
        let checkpoint = original.checkpoint();
        let mut restored = Session::restore(
            scenario.world.clone(),
            scenario.triggers.clone(),
            checkpoint.clone(),
        )?;
        assert_eq!(restored.checkpoint(), checkpoint);

        let mut restored_script = Script::new(&scenario)?;
        let mut original_trace = Vec::new();
        let mut restored_trace = Vec::new();
        original.apply_traced(choose.clone(), &mut script, &mut original_trace)?;
        restored.apply_traced(choose.clone(), &mut restored_script, &mut restored_trace)?;

        let committed = restored.checkpoint();
        assert!(matches!(
            restored.apply(choose, &mut restored_script),
            Err(ApplyError::Domain(DomainError::ChooseUnavailable))
        ));
        assert_eq!(restored.checkpoint(), committed);

        let advance = Intent::AdvanceTo(Minute(1080));
        original.apply_traced(advance.clone(), &mut script, &mut original_trace)?;
        restored.apply_traced(advance, &mut restored_script, &mut restored_trace)?;
        assert_eq!(restored_trace, original_trace);
        assert_eq!(restored.checkpoint(), original.checkpoint());
        assert!(matches!(restored.snapshot().phase, Phase::Ended { .. }));
    }
    Ok(())
}

#[test]
fn failed_town_letter_run_preserves_replay_inputs_and_stop_state() -> Result<(), Box<dyn Error>> {
    let scenario = letter()?;
    for (choices, phase, minute, diagnostic) in [
        (&[][..], "awaiting_choice", 480, "缺少选择 delivery"),
        (
            &["unknown", "deliver"][..],
            "awaiting_choice",
            480,
            "undeclared option unknown",
        ),
        (
            &["deliver", "ask-neighbor"][..],
            "ended",
            1080,
            "包含未消费选项 ask-neighbor",
        ),
    ] {
        let report = run_scenario(&scenario, 1, choices);
        assert_eq!(report.package, "verification");
        assert_eq!(report.scene, Some("letter"));
        assert_eq!(report.version, &scenario.version);
        assert_eq!(report.digest, scenario.content_digest());
        assert_eq!(report.seed, 1);
        assert_eq!(report.choices, choices);
        assert_eq!(report.phase, Some(phase));
        assert_eq!(report.minute, Some(minute));
        let RunStop::Failed {
            diagnostic: observed,
        } = &report.stop
        else {
            return Err("错误的选择序列应终止试跑".into());
        };
        assert!(observed.contains(diagnostic));
        let replay = run_scenario(&scenario, report.seed, report.choices);
        assert!(matches!(&replay.stop, RunStop::Failed { diagnostic } if diagnostic == observed));
        assert_eq!(replay.phase, report.phase);
        assert_eq!(event_order(&replay), event_order(&report));
        assert_eq!(timeline_order(&replay), timeline_order(&report));
    }
    Ok(())
}

struct TemporaryPackage(PathBuf);

impl TemporaryPackage {
    fn new() -> io::Result<Self> {
        let mut suffix = 0_u64;
        loop {
            let path =
                env::temp_dir().join(format!("historia scenario {} {suffix}", std::process::id()));
            match fs::create_dir(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => suffix += 1,
                Err(error) => return Err(error),
            }
        }
    }
}

fn copy_dir(source: &Path, destination: &Path) -> io::Result<()> {
    fs::create_dir_all(destination)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let target = destination.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

impl Drop for TemporaryPackage {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn town_letter_trigger_diagnostics_keep_rule_and_file_context() -> Result<(), Box<dyn Error>> {
    let source = repository().join(SCENARIO);
    let temporary = TemporaryPackage::new()?;
    let root = temporary.0.canonicalize()?;
    copy_dir(&source, &root)?;
    let manifest_path = root.join("scenario.toml");
    let world_path = root.join("scenes/letter/world.toml");
    let manifest = fs::read_to_string(&manifest_path)?;
    let world = fs::read_to_string(&world_path)?;

    fs::write(&world_path, world.replacen("weight = 2", "weight = 0", 1))?;
    assert!(matches!(
        load_scene(&root, Some(&Id::new("letter")?)),
        Err(PackageError::Domain { path, source: DomainError::InvalidWeightedEvent { pool, position: 1, error } })
            if path == world_path && pool.as_str() == "ferry-news" && matches!(*error, DomainError::ZeroEventWeight)
    ));

    fs::write(
        &world_path,
        world.replacen(
            "kind = \"relationship_at_least\", person = \"neighbor\", minimum = 1",
            "kind = \"fact_is\", fact = \"carried\", value = 1",
            1,
        ),
    )?;
    assert!(matches!(
        load_scene(&root, Some(&Id::new("letter")?)),
        Err(PackageError::Domain { path, source: DomainError::InvalidConditionalTrigger { trigger, error } })
            if path == world_path && trigger.as_str() == "neighbor-trust"
                && matches!(error.as_ref(), DomainError::FactTypeMismatch(fact) if fact.as_str() == "carried")
    ));

    fs::write(&world_path, world)?;
    fs::write(
        &manifest_path,
        manifest.replacen("api_version = 2", "api_version = 1", 1),
    )?;
    assert!(matches!(
        load_scene(&root, Some(&Id::new("letter")?)),
        Err(PackageError::Invalid { path, detail })
            if path == manifest_path && detail.contains("conditional and random events require api_version = 2")
    ));
    Ok(())
}
