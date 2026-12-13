//! 复用 `aoidos-xtask::metadata` 调用并解析 `cargo metadata`。

use std::process::Command;

#[cfg(test)]
pub(crate) use aoidos_xtask::metadata::parse_workspace_metadata;
pub(crate) use aoidos_xtask::metadata::{DeclaredDependency, WorkspaceMetadata};

use crate::Result;
use crate::paths::Project;

/// 按默认工作区 Cargo 执行 `cargo metadata --locked --no-deps --format-version 1`。
pub(crate) fn load_no_deps(project: &Project) -> Result<WorkspaceMetadata> {
    WorkspaceMetadata::load_no_deps_locked(project.kit())
}

/// 使用调用方指定的 Cargo 命令加载并解析 `--locked --no-deps` 元数据。
pub(crate) fn load_no_deps_with(cargo: &mut Command) -> Result<WorkspaceMetadata> {
    WorkspaceMetadata::load_no_deps_with(cargo, true)
}
