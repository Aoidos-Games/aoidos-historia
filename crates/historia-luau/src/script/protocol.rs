//! Rust 领域数据与 Luau 表之间的显式边界。

use std::fmt;

use historia_core::{Command, Context, Event, Fact, Id, Minute};
use mlua::{Error, ErrorContext, Lua, MultiValue, Result, Table, Value};

const OUTPUT_TEXT_BYTES: usize = 8 * 1024 * 1024;

pub(super) fn event_table(lua: &Lua, value: &Event) -> Result<Table> {
    let fields = lua.create_table()?;
    let (event, minute, source) = match value {
        Event::ScheduledEvent {
            event,
            minute,
            source,
        } => {
            fields.raw_set("kind", "ScheduledEvent")?;
            (event, minute, source)
        }
        Event::ChoiceMade {
            event,
            minute,
            source,
            choice,
            option,
        } => {
            fields.raw_set("kind", "ChoiceMade")?;
            fields.raw_set("choice", choice.as_str())?;
            fields.raw_set("option", option.as_str())?;
            (event, minute, source)
        }
    };
    fields.raw_set("event", event.as_str())?;
    fields.raw_set("minute", minute.0)?;
    fields.raw_set("source", source.as_ref().map(Id::as_str))?;
    fields.set_readonly(true);
    Ok(fields)
}

pub(super) fn context_table(lua: &Lua, context: Context<'_>) -> Result<Table> {
    let facts = lua.create_table_with_capacity(0, context.facts.len())?;
    for (id, fact) in context.facts {
        match fact {
            Fact::Bool(value) => facts.raw_set(id.as_str(), *value)?,
            Fact::Integer(value) => facts.raw_set(id.as_str(), *value)?,
            Fact::Id(value) => facts.raw_set(id.as_str(), value.as_str())?,
        }
    }
    facts.set_readonly(true);

    let relationships = lua.create_table_from(
        context
            .relationships
            .iter()
            .map(|(id, value)| (id.as_str(), *value)),
    )?;
    relationships.set_readonly(true);

    let fields = lua.create_table_from([
        (
            "protagonist",
            Value::String(lua.create_string(context.protagonist.as_str())?),
        ),
        ("facts", Value::Table(facts)),
        ("relationships", Value::Table(relationships)),
    ])?;
    fields.set_readonly(true);
    Ok(fields)
}

#[derive(Debug)]
pub(super) struct OutputLimit(&'static str);

impl fmt::Display for OutputLimit {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.0)
    }
}

impl std::error::Error for OutputLimit {}

pub(super) fn commands(
    mut values: MultiValue,
    api_version: u32,
    command_limit: usize,
) -> Result<Vec<Command>> {
    if values.len() != 1 {
        return Err(Error::runtime("规则须返回一个命令数组"));
    }
    let Some(Value::Table(table)) = values.pop_front() else {
        return Err(Error::runtime("规则须返回命令数组"));
    };
    if table.metatable().is_some() {
        return Err(Error::runtime("命令数组不能有元表"));
    }
    let length = table.raw_len();
    if length > command_limit {
        return Err(Error::external(OutputLimit("命令数量超过限制")));
    }

    // Lua 的长度运算只报告一个数组边界，不能保证中间没有空洞或额外字段。
    let mut count = 0;
    for pair in table.pairs::<Value, Value>() {
        let (key, _) = pair?;
        let index = unsigned_integer(&key).and_then(|index| usize::try_from(index).ok());
        if !index.is_some_and(|index| (1..=length).contains(&index)) {
            return Err(Error::runtime("命令数组须从 1 开始连续编号"));
        }
        count += 1;
    }
    if count != length {
        return Err(Error::runtime("命令数组须从 1 开始连续编号"));
    }

    let mut text_bytes_left = OUTPUT_TEXT_BYTES;
    (1..=length)
        .map(|index| {
            let raw = table.raw_get::<Value>(index)?;
            command(raw, api_version, &mut text_bytes_left)
                .with_context(|_| format!("第 {index} 条命令"))
        })
        .collect()
}

