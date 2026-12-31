//! 单一 Luau VM、每次独立的求值环境与资源预算。

mod context;
mod protocol;

#[cfg(test)]
mod tests;

use std::borrow::Cow;
use std::cell::Cell;
use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use aoidos_platform::display_portable_path;

use historia_core::{
    Command, Context, ContextUpdate, Event, Id, MAX_COMMANDS_PER_EVENT, RuleEvaluation, Rules,
};
use mlua::chunk::ChunkMode;
use mlua::{Error as LuaError, Function, Lua, MultiValue, Table, Value, VmState};

use self::context::{Cache, Input};
use crate::Scenario;
use crate::anchors::{AnchorProgram, Evaluation};
use crate::bytecode::Compilation;

const MEMORY_LIMIT: usize = 8 * 1024 * 1024;
const INTERRUPT_BUDGET: u32 = 100_000;
const CHUNK_NAME: &str = "=historia-entry";

/// 剧本诊断的阶段，供调用方选择界面提示。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ScriptPhase {
    Compile,
    Entry,
    Evaluate,
    Budget,
    Decode,
}

/// 带包、入口、事件和可用行号的脚本诊断。
#[derive(Debug)]
pub struct ScriptError {
    pub phase: ScriptPhase,
    pub package: Id,
    pub entry_path: PathBuf,
    pub event: Option<Id>,
    pub line: Option<u32>,
    source: Box<LuaError>,
}

impl ScriptError {
    fn new(
        phase: ScriptPhase,
        package: &Id,
        entry_path: &Path,
        event: Option<&Id>,
        source: LuaError,
    ) -> Self {
        let line = match &source {
            LuaError::SyntaxError { message, .. } => parse_line_number(message),
            _ => source
                .to_string()
                .split("historia-entry:")
                .skip(1)
                .find_map(parse_line_number),
        };
        Self {
            phase,
            package: package.clone(),
            entry_path: entry_path.to_path_buf(),
            event: event.cloned(),
            line,
            source: Box::new(source),
        }
    }

    /// 返回包、入口、可用位置和底层诊断，供上层配合本地化提示展示。
    pub fn technical_detail(&self) -> String {
        use std::fmt::Write as _;

        let mut location = format!(
            "{} · {}",
            self.package,
            display_portable_path(&self.entry_path)
        );
        if let Some(line) = self.line {
            let _ = write!(location, ":{line}");
        }
        if let Some(event) = &self.event {
            let _ = write!(location, " · {event}");
        }
        format!("{location}\n{}", self.normalized_detail())
    }

    fn normalized_detail(&self) -> String {
        let source = self.source.to_string();
        match normalize_reference_addresses(&source) {
            Cow::Borrowed(_) => source,
            Cow::Owned(detail) => detail,
        }
    }
}

impl fmt::Display for ScriptError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "剧本 {} 的 {}",
            self.package,
            display_portable_path(&self.entry_path)
        )?;
        if let Some(line) = self.line {
            write!(formatter, "（第 {line} 行）")?;
        }
        if let Some(event) = &self.event {
            write!(formatter, "处理事件 {event} 时")?;
        }
        let stage = match self.phase {
            ScriptPhase::Compile => "编译失败",
            ScriptPhase::Entry => "入口加载失败",
            ScriptPhase::Evaluate => "求值失败",
            ScriptPhase::Budget => "超出求值预算",
            ScriptPhase::Decode => "命令解码失败",
        };
        write!(formatter, "{stage}：{}", self.normalized_detail())
    }
}

impl Error for ScriptError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        Some(self.source.as_ref())
    }
}

fn parse_line_number(location: &str) -> Option<u32> {
    let (number, _) = location.trim_start_matches(':').split_once(':')?;
    number.parse().ok()
}

/// 一个已验证的剧本入口及其专用 Luau VM。
pub struct Script {
    lua: Lua,
    environment_parent: Table,
    context_cache: Option<Cache>,
    bytecode: Arc<Vec<u8>>,
    package: Id,
    entry_path: PathBuf,
    remaining: Rc<Cell<Option<u32>>>,
    api_version: u32,
    anchors: Arc<AnchorProgram>,
    coverage_memory: Option<usize>,
    coverage: BTreeMap<u32, u64>,
}

impl Script {
    /// 装配独立的 VM 并校验入口。相同场景的源码未变时复用已编译的字节码。
    ///
    /// # Errors
    /// 入口无法编译、初始化失败、未返回规则函数或超过资源预算时返回诊断。
    pub fn new(scenario: &Scenario) -> Result<Self, ScriptError> {
        Self::from_scenario(scenario, Compilation::Standard(&scenario.entry_cache))
    }

