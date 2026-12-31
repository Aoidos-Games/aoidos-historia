//! 通过正式会话入口试跑剧本与采集脚本覆盖率。

use std::collections::BTreeMap;
use std::error::Error;

use historia_core::{Event, Id, Intent, Phase, Session};
use serde::{Serialize, Serializer};

use crate::{Scenario, Script};

const MAX_STEPS: usize = 1_024;

/// 试跑终止原因，可区分结局、用完排程和输入或执行失败。
#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RunStop {
    Ended { key: String },
    Exhausted,
    Failed { diagnostic: String },
}

/// 一次无窗口试跑的输入、结果与可复验事件顺序。
#[derive(Debug, Serialize)]
pub struct RunReport<'a> {
    pub package: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scene: Option<&'a str>,
    pub version: &'a str,
    pub digest: &'a str,
    #[serde(serialize_with = "serialize_seed")]
    pub seed: u64,
    pub choices: &'a [&'a str],
    pub minute: Option<u32>,
    pub phase: Option<&'static str>,
    pub stop: RunStop,
    pub events: Vec<RunEvent>,
    pub timeline: Vec<RunMoment>,
}

/// 规则处理的事件及本次意图的提交状态，委派回调沿用触发事件的提交状态。
#[derive(Debug, Serialize)]
pub struct RunEvent {
    pub event: String,
    pub minute: u32,
    pub source: Option<String>,
    pub choice: Option<String>,
    pub option: Option<String>,
    pub committed: bool,
}

/// 已提交的叙事记录使用原始词条键。
#[derive(Debug, Serialize)]
pub struct RunMoment {
    pub minute: u32,
    pub key: String,
}

fn serialize_seed<S: Serializer>(seed: &u64, serializer: S) -> Result<S::Ok, S::Error> {
    // 十进制文本可无损传过使用双精度数字的 JSON 消费者。
    serializer.collect_str(seed)
}

/// 用给定的种子和选择试跑。失败时仍可取得完整的复验输入和诊断。
pub fn run_scenario<'a>(
    scenario: &'a Scenario,
    seed: u64,
    choices: &'a [&'a str],
) -> RunReport<'a> {
    let mut report = RunReport {
        package: scenario.id.as_str(),
        scene: Some(scenario.scene_id.as_str()),
        version: &scenario.version,
        digest: scenario.content_digest(),
        seed,
        choices,
        minute: None,
        phase: None,
        stop: RunStop::Exhausted,
        events: Vec::new(),
        timeline: Vec::new(),
    };
    let (mut session, mut script) = match scenario
        .new_session(seed)
        .map_err(|error| error.to_string())
        .and_then(|session| {
            Ok((
                session,
                Script::new(scenario).map_err(|error| error.to_string())?,
            ))
        }) {
        Ok(pair) => pair,
        Err(diagnostic) => {
            report.stop = RunStop::Failed { diagnostic };
            return report;
        }
    };
    report.stop = match drive(&mut session, &mut script, choices, Some(&mut report.events)) {
        Ok(stop) => stop,
        Err(error) => RunStop::Failed {
            diagnostic: error.to_string(),
        },
    };
    let snapshot = session.snapshot();
    report.minute = Some(snapshot.minute.0);
    report.phase = Some(match snapshot.phase {
        Phase::Running => "running",
        Phase::AwaitingChoice { .. } => "awaiting_choice",
        Phase::Ended { .. } => "ended",
    });
    report.timeline = snapshot
        .timeline
        .iter()
        .map(|moment| RunMoment {
            minute: moment.minute.0,
            key: moment.key.clone(),
        })
        .collect();
    report
}

/// 使用固定的默认种子，从新会话开始采集脚本覆盖率。
///
/// # Errors
/// 包构建、规则执行或选择序列不匹配时返回诊断。
pub fn measure_coverage(
    scenario: &Scenario,
    choices: &[&str],
) -> Result<BTreeMap<u32, u64>, Box<dyn Error>> {
    measure_coverage_with_seed(scenario, 0, choices)
}

