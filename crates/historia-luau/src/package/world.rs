use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use historia_core::{Fact, Id, Minute, Schedule, World};
use serde::Deserialize;

use super::{PackageError, invalid, parse_id, read_toml};

const WORLD: &str = "world.toml";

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
}

#[derive(Deserialize)]
#[serde(untagged)]
enum FactData {
    Bool(bool),
    Integer(i32),
    Id(String),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ScheduleData {
    event: String,
    minute: u32,
}

pub(super) fn load(
    root: &Path,
    messages: impl Iterator<Item = String>,
) -> Result<World, PackageError> {
    let path = root.join(WORLD);
    let data: WorldData = read_toml(root, Path::new(WORLD))?;
    let world = World {
        protagonist: parse_id(&path, "protagonist", data.protagonist)?,
        people: unique_ids(&path, "people", data.people)?,
        events: unique_ids(&path, "events", data.events)?,
        facts: data
            .facts
            .into_iter()
            .map(|(key, value)| {
                let id = parse_id(&path, "facts", key)?;
                let value = match value {
                    FactData::Bool(value) => Fact::Bool(value),
                    FactData::Integer(value) => Fact::Integer(value),
                    FactData::Id(value) => {
                        Fact::Id(parse_id(&path, format_args!("facts.{id}"), value)?)
                    }
                };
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
    world
        .validate()
        .map_err(|source| PackageError::Domain { path, source })?;
    Ok(world)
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
