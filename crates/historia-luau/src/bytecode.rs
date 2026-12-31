//! 单个场景内复用宿主编译的普通入口。VM、环境和执行预算由每次装配独立创建。

use std::fmt;
use std::sync::{Arc, OnceLock};

use mlua::chunk::Compiler;

#[derive(Clone, Default)]
pub(crate) struct EntryCache(OnceLock<CompiledEntry>);

#[derive(Clone)]
struct CompiledEntry {
    source: Arc<str>,
    bytecode: Arc<Vec<u8>>,
}

impl fmt::Debug for EntryCache {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("EntryCache").finish_non_exhaustive()
    }
}

pub(crate) enum Compilation<'a> {
    Standard(&'a EntryCache),
    Coverage,
}

impl Compilation<'_> {
    pub(crate) fn compile(self, source: &str) -> mlua::Result<Arc<Vec<u8>>> {
        let Self::Standard(cache) = self else {
            return Compiler::new()
                .set_optimization_level(0)
                .set_coverage_level(1)
                .compile(source)
                .map(Arc::new);
        };
        // 调用方可编辑 Scenario.source，加载时的内容摘要不足以判断源码是否仍相同。
        if let Some(entry) = cache.0.get()
            && entry.source.as_ref() == source
        {
            return Ok(Arc::clone(&entry.bytecode));
        }

        let bytecode = Arc::new(Compiler::new().compile(source)?);
        // 只保留第一次成功编译的版本。并发装配或编辑副本时，始终返回本次源码的产物。
        cache.0.get_or_init(|| CompiledEntry {
            source: Arc::from(source),
            bytecode: Arc::clone(&bytecode),
        });
        Ok(bytecode)
    }
}