/// 使用指定种子和选择顺序采集脚本覆盖率。
///
/// # Errors
/// 包构建、规则执行或选择序列不匹配时返回诊断。
pub fn measure_coverage_with_seed(
    scenario: &Scenario,
    seed: u64,
    choices: &[&str],
) -> Result<BTreeMap<u32, u64>, Box<dyn Error>> {
    let mut session = scenario.new_session(seed)?;
    let mut script = Script::with_coverage(scenario)?;
    drive(&mut session, &mut script, choices, None)?;
    Ok(script.coverage().clone())
}

/// 推进已经装配的会话，可单独测量事件处理而无需重复初始化 VM。
///
/// # Errors
/// 规则执行或选择序列不匹配时返回诊断。
pub fn drive_scenario(
    session: &mut Session,
    script: &mut Script,
    choices: &[&str],
) -> Result<RunStop, Box<dyn Error>> {
    drive(session, script, choices, None)
}

fn drive(
    session: &mut Session,
    script: &mut Script,
    choices: &[&str],
    mut events: Option<&mut Vec<RunEvent>>,
) -> Result<RunStop, Box<dyn Error>> {
    let mut remaining = choices.iter();
    for step in 0..=MAX_STEPS {
        let intent = match &session.snapshot().phase {
            Phase::Running => session.next_event_minute().map(Intent::AdvanceTo),
            Phase::AwaitingChoice {
                instance, choice, ..
            } => {
                let option = remaining
                    .next()
                    .ok_or_else(|| format!("缺少选择 {choice} 的选项"))?;
                Some(Intent::Choose {
                    instance: *instance,
                    option: Id::new(*option)?,
                })
            }
            Phase::Ended { .. } => None,
        };
        let Some(intent) = intent else {
            if let Some(unused) = remaining.next() {
                return Err(format!("包含未消费选项 {unused}").into());
            }
            return Ok(match &session.snapshot().phase {
                Phase::Ended { key } => RunStop::Ended { key: key.clone() },
                _ => RunStop::Exhausted,
            });
        };
        if step == MAX_STEPS {
            break;
        }
        if let Some(events) = events.as_deref_mut() {
            let mut trace = Vec::new();
            let result = session.apply_traced(intent, script, &mut trace);
            let committed = result.is_ok();
            events.extend(
                trace
                    .into_iter()
                    .map(|step| event_report(step.event, committed)),
            );
            result?;
        } else {
            session.apply(intent, script)?;
        }
    }
    Err(format!("试跑超过 {MAX_STEPS} 步").into())
}

