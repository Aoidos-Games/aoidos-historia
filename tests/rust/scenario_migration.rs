//! 通过实际目录与 VM 验证事件顺序、脚本命令和提交边界。

use std::error::Error;
use std::path::Path;

use historia_core::{
    Command, Context, Event, Fact, Id, Intent, Minute, Phase, Rules, Session, Snapshot,
};
use historia_luau::{PackageError, Script, ScriptError, load, measure_coverage};

const SCENARIO: &str = "scenarios/tea-at-the-ferry";
const ROLLBACK: &str = "tests/luau/fixtures/positive/packages/rollback";
const INCOMPATIBLE: &str = "tests/luau/fixtures/negative/packages/incompatible";

struct Recorded {
    script: Script,
    events: Vec<Event>,
}

impl Rules for Recorded {
    type Error = ScriptError;

    fn evaluate(
        &mut self,
        event: &Event,
        context: Context<'_>,
    ) -> Result<Vec<Command>, Self::Error> {
        self.events.push(event.clone());
        self.script.evaluate(event, context)
    }
}

fn repository() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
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
