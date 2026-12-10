//! 复用 `aoidos-xtask::metadata` 调用并解析 `cargo metadata`。

use std::process::Command;

use serde_json::Value;

#[cfg(test)]
pub(crate) use aoidos_xtask::metadata::parse_workspace_metadata;
pub(crate) use aoidos_xtask::metadata::{
    DeclaredDependency, WorkspaceMetadata, required_array, required_string,
};

use crate::Result;
use crate::paths::Project;

/// 按默认工作区 Cargo 执行 `cargo metadata --locked --no-deps --format-version 1`。
pub(crate) fn load_no_deps(project: &Project) -> Result<WorkspaceMetadata> {
    let mut cargo = project.cargo();
    WorkspaceMetadata::load_no_deps_with(&mut cargo, true)
}

/// 使用调用方指定的 Cargo 命令加载并解析 `--locked --no-deps` 元数据。
pub(crate) fn load_no_deps_with(cargo: &mut Command) -> Result<WorkspaceMetadata> {
    WorkspaceMetadata::load_no_deps_with(cargo, true)
}

/// 执行指定 scope（如 `--no-deps` 或 `--all-features`）的 `--locked` `cargo metadata`。
pub(crate) fn load_raw(project: &Project, scope: &str) -> Result<Value> {
    let kit_project = aoidos_xtask::paths::Project::from_root(project.root().to_path_buf())
        .require_local_toolchain()?;
    aoidos_xtask::metadata::load_raw_locked(&kit_project, scope)
}