fn event_report(event: Event, committed: bool) -> RunEvent {
    let (event, minute, source, choice, option) = match event {
        Event::ScheduledEvent {
            event,
            minute,
            source,
        } => (event, minute, source, None, None),
        Event::ChoiceMade {
            event,
            minute,
            source,
            choice,
            option,
        } => (event, minute, source, Some(choice), Some(option)),
    };
    RunEvent {
        event: event.to_string(),
        minute: minute.0,
        source: source.map(|value| value.to_string()),
        choice: choice.map(|value| value.to_string()),
        option: option.map(|value| value.to_string()),
        committed,
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used, clippy::unwrap_used)]

    use std::fs;
    use std::path::Path;

    use super::*;
    use crate::load;
    use yuki_platform::staging::Staging;

    fn write_test_package(root: &Path, entry_source: &str) -> Scenario {
        let scene = root.join("scenes/main");
        fs::create_dir_all(scene.join("locales")).expect("create locales");
        fs::write(
            root.join("scenario.toml"),
            r#"
id = "verify-sample"
version = "0.1.0"
schema_version = 2
api_version = 2
default_locale = "zh-Hans"
title_key = "scene.title"
default_scene = "main"

[[scenes]]
id = "main"
title_key = "scene.title"
entry = "scenes/main/main.luau"
"#,
        )
        .expect("write manifest");
        fs::write(
            scene.join("world.toml"),
            r#"
protagonist = "player"
people = ["player"]
events = ["opening", "loop"]

[choices]
reply = ["stay"]

[[schedule]]
event = "opening"
minute = 0
"#,
        )
        .expect("write world");
        fs::write(
            scene.join("locales/zh-Hans.toml"),
            r#"
[messages]
"scene.title" = "试跑示例"
"event.opening" = "开场"
"choice.reply" = "怎么选？"
"option.stay" = "留下"
"ending.done" = "结束"
"#,
        )
        .expect("write catalog");
        fs::write(scene.join("main.luau"), entry_source).expect("write entry");
        load(root).expect("load test scenario")
    }

    #[test]
    fn run_scenario_stops_with_exhausted_when_schedule_finishes_without_ending() {
        let scratch =
            Staging::create(&std::env::temp_dir(), "historia verify").expect("create scratch");
        let scenario = write_test_package(
            scratch.path(),
            r#"
return function()
    return { { kind = "RecordMoment", key = "event.opening" } }
end
"#,
        );

        let report = run_scenario(&scenario, 42, &[]);
        assert!(matches!(report.stop, RunStop::Exhausted));
        assert_eq!(report.phase, Some("running"));
        assert_eq!(report.minute, Some(0));
        assert_eq!(report.events.len(), 1);
        assert!(report.events[0].committed);
        assert_eq!(report.timeline.len(), 1);
        assert_eq!(report.timeline[0].key, "event.opening");
    }

    #[test]
    fn cyclic_schedule_triggers_max_steps_failure_in_run_and_drive() {
        let scratch =
            Staging::create(&std::env::temp_dir(), "historia verify").expect("create scratch");
        let scenario = write_test_package(
            scratch.path(),
            r#"
return function(event)
    return { { kind = "ScheduleEvent", event = "loop", minute = event.minute + 1 } }
end
"#,
        );

        let report = run_scenario(&scenario, 0, &[]);
        assert!(
            matches!(&report.stop, RunStop::Failed { diagnostic } if diagnostic.contains(&MAX_STEPS.to_string())),
            "{:?}",
            report.stop
        );

        let mut session = scenario.new_session(0).expect("create session");
        let mut script = Script::new(&scenario).expect("compile script");
        let error = drive_scenario(&mut session, &mut script, &[])
            .expect_err("cyclic schedule should exceed MAX_STEPS");
        assert!(
            error.to_string().contains(&MAX_STEPS.to_string()),
            "{error}"
        );
    }

    #[test]
    fn run_scenario_reports_failed_when_script_initialization_fails() {
        let scratch =
            Staging::create(&std::env::temp_dir(), "historia verify").expect("create scratch");
        let scenario = write_test_package(scratch.path(), "return false\n");

        let report = run_scenario(&scenario, 7, &[]);
        assert!(
            matches!(&report.stop, RunStop::Failed { diagnostic } if diagnostic.contains("入口加载失败")),
            "{:?}",
            report.stop
        );
        assert_eq!(report.minute, None);
        assert_eq!(report.phase, None);
        assert!(report.events.is_empty());
        assert!(report.timeline.is_empty());
    }

    #[test]
    fn drive_scenario_reaches_ending_and_rejects_mismatched_choices() {
        let scratch =
            Staging::create(&std::env::temp_dir(), "historia verify").expect("create scratch");
        let scenario = write_test_package(
            scratch.path(),
            r#"
return function(event)
    if event.kind == "ChoiceMade" then
        return { { kind = "EndSession", key = "ending.done" } }
    end
    return { { kind = "OfferChoice", choice = "reply" } }
end
"#,
        );

        let mut session = scenario.new_session(0).expect("create session");
        let mut script = Script::new(&scenario).expect("compile script");
        let stop = drive_scenario(&mut session, &mut script, &["stay"]).expect("reach ending");
        assert!(matches!(stop, RunStop::Ended { key } if key == "ending.done"));

        let mut session = scenario.new_session(0).expect("create session");
        let mut script = Script::new(&scenario).expect("compile script");
        let missing =
            drive_scenario(&mut session, &mut script, &[]).expect_err("missing choice should fail");
        assert!(missing.to_string().contains("缺少选择 reply"), "{missing}");

        let mut session = scenario.new_session(0).expect("create session");
        let mut script = Script::new(&scenario).expect("compile script");
        let extra = drive_scenario(&mut session, &mut script, &["stay", "extra"])
            .expect_err("extra choice should fail");
        assert!(
            extra.to_string().contains("包含未消费选项 extra"),
            "{extra}"
        );
    }
}
