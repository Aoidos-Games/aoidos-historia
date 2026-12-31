//! VM 独占的上下文表。只有核心提供了连续版本时，才在两次脚本执行之间写入变更。

use std::collections::BTreeMap;

use historia_core::{Context, ContextRevision, ContextUpdate, Fact, Id};
use mlua::{Lua, Result, Table, Value};

pub(super) enum Input<'a> {
    Direct(Context<'a>),
    Tracked(ContextUpdate<'a>, Option<Cache>),
}

pub(super) struct Cache {
    revision: ContextRevision,
    tables: Tables,
}

struct Tables {
    facts: Table,
    relationships: Table,
    relationship_count: usize,
}

impl<'a> Input<'a> {
    pub(super) fn tracked(update: ContextUpdate<'a>, cache: Option<Cache>) -> Self {
        // 在执行入口前释放不再可用的表，避免旧会话占用新回调的内存预算。
        let previous = cache.filter(|cache| update.follows(&cache.revision));
        Self::Tracked(update, previous)
    }

    pub(super) fn has_cache(&self) -> bool {
        matches!(self, Self::Tracked(_, Some(_)))
    }

    pub(super) fn discard_cache(&mut self) {
        if let Self::Tracked(_, previous) = self {
            *previous = None;
        }
    }

    pub(super) fn context(&self) -> Context<'a> {
        match self {
            Self::Direct(context) => *context,
            Self::Tracked(update, _) => update.context(),
        }
    }

    pub(super) fn table(self, lua: &Lua) -> Result<(Table, Option<Cache>)> {
        let context = self.context();
        let (tables, revision) = match self {
            Self::Direct(_) => (Tables::build(lua, context)?, None),
            Self::Tracked(update, previous) => {
                let tables = if let Some(cache) = previous {
                    cache.tables.sync(lua, &update)?
                } else {
                    Tables::build(lua, context)?
                };
                (tables, Some(update.revision().clone()))
            }
        };
        let fields = lua.create_table_from([
            (
                "protagonist",
                Value::String(lua.create_string(context.protagonist.as_str())?),
            ),
            ("facts", Value::Table(tables.facts.clone())),
            ("relationships", Value::Table(tables.relationships.clone())),
        ])?;
        fields.set_readonly(true);
        Ok((fields, revision.map(|revision| Cache { revision, tables })))
    }
}

impl Tables {
    fn build(lua: &Lua, context: Context<'_>) -> Result<Self> {
        reclaim_before_rebuild(lua)?;
        Ok(Self {
            facts: readonly_map(lua, context.facts, set_fact)?,
            relationships: readonly_map(lua, context.relationships, set_relationship)?,
            relationship_count: context.relationships.len(),
        })
    }

    fn sync(mut self, lua: &Lua, update: &ContextUpdate<'_>) -> Result<Self> {
        let context = update.context();
        refresh(&self.facts, update.changed_facts(), |id| {
            set_fact(&self.facts, id, &context.facts[id])
        })?;

        if self.relationship_count != context.relationships.len() {
            // 新增关系时按与首次装配相同的顺序插入，保留普通表的布局。
            drop(self.relationships);
            reclaim_before_rebuild(lua)?;
            self.relationships = readonly_map(lua, context.relationships, set_relationship)?;
            self.relationship_count = context.relationships.len();
        } else {
            refresh(&self.relationships, update.changed_relationships(), |id| {
                set_relationship(&self.relationships, id, &context.relationships[id])
            })?;
        }
        Ok(self)
    }
}

pub(super) fn reclaim_before_rebuild(lua: &Lua) -> Result<()> {
    // 大表替换时，释放 Rust 引用后还要让 VM 收回原表，给新表留出空间。
    if lua.used_memory() > super::MEMORY_LIMIT / 2 {
        lua.gc_collect()?;
    }
    Ok(())
}

fn readonly_map<T>(
    lua: &Lua,
    values: &BTreeMap<Id, T>,
    write: fn(&Table, &Id, &T) -> Result<()>,
) -> Result<Table> {
    let table = lua.create_table_with_capacity(0, values.len())?;
    for (index, (id, value)) in values.iter().enumerate() {
        write(&table, id, value)?;
        // 大表装配期间会生成临时对象。只在接近上限时回收，留出执行回调的空间。
        if (index + 1).is_multiple_of(2048) && lua.used_memory() > super::MEMORY_LIMIT * 3 / 4 {
            lua.gc_collect()?;
        }
    }
    table.set_readonly(true);
    Ok(table)
}

fn set_relationship(table: &Table, id: &Id, value: &i32) -> Result<()> {
    table.raw_set(id.as_str(), *value)
}

fn set_fact(table: &Table, id: &Id, fact: &Fact) -> Result<()> {
    match fact {
        Fact::Bool(value) => table.raw_set(id.as_str(), *value),
        Fact::Integer(value) => table.raw_set(id.as_str(), *value),
        Fact::Id(value) => table.raw_set(id.as_str(), value.as_str()),
    }
}

fn refresh(table: &Table, keys: &[Id], write: impl FnMut(&Id) -> Result<()>) -> Result<()> {
    if keys.is_empty() {
        return Ok(());
    }
    // 此时没有脚本运行。只写无元表的宿主数据，即使分配失败也先恢复只读。
    table.set_readonly(false);
    let result = keys.iter().try_for_each(write);
    table.set_readonly(true);
    result
}

#[cfg(test)]
impl Cache {
    pub(super) fn tables(&self) -> (Table, Table) {
        (self.tables.facts.clone(), self.tables.relationships.clone())
    }
}

#[test]
fn failed_write_seals_the_table_before_returning()
-> std::result::Result<(), Box<dyn std::error::Error>> {
    let lua = Lua::new();
    let table = lua.create_table()?;
    table.set_readonly(true);
    let result = refresh(&table, &[Id::new("flag")?], |_| {
        assert!(!table.is_readonly());
        Err(mlua::Error::runtime("写入失败"))
    });
    assert!(matches!(result, Err(mlua::Error::RuntimeError(message)) if message == "写入失败"));
    assert!(table.is_readonly());
    Ok(())
}