    /// 打开解释执行的行覆盖率记录并校验入口。
    ///
    /// # Errors
    /// 错误与 [`Script::new`] 相同。
    pub fn with_coverage(scenario: &Scenario) -> Result<Self, ScriptError> {
        Self::from_scenario(scenario, Compilation::Coverage)
    }

    fn from_scenario(
        scenario: &Scenario,
        compilation: Compilation<'_>,
    ) -> Result<Self, ScriptError> {
        Self::build(
            &scenario.id,
            &scenario.entry_path,
            &scenario.source,
            scenario.api_version,
            Arc::clone(&scenario.anchors),
            compilation,
        )
    }

    /// 各可执行源码行在历次求值中的命中总数，包含未执行行的零值。
    pub fn coverage(&self) -> &BTreeMap<u32, u64> {
        &self.coverage
    }

    fn build(
        package: &Id,
        entry_path: &Path,
        source: &str,
        api_version: u32,
        anchors: Arc<AnchorProgram>,
        compilation: Compilation<'_>,
    ) -> Result<Self, ScriptError> {
        let collect_coverage = matches!(compilation, Compilation::Coverage);
        let bytecode = compilation.compile(source).map_err(|error| {
            ScriptError::new(ScriptPhase::Compile, package, entry_path, None, error)
        })?;

        let lua = Lua::new();
        let environment_parent = (|| {
            lua.set_memory_limit(MEMORY_LIMIT)?;
            lua.sandbox(true)?;
            sandbox_environment(&lua, api_version)
        })()
        .map_err(|error| ScriptError::new(ScriptPhase::Entry, package, entry_path, None, error))?;

        let remaining = Rc::new(Cell::new(None));
        let interrupt_budget = Rc::clone(&remaining);
        lua.set_interrupt(move |_| match interrupt_budget.get() {
            Some(0) => Err(LuaError::runtime("Luau 执行次数超过限制")),
            Some(left) => {
                interrupt_budget.set(Some(left - 1));
                Ok(VmState::Continue)
            }
            None => Ok(VmState::Continue),
        });

        let mut script = Self {
            lua,
            environment_parent,
            context_cache: None,
            bytecode,
            package: package.clone(),
            entry_path: entry_path.to_path_buf(),
            remaining,
            api_version,
            anchors,
            coverage_memory: collect_coverage.then(|| {
                let lines = source.bytes().filter(|byte| *byte == b'\n').count() + 2;
                MEMORY_LIMIT.saturating_add(lines.saturating_mul(size_of::<i32>()))
            }),
            coverage: BTreeMap::new(),
        };
        script.remaining.set(Some(INTERRUPT_BUDGET));
        let validation = (|| {
            let entry = script.load_entry()?;
            script.record_coverage(&entry)?;
            rule_function(&entry)?;
            Ok(())
        })();
        script.finish(ScriptPhase::Entry, None, validation)?;
        Ok(script)
    }

    fn load_entry(&self) -> mlua::Result<Function> {
        let environment = self.lua.create_table()?;
        environment.set_metatable(Some(self.environment_parent.clone()))?;
        // 只装载宿主编译过的字节码。入口及其闭包每次使用新的全局环境。
        self.lua
            .load(self.bytecode.as_slice())
            .set_name(CHUNK_NAME)
            .set_mode(ChunkMode::Binary)
            .set_environment(environment)
            .into_function()
    }

    fn record_coverage(&mut self, entry: &Function) -> mlua::Result<()> {
        let Some(coverage_memory) = self.coverage_memory else {
            return Ok(());
        };
        // Luau 统计每行命中时分配临时数组。只在宿主采集期间增加其空间。
        let previous_limit = self.lua.set_memory_limit(coverage_memory)?;
        entry.coverage(|function| {
            for (line, hits) in function.hits.into_iter().enumerate() {
                if let (Ok(line), Ok(hits)) = (u32::try_from(line), u64::try_from(hits)) {
                    let total = self.coverage.entry(line).or_default();
                    *total = total.saturating_add(hits);
                }
            }
        });
        self.lua.set_memory_limit(previous_limit)?;
        Ok(())
    }

    fn finish<T>(
        &self,
        phase: ScriptPhase,
        event: Option<&Id>,
        result: mlua::Result<T>,
    ) -> Result<T, ScriptError> {
        // 脚本的错误处理不会恢复已经耗尽的执行预算。
        let exhausted = self.remaining.replace(None) == Some(0);
        match result {
            Err(error) if exhausted || is_memory_error(&error) => {
                let _ = self.lua.gc_collect();
                Err(self.error(ScriptPhase::Budget, event, error))
            }
            Err(error) if error.downcast_ref::<protocol::OutputLimit>().is_some() => {
                Err(self.error(ScriptPhase::Budget, event, error))
            }
            Err(error) => Err(self.error(phase, event, error)),
            Ok(_) if exhausted => Err(self.error(
                ScriptPhase::Budget,
                event,
                LuaError::runtime("Luau 执行次数超过限制"),
            )),
            Ok(value) => Ok(value),
        }
    }

