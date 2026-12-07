//! 通过真实会话和剧本验证土伦的到场、分支、缺席及恢复。

use std::error::Error;
use std::path::{Path, PathBuf};
use std::{env, fs, io};

use historia_core::{Fact, Id, Intent, Minute, Phase, SessionCheckpoint, TraceStep};
use historia_luau::{RunStop, Scenario, Script, drive_scenario, load, run_scenario};

#[path = "fixtures/text_edit.rs"]
mod text_edit;
#[path = "fixtures/toulon_routes.rs"]
mod toulon_routes;

use toulon_routes::{ROUTES, SEED, ToulonRoute};

const CHAPTER_END: Minute = Minute(137_880);
const APPOINTMENT_TODAY: Minute = Minute(480);
const APPOINTMENT_TOMORROW: Minute = Minute(1920);
const AT_DECEMBER_DESK: Minute = Minute(131_760);
const REPLAY_SEED: u64 = 1793;

fn toulon_path() -> &'static Path {
    Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../scenarios/napoleon"
    ))
}

struct ExpectedRoute {
    command: &'static str,
    appointment: &'static str,
    council: &'static str,
    december: &'static str,
    port_retaken: bool,
    ending: &'static str,
    outcomes: [(u32, &'static str); 3],
    comparisons: [&'static str; 3],
}

fn expected_route(route: ToulonRoute) -> ExpectedRoute {
    let baseline = ExpectedRoute {
        command: "napoleon",
        appointment: "accept-command",
        council: "decision-backed",
        december: "recommendation-signed",
        port_retaken: true,
        ending: "ending.historical_course",
        outcomes: [
            (APPOINTMENT_TODAY.0, "event.appointment_accepted"),
            (101_700, "event.decision_backed"),
            (AT_DECEMBER_DESK.0, "event.recommendation_signed"),
        ],
        comparisons: [
            "comparison.command_accepted",
            "comparison.council_backed",
            "comparison.port_retaken",
        ],
    };
    let refused = ExpectedRoute {
        command: "duty-officer",
        appointment: "decline-command",
        council: "council-delegated",
        december: "december-delegated",
        port_retaken: true,
        ending: "ending.other_post",
        outcomes: [
            (APPOINTMENT_TODAY.0, "event.appointment_declined"),
            (99_360, "event.council_delegated"),
            (131_520, "event.december_delegated"),
        ],
        comparisons: [
            "comparison.command_declined",
            "comparison.council_delegated",
            "comparison.port_delegated",
        ],
    };
    let adjourned_and_signed = ExpectedRoute {
        council: "decision-adjourned",
        port_retaken: false,
        ending: "ending.adjournment",
        outcomes: [
            baseline.outcomes[0],
            (101_700, "event.decision_adjourned"),
            baseline.outcomes[2],
        ],
        comparisons: [
            baseline.comparisons[0],
            "comparison.council_adjourned",
            "comparison.port_delayed_signed",
        ],
        ..baseline
    };
    match route {
        ToulonRoute::AdjournedAndMissed => ExpectedRoute {
            december: "december-missed",
            outcomes: [
                adjourned_and_signed.outcomes[0],
                adjourned_and_signed.outcomes[1],
                (132_480, "event.december_missed"),
            ],
            comparisons: [
                adjourned_and_signed.comparisons[0],
                adjourned_and_signed.comparisons[1],
                "comparison.port_delayed_missed",
            ],
            ..adjourned_and_signed
        },
        ToulonRoute::RequestedTalks => ExpectedRoute {
            december: "talks-requested",
            port_retaken: false,
            ending: "ending.truce",
            outcomes: [
                baseline.outcomes[0],
                baseline.outcomes[1],
                (AT_DECEMBER_DESK.0, "event.talks_requested"),
            ],
            comparisons: [
                baseline.comparisons[0],
                baseline.comparisons[1],
                "comparison.port_truce",
            ],
            ..baseline
        },
        ToulonRoute::MissedAppointment => ExpectedRoute {
            appointment: "appointment-missed",
            outcomes: [
                (4320, "event.appointment_missed"),
                refused.outcomes[1],
                refused.outcomes[2],
            ],
            comparisons: [
                "comparison.command_missed",
                refused.comparisons[1],
                refused.comparisons[2],
            ],
            ..refused
        },
        ToulonRoute::MissedDecember => ExpectedRoute {
            december: "december-missed",
            ending: "ending.other_signature",
            outcomes: [
                baseline.outcomes[0],
                baseline.outcomes[1],
                (132_480, "event.december_missed"),
            ],
            comparisons: [
                baseline.comparisons[0],
                baseline.comparisons[1],
                "comparison.port_missed",
            ],
            ..baseline
        },
        ToulonRoute::MissedCouncil => ExpectedRoute {
            council: "council-missed",
            ending: "ending.missed_council",
            outcomes: [
                baseline.outcomes[0],
                (102_240, "event.council_missed"),
                baseline.outcomes[2],
            ],
            comparisons: [
                baseline.comparisons[0],
                "comparison.council_missed",
                baseline.comparisons[2],
            ],
            ..baseline
        },
        ToulonRoute::NextMorning => ExpectedRoute {
            outcomes: [
                (APPOINTMENT_TOMORROW.0, "event.appointment_accepted"),
                baseline.outcomes[1],
                baseline.outcomes[2],
            ],
            ..baseline
        },
        ToulonRoute::HistoricalCourse => baseline,
        ToulonRoute::DeclinedAppointment => refused,
        ToulonRoute::AdjournedAndSigned => adjourned_and_signed,
    }
}

#[test]
fn toulon_routes_commit_distinct_outcomes() -> Result<(), Box<dyn Error>> {
    let scenario = load(toulon_path())?;
    for route in ROUTES {
        let expected = expected_route(route);
        let mut session = scenario.new_session(SEED)?;
        let stop = drive_scenario(&mut session, &mut Script::new(&scenario)?, route.choices())?;
        assert!(
            matches!(&stop, RunStop::Ended { key } if key == expected.ending),
            "{route:?} / {stop:?}"
        );
        let snapshot = session.snapshot();
        assert_eq!(snapshot.minute, CHAPTER_END, "{route:?}");
        for (fact, value) in [
            ("artillery_command", expected.command),
            ("appointment_outcome", expected.appointment),
            ("council_decision", expected.council),
            ("december_recommendation", expected.december),
        ] {
            assert_eq!(
                snapshot.facts.get(&Id::new(fact)?),
                Some(&Fact::Id(Id::new(value)?)),
                "{fact} / {route:?}"
            );
        }
        assert_eq!(
            snapshot.facts.get(&Id::new("port_in_republican_hands")?),
            Some(&Fact::Bool(expected.port_retaken)),
            "{route:?}"
        );

        let mut timeline = snapshot
            .timeline
            .iter()
            .map(|m| (m.minute.0, m.key.as_str()));
        for outcome in expected.outcomes {
            assert!(
                timeline.any(|moment| moment == outcome),
                "{outcome:?} / {route:?}"
            );
        }
        assert!(
            timeline.eq(expected.comparisons.map(|key| (CHAPTER_END.0, key))),
            "{route:?}"
        );
    }
    Ok(())
}

#[test]
fn toulon_only_offers_anchor_choices_after_the_player_arrives() -> Result<(), Box<dyn Error>> {
    let scenario = load(toulon_path())?;
    for (route, appointment) in [
        (ToulonRoute::HistoricalCourse, APPOINTMENT_TODAY),
        (ToulonRoute::NextMorning, APPOINTMENT_TOMORROW),
    ] {
        let report = run_scenario(&scenario, SEED, route.choices());
        assert!(matches!(report.stop, RunStop::Ended { .. }), "{report:?}");
        for (desk, offer, arrival) in [
            ("appointment-desk", "offer-appointment", appointment.0),
            ("council-door", "offer-council", 101_700),
            ("december-desk", "offer-december", AT_DECEMBER_DESK.0),
        ] {
            let Some(source) = report
                .events
                .iter()
                .find(|event| event.event == offer && event.choice.is_none())
            else {
                return Err(format!("到场应触发锚点选项 {offer}").into());
            };
            assert_eq!(source.minute, arrival, "{offer} / {route:?}");
            assert_eq!(source.source.as_deref(), Some(desk), "{offer}");
            assert!(source.committed, "{offer}");
        }
    }
    for (route, offer) in [
        (ToulonRoute::MissedAppointment, "offer-appointment"),
        (ToulonRoute::MissedCouncil, "offer-council"),
        (ToulonRoute::MissedDecember, "offer-december"),
    ] {
        let report = run_scenario(&scenario, SEED, route.choices());
        assert!(matches!(report.stop, RunStop::Ended { .. }), "{report:?}");
        assert!(
            report.events.iter().all(|event| event.event != offer),
            "{offer}"
        );
    }
    Ok(())
}

#[test]
fn toulon_attendance_follows_the_authored_anchor_prerequisites() -> Result<(), Box<dyn Error>> {
    let scratch = ScratchToulon::new()?;
    scratch.allow_attendance("window = { opens = 99360, closes = 102240, nominal = 101700 }")?;
    scratch.allow_attendance("window = { opens = 131520, closes = 132480, nominal = 131760 }")?;
    let scenario = load(&scratch.0)?;
    let report = run_scenario(
        &scenario,
        SEED,
        &[
            "report-in",
            "decline-post",
            "enter-council",
            "back-decision",
            "go-to-office",
            "sign-recommendation",
        ],
    );
    assert!(
        matches!(&report.stop, RunStop::Ended { key } if key == "ending.historical_course"),
        "{report:?}"
    );
    for (minute, key) in [
        (APPOINTMENT_TODAY.0, "event.appointment_declined"),
        (101_700, "event.council_door"),
        (101_700, "event.decision_backed"),
        (AT_DECEMBER_DESK.0, "event.december_desk"),
        (AT_DECEMBER_DESK.0, "event.recommendation_signed"),
        (CHAPTER_END.0, "comparison.command_declined"),
        (CHAPTER_END.0, "comparison.council_backed"),
        (CHAPTER_END.0, "comparison.port_retaken"),
    ] {
        assert!(
            report
                .timeline
                .iter()
                .any(|m| m.minute == minute && m.key == key),
            "第 {minute} 分钟缺少叙事记录 {key}"
        );
    }
    Ok(())
}

#[test]
fn toulon_recaps_an_adjournment_with_a_delegated_recommendation() -> Result<(), Box<dyn Error>> {
    let scratch = ScratchToulon::new()?;
    scratch.allow_attendance("window = { opens = 99360, closes = 102240, nominal = 101700 }")?;
    let scenario = load(&scratch.0)?;
    let report = run_scenario(
        &scenario,
        SEED,
        &[
            "report-in",
            "decline-post",
            "enter-council",
            "seek-adjournment",
        ],
    );
    assert!(
        matches!(&report.stop, RunStop::Ended { key } if key == "ending.adjournment"),
        "{report:?}"
    );
    assert!(
        report
            .timeline
            .iter()
            .any(|m| m.key == "event.december_delegated")
    );
    assert_eq!(
        report.timeline.last().map(|m| (m.minute, m.key.as_str())),
        Some((CHAPTER_END.0, "comparison.port_delayed_delegated")),
    );
    Ok(())
}

#[test]
fn toulon_does_not_prompt_for_attendance_at_the_closing_minute() -> Result<(), Box<dyn Error>> {
    let baseline = ToulonRoute::HistoricalCourse.choices();
    for (desk, nominal, closes, scene, missed, choices) in [
        (
            "appointment-desk",
            APPOINTMENT_TODAY.0,
            4320,
            "event.appointment_desk",
            "event.appointment_missed",
            &[][..],
        ),
        (
            "council-door",
            101_700,
            102_240,
            "event.council_door",
            "event.council_missed",
            &[
                "report-in",
                "accept-post",
                "go-to-office",
                "sign-recommendation",
            ][..],
        ),
        (
            "december-desk",
            AT_DECEMBER_DESK.0,
            132_480,
            "event.december_desk",
            "event.december_missed",
            &baseline[..4],
        ),
    ] {
        let scratch = ScratchToulon::new()?;
        scratch.replace(
            "world.toml",
            &format!("event = {desk:?}\nminute = {nominal}"),
            &format!("event = {desk:?}\nminute = {closes}"),
        )?;
        let scenario = load(&scratch.0)?;
        let report = run_scenario(&scenario, SEED, choices);
        assert!(
            matches!(report.stop, RunStop::Ended { .. }),
            "{desk} / {report:?}"
        );
        assert!(
            report
                .events
                .iter()
                .any(|step| step.event == desk && step.minute == closes && step.committed),
            "{desk} 应在第 {closes} 分钟运行"
        );
        assert!(
            report.timeline.iter().all(|m| m.key != scene),
            "{desk} / {scene}"
        );
        assert!(
            report
                .timeline
                .iter()
                .any(|m| m.minute == closes && m.key == missed),
            "{desk} / {missed}"
        );
    }
    Ok(())
}

fn replay(
    scenario: &Scenario,
    route: ToulonRoute,
    restore_in_december: bool,
) -> Result<(SessionCheckpoint, Vec<TraceStep>), Box<dyn Error>> {
    let mut session = scenario.new_session(REPLAY_SEED)?;
    let mut script = Script::new(scenario)?;
    let mut trace = Vec::new();
    for (expected_choice, option) in [
        "appointment-presence",
        "appointment",
        "council-presence",
        "council",
        "december-presence",
        "december",
    ]
    .into_iter()
    .zip(route.choices().iter().copied())
    {
        session.apply_traced(Intent::AdvanceTo(CHAPTER_END), &mut script, &mut trace)?;
        let Phase::AwaitingChoice {
            instance, choice, ..
        } = &session.snapshot().phase
        else {
            return Err(format!("土伦应等待选择 {expected_choice}").into());
        };
        assert_eq!(choice.as_str(), expected_choice);
        let choose = Intent::Choose {
            instance: *instance,
            option: Id::new(option)?,
        };
        if restore_in_december && expected_choice == "december" {
            assert_eq!(session.snapshot().minute, AT_DECEMBER_DESK);
            let checkpoint = session.checkpoint();
            session = scenario.restore_session(checkpoint.clone())?;
            assert_eq!(session.checkpoint(), checkpoint);
            script = Script::new(scenario)?;
        }
        session.apply_traced(choose, &mut script, &mut trace)?;
    }
    session.apply_traced(Intent::AdvanceTo(CHAPTER_END), &mut script, &mut trace)?;
    assert_eq!(
        session.snapshot().phase,
        Phase::Ended {
            key: "ending.historical_course".into()
        }
    );
    Ok((session.checkpoint(), trace))
}

#[test]
fn toulon_replays_deterministically_and_restores_an_open_window() -> Result<(), Box<dyn Error>> {
    let scenario = load(toulon_path())?;
    for route in [ToulonRoute::HistoricalCourse, ToulonRoute::NextMorning] {
        let uninterrupted = replay(&scenario, route, false)?;
        assert_eq!(replay(&scenario, route, false)?, uninterrupted);
        assert_eq!(replay(&scenario, route, true)?, uninterrupted);
    }
    Ok(())
}

struct ScratchToulon(PathBuf);

impl ScratchToulon {
    fn new() -> io::Result<Self> {
        let mut suffix = 0_u64;
        let package = loop {
            let path =
                env::temp_dir().join(format!("historia toulon {} {suffix}", std::process::id()));
            match fs::create_dir(&path) {
                Ok(()) => break Self(path),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => suffix += 1,
                Err(error) => return Err(error),
            }
        };
        copy_dir(toulon_path(), &package.0)?;
        Ok(package)
    }

    fn allow_attendance(&self, window: &str) -> io::Result<()> {
        self.replace(
            "anchors.toml",
            &format!("{window}\nrequires = [{{ kind = \"fact_is\", fact = \"artillery_command\", value = \"napoleon\" }}]"),
            window,
        )
    }

    fn replace(&self, file: &str, original: &str, replacement: &str) -> io::Result<()> {
        text_edit::replace_once(
            &self.0.join("scenes/toulon").join(file),
            original,
            replacement,
        )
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

impl Drop for ScratchToulon {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
