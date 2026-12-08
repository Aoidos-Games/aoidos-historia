use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use historia_core::{
    Condition, ConditionalTrigger, Fact, Id, Minute, Schedule, TriggerRules, WeightedEvent, World,
};
use serde::Deserialize;

use super::{
    ANCHORS_API_VERSION, COMBINATORS_API_VERSION, PackageError, PackageFiles, invalid, parse_id,
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WorldData {
    protagonist: String,
    people: Vec<String>,
    #[serde(default)]
    events: Vec<String>,
    #[serde(default)]
    facts: BTreeMap<String, FactData>,
    #[serde(default)]
    relationships: BTreeMap<String, i32>,
    #[serde(default)]
    choices: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    schedule: Vec<ScheduleData>,
    #[serde(default)]
    conditional: Vec<ConditionalData>,
    #[serde(default)]
    random: BTreeMap<String, Vec<WeightedData>>,
}

#[derive(Deserialize)]
#[serde(untagged)]
pub(super) enum FactData {
    Bool(bool),
    Integer(i32),
    Id(String),
}

impl FactData {
    fn decode(self, path: &Path, field: &str) -> Result<Fact, PackageError> {
        Ok(match self {
            Self::Bool(value) => Fact::Bool(value),
            Self::Integer(value) => Fact::Integer(value),
            Self::Id(value) => Fact::Id(parse_id(path, field, value)?),
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ScheduleData {
    event: String,
    minute: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ConditionalData {
    id: String,
    event: String,
    conditions: Vec<ConditionData>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WeightedData {
    event: Option<String>,
    weight: u64,
    #[serde(default)]
    conditions: Vec<ConditionData>,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum ConditionData {
    FactIs { fact: String, value: FactData },
    FactAtLeast { fact: String, minimum: i32 },
    FactAtMost { fact: String, maximum: i32 },
    RelationshipAtLeast { person: String, minimum: i32 },
    RelationshipAtMost { person: String, maximum: i32 },
    MinuteAtLeast { minute: u32 },
    MinuteBefore { minute: u32 },
    Any { conditions: Vec<ConditionData> },
    Not { condition: Box<ConditionData> },
}

pub(super) fn decode_conditions(
    data: Vec<ConditionData>,
    path: &Path,
    field: &str,
    api_version: u32,
) -> Result<Vec<Condition>, PackageError> {
    data.into_iter()
        .map(|condition| decode_condition(condition, path, field, api_version))
        .collect()
}

fn decode_condition(
    condition: ConditionData,
    path: &Path,
    field: &str,
    api_version: u32,
) -> Result<Condition, PackageError> {
    if api_version < ANCHORS_API_VERSION
        && matches!(
            condition,
            ConditionData::FactAtLeast { .. }
                | ConditionData::FactAtMost { .. }
                | ConditionData::RelationshipAtMost { .. }
                | ConditionData::MinuteBefore { .. }
        )
    {
        return Err(invalid(
            path,
            format_args!("{field}: condition requires api_version = {ANCHORS_API_VERSION}"),
        ));
    }
    if api_version < COMBINATORS_API_VERSION
        && matches!(
            condition,
            ConditionData::Any { .. } | ConditionData::Not { .. }
        )
    {
        return Err(invalid(
            path,
            format_args!("{field}: condition requires api_version = {COMBINATORS_API_VERSION}"),
        ));
    }
    Ok(match condition {
        ConditionData::FactIs { fact, value } => Condition::FactIs {
            fact: parse_id(path, field, fact)?,
            value: value.decode(path, field)?,
        },
        ConditionData::FactAtLeast { fact, minimum } => Condition::FactAtLeast {
            fact: parse_id(path, field, fact)?,
            minimum,
        },
        ConditionData::FactAtMost { fact, maximum } => Condition::FactAtMost {
            fact: parse_id(path, field, fact)?,
            maximum,
        },
        ConditionData::RelationshipAtLeast { person, minimum } => Condition::RelationshipAtLeast {
            person: parse_id(path, field, person)?,
            minimum,
        },
        ConditionData::MinuteAtLeast { minute } => Condition::MinuteAtLeast(Minute(minute)),
        ConditionData::RelationshipAtMost { person, maximum } => Condition::RelationshipAtMost {
            person: parse_id(path, field, person)?,
            maximum,
        },
        ConditionData::MinuteBefore { minute } => Condition::MinuteBefore(Minute(minute)),
        ConditionData::Any { conditions } => Condition::Any(
            conditions
                .into_iter()
                .map(|branch| decode_condition(branch, path, field, api_version))
                .collect::<Result<Vec<_>, _>>()?,
        ),
        ConditionData::Not { condition } => Condition::Not(Box::new(decode_condition(
            *condition,
            path,
            field,
            api_version,
        )?)),
    })
}

pub(super) fn load(
    files: &mut PackageFiles<'_>,
    world_file: &Path,
    messages: impl Iterator<Item = String>,
    api_version: u32,
) -> Result<(World, TriggerRules), PackageError> {
    let path = files.root.join(world_file);
    let data: WorldData = files.toml(world_file)?;
    let world = World {
        protagonist: parse_id(&path, "protagonist", data.protagonist)?,
        people: unique_ids(&path, "people", data.people)?,
        events: unique_ids(&path, "events", data.events)?,
        facts: data
            .facts
            .into_iter()
            .map(|(key, value)| {
                let id = parse_id(&path, "facts", key)?;
                let value = value.decode(&path, &format!("facts.{id}"))?;
                Ok((id, value))
            })
            .collect::<Result<_, _>>()?,
        relationships: data
            .relationships
            .into_iter()
            .map(|(key, value)| Ok((parse_id(&path, "relationships", key)?, value)))
            .collect::<Result<_, PackageError>>()?,
        choices: data
            .choices
            .into_iter()
            .map(|(key, options)| {
                let id = parse_id(&path, "choices", key)?;
                let options = unique_ids(&path, &format!("choices.{id}"), options)?;
                Ok((id, options))
            })
            .collect::<Result<_, _>>()?,
        schedule: data
            .schedule
            .into_iter()
            .map(|entry| {
                Ok(Schedule {
                    event: parse_id(&path, "schedule.event", entry.event)?,
                    minute: Minute(entry.minute),
                })
            })
            .collect::<Result<_, _>>()?,
        messages: messages.collect(),
    };
    let triggers = TriggerRules {
        conditional: data
            .conditional
            .into_iter()
            .map(|trigger| {
                let id = parse_id(&path, "conditional.id", trigger.id)?;
                let field = format!("conditional.{id}");
                Ok(ConditionalTrigger {
                    id,
                    event: parse_id(&path, &field, trigger.event)?,
                    conditions: decode_conditions(trigger.conditions, &path, &field, api_version)?,
                })
            })
            .collect::<Result<_, PackageError>>()?,
        pools: data
            .random
            .into_iter()
            .map(|(pool, candidates)| {
                let id = parse_id(&path, "random", pool)?;
                let field = format!("random.{id}");
                let candidates = candidates
                    .into_iter()
                    .map(|candidate| {
                        Ok(WeightedEvent {
                            event: candidate
                                .event
                                .map(|event| parse_id(&path, &field, event))
                                .transpose()?,
                            weight: candidate.weight,
                            conditions: decode_conditions(
                                candidate.conditions,
                                &path,
                                &field,
                                api_version,
                            )?,
                        })
                    })
                    .collect::<Result<_, PackageError>>()?;
                Ok((id, candidates))
            })
            .collect::<Result<_, PackageError>>()?,
    };
    world
        .validate()
        .and_then(|()| triggers.validate(&world))
        .map_err(|source| PackageError::Domain { path, source })?;
    Ok((world, triggers))
}

fn unique_ids(path: &Path, field: &str, values: Vec<String>) -> Result<BTreeSet<Id>, PackageError> {
    let mut ids = BTreeSet::new();
    for value in values {
        let id = parse_id(path, field, value)?;
        if let Some(duplicate) = ids.replace(id) {
            return Err(invalid(
                path,
                format_args!("{field}: duplicate ID {duplicate}"),
            ));
        }
    }
    Ok(ids)
}