    fn error(&self, phase: ScriptPhase, event: Option<&Id>, source: LuaError) -> ScriptError {
        ScriptError::new(phase, &self.package, &self.entry_path, event, source)
    }

    fn initialize_rule(&self, input: &mut Input<'_>) -> mlua::Result<(Function, Function)> {
        let initialize = || {
            let entry = self.load_entry()?;
            let rule = rule_function(&entry)?;
            Ok((entry, rule))
        };
        if !input.has_cache() {
            context::reclaim_before_rebuild(&self.lua)?;
            return initialize();
        }
        match initialize() {
            Err(error) if is_memory_error(&error) && self.remaining.get() != Some(0) => {
                // 入口临时分配可能与旧表争用预算。只在回调前释放缓存并重建一次，
                // 保留已消耗的中断次数，不重复执行事件或解码命令。
                drop(error);
                input.discard_cache();
                self.lua.gc_collect()?;
                initialize()
            }
            result => result,
        }
    }

    fn invoke_luau(
        &mut self,
        event: &Event,
        mut input: Input<'_>,
        command_limit: usize,
    ) -> Result<Vec<Command>, ScriptError> {
        let id = event_id(event);
        self.remaining.set(Some(INTERRUPT_BUDGET));
        let (entry, rule) = match self.initialize_rule(&mut input) {
            Ok(pair) => pair,
            Err(error) => return self.finish(ScriptPhase::Entry, Some(id), Err(error)),
        };

        let returned = (|| {
            let event = protocol::event_table(&self.lua, event)?;
            let (context, cache) = input.table(&self.lua)?;
            let commands = rule.call::<MultiValue>((event, context))?;
            Ok((commands, cache))
        })();
        if returned.is_ok() {
            self.record_coverage(&entry)
                .map_err(|error| self.error(ScriptPhase::Evaluate, Some(id), error))?;
        }
        drop((entry, rule));
        let (returned, cache) = self.finish(ScriptPhase::Evaluate, Some(id), returned)?;

        let commands = self.finish(
            ScriptPhase::Decode,
            Some(id),
            protocol::commands(returned, self.api_version, command_limit).and_then(|commands| {
                for (index, command) in commands.iter().enumerate() {
                    self.anchors.validate_command(command).map_err(|detail| {
                        LuaError::runtime(format!("第 {} 条命令：{detail}", index + 1))
                    })?;
                }
                Ok(commands)
            }),
        )?;
        self.context_cache = cache;
        Ok(commands)
    }

    fn evaluate_input(&mut self, event: &Event, input: Input<'_>) -> RuleEvaluation<ScriptError> {
        let evaluation = match self.anchors.evaluate(event, input.context()) {
            Ok(evaluation) => evaluation,
            Err(detail) => {
                return Err(self.error(
                    ScriptPhase::Evaluate,
                    Some(event_id(event)),
                    LuaError::runtime(detail),
                ))
                .into();
            }
        };
        match evaluation {
            Evaluation::Luau => self
                .invoke_luau(event, input, MAX_COMMANDS_PER_EVENT)
                .into(),
            Evaluation::Noop => RuleEvaluation::Host(Vec::new()),
            Evaluation::Command(command) => RuleEvaluation::Host(vec![command]),
            Evaluation::End { transition, ending } => {
                RuleEvaluation::Host(vec![transition, ending])
            }
            Evaluation::Outcome {
                transition,
                callback,
            } => {
                // 为同批提交的阶段转换留出一条命令。
                let commands = self.invoke_luau(&callback, input, MAX_COMMANDS_PER_EVENT - 1);
                RuleEvaluation::Delegated {
                    transition,
                    callback,
                    commands,
                }
            }
        }
    }
}

impl Rules for Script {
    type Error = ScriptError;

    fn is_story_event(&self, event: &Event) -> bool {
        !self.anchors.is_boundary(event_id(event))
    }

    fn evaluate(&mut self, event: &Event, context: Context<'_>) -> RuleEvaluation<ScriptError> {
        self.context_cache = None;
        self.evaluate_input(event, Input::Direct(context))
    }

