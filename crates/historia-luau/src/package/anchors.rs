//! 校验锚点声明并生成初始状态和窗口边界排程。

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use historia_core::{Id, Minute, Schedule, TriggerRules, World};
use serde::Deserialize;

use crate::anchors::{Anchor, AnchorProgram, InvalidPolicy};

use super::world::{ConditionData, decode_conditions};
use super::{PackageError, PackageFiles, invalid, parse_id};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AnchorFile {
    #[serde(default)]
    anchor: Vec<AnchorData>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AnchorData {
    id: String,
    title_key: String,
    choice: String,
    offer_event: String,
    window: WindowData,
    #[serde(default)]
    requires: Vec<ConditionData>,
    on_expire: FallbackData,
    on_invalid: InvalidData,
    evidence: Vec<EvidenceData>,
    outcomes: Vec<OutcomeData>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WindowData {
    opens: u32,
    closes: u32,
    nominal: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FallbackData {
    outcome: String,
}

#[derive(Deserialize)]
#[serde(tag = "policy", rename_all = "snake_case", deny_unknown_fields)]
enum InvalidData {
    System { outcome: String },
    End { key: String },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OutcomeData {
    id: String,
    event: String,
    option: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EvidenceData {
    #[serde(default)]
    fiction: bool,
    claim: Option<String>,
    source: Option<String>,
    status: Option<EvidenceStatus>,
    note: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum EvidenceStatus {
    Verified,
    Disputed,
    Pending,
}

pub(super) fn load(
    files: &mut PackageFiles<'_>,
    anchors_file: &Path,
    world: &mut World,
    triggers: &TriggerRules,
    api_version: u32,
) -> Result<AnchorProgram, PackageError> {
    let path = files.root.join(anchors_file);
    let data: AnchorFile = files.toml(anchors_file)?;
    let authored = world
        .people
        .iter()
        .chain(world.events.iter())
        .chain(world.facts.keys())
        .chain(world.choices.keys())
        .chain(world.choices.values().flatten())
        .collect::<BTreeSet<_>>();
    let mut ids = BTreeSet::new();
    let mut program = AnchorProgram::default();
    let mut initial_facts = BTreeMap::new();
    let mut boundaries = Vec::new();
    for data in data.anchor {
        let id = parse_id(&path, "anchor.id", data.id.clone())?;
        let field = format!("anchor.{id}");
        if !ids.insert(id) {
            return Err(invalid(&path, format_args!("{field}: duplicate anchor ID")));
        }
        let (anchor, callbacks) = data.compile(&path, &field, world, api_version)?;
        for generated in [&anchor.fact, &anchor.open, &anchor.close] {
            if authored.contains(generated) {
                return Err(invalid(
                    &path,
                    format_args!(
                        "{field}: generated ID {generated} collides with world declaration"
                    ),
                ));
            }
        }
        initial_facts.insert(anchor.fact.clone(), anchor.waiting_fact());
        boundaries.extend([
            Schedule {
                event: anchor.open.clone(),
                minute: anchor.window.start,
            },
            Schedule {
                event: anchor.close.clone(),
                minute: anchor.window.end,
            },
        ]);
        program
            .add(anchor, callbacks)
            .map_err(|detail| invalid(&path, format_args!("{field}: {detail}")))?;
    }

    let scheduled = world
        .schedule
        .iter()
        .map(|entry| &entry.event)
        .chain(triggers.conditional.iter().map(|entry| &entry.event))
        .chain(
            triggers
                .pools
                .values()
                .flatten()
                .filter_map(|entry| entry.event.as_ref()),
        );
    for event in scheduled {
        if program.is_outcome(event) {
            return Err(invalid(
                &path,
                format_args!("outcome event {event} is already scheduled by world data"),
            ));
        }
    }
    world
        .events
        .extend(boundaries.iter().map(|entry| entry.event.clone()));
    world.facts.extend(initial_facts);
    // 静态窗口事件先取得插入序号，同一分钟的作者事件随后执行。
    world.schedule.splice(..0, boundaries);
    Ok(program)
}

impl AnchorData {
    fn compile(
        self,
        path: &Path,
        field: &str,
        world: &World,
        api_version: u32,
    ) -> Result<(Anchor, Vec<Id>), PackageError> {
        let fail = |detail| invalid(path, format_args!("{field}: {detail}"));
        if !world.messages.contains(&self.title_key) {
            return Err(fail(format!("unknown title_key {:?}", self.title_key)));
        }
        let window = Minute(self.window.opens)..Minute(self.window.closes);
        if !window.contains(&Minute(self.window.nominal)) {
            return Err(fail(
                "window must satisfy opens < closes and opens <= nominal < closes".to_owned(),
            ));
        }
        validate_evidence(path, field, &self.evidence)?;

        let choice = parse_id(path, format_args!("{field}.choice"), self.choice)?;
        let declared_options = world
            .choices
            .get(&choice)
            .ok_or_else(|| fail(format!("unknown choice {choice}")))?;
        let offer = declared_event(path, field, "offer_event", self.offer_event, world)?;
        let requires = decode_conditions(
            self.requires,
            path,
            &format!("{field}.requires"),
            api_version,
        )?;
        for (index, condition) in requires.iter().enumerate() {
            condition
                .validate(world)
                .map_err(|source| fail(format!("requires[{index}]: {source}")))?;
        }

        if self.outcomes.is_empty() {
            return Err(fail("outcomes must contain at least one entry".to_owned()));
        }
        let mut outcomes = BTreeMap::new();
        let mut options = BTreeMap::new();
        for outcome in self.outcomes {
            let id = parse_id(path, format_args!("{field}.outcomes.id"), outcome.id)?;
            let event = declared_event(path, field, "outcomes.event", outcome.event, world)?;
            if let Some(option) = outcome.option {
                let option = parse_id(path, format_args!("{field}.outcomes.option"), option)?;
                if !declared_options.contains(&option) {
                    return Err(fail(format!("unknown option {option} for choice {choice}")));
                }
                if options.insert(option.clone(), event.clone()).is_some() {
                    return Err(fail(format!("duplicate outcome option {option}")));
                }
            }
            if outcomes.insert(id.clone(), event).is_some() {
                return Err(fail(format!("duplicate outcome ID {id}")));
            }
        }
        for option in declared_options {
            if !options.contains_key(option) {
                return Err(fail(format!(
                    "choice {choice} is missing an outcome for option {option}"
                )));
            }
        }

        let outcome_event = |name, value: String| {
            let id = parse_id(path, format_args!("{field}.{name}.outcome"), value)?;
            outcomes
                .get(&id)
                .cloned()
                .ok_or_else(|| fail(format!("{name}: unknown outcome {id}")))
        };
        let on_expire = outcome_event("on_expire", self.on_expire.outcome)?;
        let on_invalid = match self.on_invalid {
            InvalidData::System { outcome } => {
                InvalidPolicy::System(outcome_event("on_invalid", outcome)?)
            }
            InvalidData::End { key } => {
                if !world.messages.contains(&key) {
                    return Err(fail(format!("on_invalid: unknown ending key {key:?}")));
                }
                InvalidPolicy::End(key)
            }
        };
        let anchor = Anchor {
            fact: parse_id(path, field, format!("anchor-{}-state", self.id))?,
            open: parse_id(path, field, format!("anchor-{}-open", self.id))?,
            close: parse_id(path, field, format!("anchor-{}-close", self.id))?,
            offer,
            choice,
            window,
            requires,
            options,
            on_expire,
            on_invalid,
        };
        Ok((anchor, outcomes.into_values().collect()))
    }
}

fn declared_event(
    path: &Path,
    field: &str,
    name: &str,
    value: String,
    world: &World,
) -> Result<Id, PackageError> {
    let event = parse_id(path, format_args!("{field}.{name}"), value)?;
    if !world.events.contains(&event) {
        return Err(invalid(
            path,
            format_args!("{field}.{name}: unknown event {event}"),
        ));
    }
    Ok(event)
}

fn validate_evidence(
    path: &Path,
    field: &str,
    evidence: &[EvidenceData],
) -> Result<(), PackageError> {
    if evidence.is_empty() {
        return Err(invalid(
            path,
            format_args!("{field}.evidence: at least one entry is required"),
        ));
    }
    for (index, entry) in evidence.iter().enumerate() {
        let at = |detail| invalid(path, format_args!("{field}.evidence[{index}]: {detail}"));
        let present = |text: Option<&str>| text.is_some_and(|value| !value.trim().is_empty());
        if (entry.fiction || matches!(entry.status, Some(EvidenceStatus::Disputed)))
            && !present(entry.note.as_deref())
        {
            return Err(at("fiction and disputed evidence require a nonblank note"));
        }
        if !entry.fiction
            && (!present(entry.claim.as_deref())
                || !present(entry.source.as_deref())
                || entry.status.is_none())
        {
            return Err(at(
                "historical evidence requires nonblank claim and source, and status",
            ));
        }
    }
    Ok(())
}