fn command(raw: Value, api_version: u32, text_bytes_left: &mut usize) -> Result<Command> {
    let Value::Table(table) = raw else {
        return Err(Error::runtime("命令须为表"));
    };
    if table.metatable().is_some() {
        return Err(Error::runtime("命令不能有元表"));
    }

    let tag = string(table.raw_get("kind")?, "kind")?;
    let tag = tag.to_str()?;
    let (fields, value) = match tag.as_ref() {
        "SetFact" => (
            &["fact", "value"][..],
            Command::SetFact {
                fact: id(&table, "fact", text_bytes_left)?,
                value: fact(table.raw_get("value")?, text_bytes_left)?,
            },
        ),
        "AdjustFact" if api_version >= 4 => (
            &["fact", "delta"][..],
            Command::AdjustFact {
                fact: id(&table, "fact", text_bytes_left)?,
                delta: signed_integer(&table.raw_get("delta")?, "delta")?,
            },
        ),
        "AdjustFact" => return Err(Error::runtime("AdjustFact requires api_version = 4")),
        "AdjustRelationship" => (
            &["person", "delta"][..],
            Command::AdjustRelationship {
                person: id(&table, "person", text_bytes_left)?,
                delta: signed_integer(&table.raw_get("delta")?, "delta")?,
            },
        ),
        "ScheduleEvent" => (
            &["event", "minute"][..],
            Command::ScheduleEvent {
                event: id(&table, "event", text_bytes_left)?,
                minute: minute(&table.raw_get("minute")?)?,
            },
        ),
        "DrawEvent" if api_version >= 2 => (
            &["pool"][..],
            Command::DrawEvent {
                pool: id(&table, "pool", text_bytes_left)?,
            },
        ),
        "DrawEvent" => return Err(Error::runtime("DrawEvent requires api_version = 2")),
        "OfferChoice" => (
            &["choice"][..],
            Command::OfferChoice {
                choice: id(&table, "choice", text_bytes_left)?,
            },
        ),
        "RecordMoment" => (
            &["key"][..],
            Command::RecordMoment {
                key: text(table.raw_get("key")?, "key", text_bytes_left)?,
            },
        ),
        "EndSession" => (
            &["key"][..],
            Command::EndSession {
                key: text(table.raw_get("key")?, "key", text_bytes_left)?,
            },
        ),
        _ => return Err(Error::runtime("未知命令 kind")),
    };
    for pair in table.pairs::<Value, Value>() {
        let (key, _) = pair?;
        let key = string(key, "命令字段名")?;
        if key != "kind" && !fields.iter().any(|field| key == *field) {
            return Err(Error::runtime("命令包含未声明字段"));
        }
    }
    Ok(value)
}

fn fact(raw: Value, text_bytes_left: &mut usize) -> Result<Fact> {
    match raw {
        Value::Boolean(value) => Ok(Fact::Bool(value)),
        Value::Integer(_) | Value::Number(_) => Ok(Fact::Integer(signed_integer(&raw, "value")?)),
        Value::String(_) => Ok(Fact::Id(parse_id(raw, "value", text_bytes_left)?)),
        _ => Err(Error::runtime("事实值须为布尔值、整数或 ID")),
    }
}

fn id(table: &Table, field: &'static str, text_bytes_left: &mut usize) -> Result<Id> {
    parse_id(table.raw_get(field)?, field, text_bytes_left)
}

fn parse_id(raw: Value, field: &str, text_bytes_left: &mut usize) -> Result<Id> {
    Id::new(text(raw, field, text_bytes_left)?).map_err(Error::external)
}

fn text(raw: Value, field: &str, text_bytes_left: &mut usize) -> Result<String> {
    let value = string(raw, field)?;
    let value = value.to_str()?;
    *text_bytes_left = text_bytes_left
        .checked_sub(value.len())
        .ok_or_else(|| Error::external(OutputLimit("命令文本总字节数超过限制")))?;
    Ok(value.to_owned())
}

fn string(raw: Value, field: &str) -> Result<mlua::LuaString> {
    match raw {
        Value::String(string) => Ok(string),
        _ => Err(Error::runtime(format!("{field} 须为字符串"))),
    }
}

fn signed_integer(raw: &Value, field: &str) -> Result<i32> {
    let value = match raw {
        Value::Integer(value) => i32::try_from(*value).ok(),
        Value::Number(value)
            if integral_between(*value, f64::from(i32::MIN), f64::from(i32::MAX)) =>
        {
            Some(*value as i32)
        }
        _ => None,
    };
    value.ok_or_else(|| Error::runtime(format!("{field} 须为范围内的 32 位有符号整数")))
}

fn minute(raw: &Value) -> Result<Minute> {
    unsigned_integer(raw)
        .map(Minute)
        .ok_or_else(|| Error::runtime("minute 须为范围内的 32 位无符号整数"))
}

fn unsigned_integer(raw: &Value) -> Option<u32> {
    match raw {
        Value::Integer(value) => u32::try_from(*value).ok(),
        Value::Number(value) if integral_between(*value, 0.0, f64::from(u32::MAX)) => {
            Some(*value as u32)
        }
        _ => None,
    }
}

fn integral_between(value: f64, min: f64, max: f64) -> bool {
    (min..=max).contains(&value) && value.fract() == 0.0
}