    fn evaluate_updated(
        &mut self,
        event: &Event,
        update: ContextUpdate<'_>,
    ) -> RuleEvaluation<ScriptError> {
        // 锚点可能跳过脚本。只有实际完成的回调才会留下可继续使用的版本。
        let input = Input::tracked(update, self.context_cache.take());
        self.evaluate_input(event, input)
    }
}

fn event_id(event: &Event) -> &Id {
    match event {
        Event::ScheduledEvent { event, .. } | Event::ChoiceMade { event, .. } => event,
    }
}

fn rule_function(entry: &Function) -> mlua::Result<Function> {
    let mut returned = entry.call::<MultiValue>(())?;
    if returned.len() == 1
        && let Some(Value::Function(rule)) = returned.pop_front()
    {
        return Ok(rule);
    }
    Err(LuaError::runtime("入口须返回一个 Luau 规则函数"))
}

fn sandbox_environment(lua: &Lua, api_version: u32) -> mlua::Result<Table> {
    let globals = lua.globals();
    let base = lua.create_table()?;
    for name in [
        "assert",
        "bit32",
        "buffer",
        "error",
        "getmetatable",
        "ipairs",
        "next",
        "pairs",
        "rawequal",
        "rawget",
        "rawlen",
        "rawset",
        "select",
        "setmetatable",
        "string",
        "table",
        "tonumber",
        "tostring",
        "type",
        "typeof",
        "unpack",
        "utf8",
    ] {
        base.raw_set(name, globals.get::<Value>(name)?)?;
    }

    // 新脚本协议提供稳定的默认引用文本，并保留作者主动声明的元方法。
    if api_version >= 2 {
        base.raw_set("tostring", lua.create_function(stable_tostring)?)?;
    }

    // 随机叙事由领域提供显式状态。
    let math = lua.create_table()?;
    for function in globals
        .get::<Table>("math")?
        .pairs::<mlua::LuaString, Value>()
    {
        let (key, value) = function?;
        if key != "random" && key != "randomseed" {
            math.raw_set(key, value)?;
        }
    }
    math.set_readonly(true);
    base.raw_set("math", math)?;
    base.raw_set("pcall", lua.create_function(protected_call)?)?;
    base.set_readonly(true);

    let parent = lua.create_table()?;
    parent.raw_set("__index", base)?;
    parent.set_readonly(true);
    Ok(parent)
}

fn stable_tostring(lua: &Lua, value: Value) -> mlua::Result<Value> {
    let explicit = match &value {
        Value::Table(table) => table
            .metatable()
            .map(|meta| meta.raw_get::<Value>("__tostring"))
            .transpose()?
            .is_some_and(|method| method != Value::Nil),
        Value::Nil
        | Value::Boolean(_)
        | Value::Integer(_)
        | Value::Number(_)
        | Value::String(_)
        | Value::Vector(_) => true,
        _ => false,
    };
    if explicit {
        lua.globals().get::<Function>("tostring")?.call(value)
    } else {
        Ok(Value::String(
            lua.create_string(format!("<{}>", value.type_name()))?,
        ))
    }
}

fn normalize_reference_addresses(message: &str) -> Cow<'_, str> {
    let mut normalized = String::new();
    let mut retained = 0;
    for (separator, _) in message.match_indices(": 0x") {
        let kind = message[..separator]
            .rsplit(|character: char| !character.is_ascii_alphanumeric() && character != '_')
            .next();
        let start = separator + ": 0x".len();
        let length = message[start..]
            .bytes()
            .take_while(u8::is_ascii_hexdigit)
            .count();
        if length == 16
            && matches!(
                kind,
                Some("table" | "function" | "thread" | "userdata" | "buffer")
            )
        {
            normalized.push_str(&message[retained..separator]);
            normalized.push_str(": <reference>");
            retained = start + length;
        }
    }
    if retained == 0 {
        Cow::Borrowed(message)
    } else {
        normalized.push_str(&message[retained..]);
        Cow::Owned(normalized)
    }
}

fn protected_call(lua: &Lua, (function, args): (Function, MultiValue)) -> mlua::Result<MultiValue> {
    match function.call::<MultiValue>(args) {
        Ok(mut returned) => {
            returned.push_front(Value::Boolean(true));
            Ok(returned)
        }
        // 资源错误必须交回宿主。标准 pcall 会吞掉分配失败。
        Err(error) if is_memory_error(&error) => Err(error),
        Err(error) => Ok(MultiValue::from_vec(vec![
            Value::Boolean(false),
            Value::String(lua.create_string(error.to_string())?),
        ])),
    }
}

fn is_memory_error(error: &LuaError) -> bool {
    error.chain().any(|cause| {
        cause
            .downcast_ref::<LuaError>()
            .is_some_and(|error| matches!(error, LuaError::MemoryError(_)))
    })
}
