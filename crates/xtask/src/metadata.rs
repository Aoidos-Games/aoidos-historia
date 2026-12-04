//! 统一调用并解析 `cargo metadata`，供分层检查、覆盖率统计与测试范围规划复用。

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

use crate::paths::Project;
use crate::{Result, command, paths};

/// 从 `cargo metadata --no-deps` 提取的 workspace 成员集合。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct WorkspaceMetadata {
    pub(crate) packages: Vec<WorkspacePackage>,
}

/// 单个 workspace 成员包的路径、目标与直接依赖声明。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct WorkspacePackage {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) manifest_path: PathBuf,
    pub(crate) directory: PathBuf,
    pub(crate) targets: Vec<PathBuf>,
    pub(crate) dependencies: Vec<DeclaredDependency>,
}

/// `Cargo.toml` 中声明的单个直接依赖条目。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DeclaredDependency {
    pub(crate) name: String,
    pub(crate) path: Option<PathBuf>,
    pub(crate) kind: Option<String>,
    pub(crate) optional: bool,
    pub(crate) target: Option<String>,
    pub(crate) rename: Option<String>,
}

impl WorkspaceMetadata {
    /// 按默认工作区 Cargo 执行 `cargo metadata --locked --no-deps --format-version 1`。
    pub(crate) fn load_no_deps(project: &Project) -> Result<Self> {
        let mut cargo = project.cargo();
        Self::load_no_deps_with(&mut cargo)
    }

    /// 使用调用方指定的 Cargo 命令加载并解析 `--no-deps` 元数据。
    pub(crate) fn load_no_deps_with(cargo: &mut Command) -> Result<Self> {
        let raw = load_raw_with(cargo, "--no-deps")?;
        parse_workspace_metadata(&raw).map_err(Into::into)
    }

    /// 识别指定成员对其他 workspace 成员的路径依赖（按成员包名与规范化路径匹配）。
    pub(crate) fn workspace_dependencies<'a>(
        &'a self,
        package: &'a WorkspacePackage,
    ) -> Vec<&'a str> {
        let member_dirs: BTreeMap<&str, PathBuf> = self
            .packages
            .iter()
            .map(|member| {
                (
                    member.name.as_str(),
                    paths::normalize_path(&member.directory),
                )
            })
            .collect();
        let mut result = Vec::new();
        for dependency in &package.dependencies {
            let Some(member_dir) = member_dirs.get(dependency.name.as_str()) else {
                continue;
            };
            if dependency
                .path
                .as_deref()
                .is_some_and(|path| paths::normalize_path(path) == *member_dir)
            {
                result.push(dependency.name.as_str());
            }
        }
        result
    }
}

/// 执行指定 scope（如 `--no-deps` 或 `--all-features`）的 `cargo metadata` 并返回原始 JSON。
pub(crate) fn load_raw(project: &Project, scope: &str) -> Result<Value> {
    let mut cargo = project.cargo();
    load_raw_with(&mut cargo, scope)
}

fn load_raw_with(cargo: &mut Command, scope: &str) -> Result<Value> {
    let output =
        command::output(cargo.args(["metadata", "--locked", scope, "--format-version", "1"]))?;
    serde_json::from_slice(&output.stdout)
        .map_err(|error| format!("无法读取 Cargo 元数据：{error}").into())
}

/// 纯函数解析 `cargo metadata --format-version 1` JSON 中的 workspace 成员。
pub(crate) fn parse_workspace_metadata(
    metadata: &Value,
) -> std::result::Result<WorkspaceMetadata, String> {
    let mut member_ids = required_array(metadata, "workspace_members")?
        .iter()
        .map(|id| {
            id.as_str()
                .ok_or_else(|| "workspace member id 不是字符串".to_owned())
        })
        .collect::<std::result::Result<BTreeSet<_>, _>>()?;

    let mut packages = Vec::new();
    for package in required_array(metadata, "packages")? {
        let id = required_string(package, "id")?;
        if !member_ids.remove(id) {
            continue;
        }
        let name = required_string(package, "name")?;
        let manifest = required_string(package, "manifest_path")?;
        let directory = Path::new(manifest)
            .parent()
            .ok_or_else(|| format!("{name} 的 manifest 缺少父目录：{manifest}"))?
            .to_path_buf();

        let targets = parse_targets(package)?;
        let dependencies = parse_dependencies(package)?;

        packages.push(WorkspacePackage {
            id: id.to_owned(),
            name: name.to_owned(),
            manifest_path: PathBuf::from(manifest),
            directory,
            targets,
            dependencies,
        });
    }

    if let Some(missing) = member_ids.first() {
        return Err(format!("workspace member 在 packages 中缺失：{missing}"));
    }

    Ok(WorkspaceMetadata { packages })
}

fn parse_targets(package: &Value) -> std::result::Result<Vec<PathBuf>, String> {
    let Some(raw_targets) = package.get("targets") else {
        return Ok(Vec::new());
    };
    let targets = raw_targets
        .as_array()
        .ok_or_else(|| "metadata 字段 targets 不是数组".to_owned())?;
    targets
        .iter()
        .map(|target| required_string(target, "src_path").map(PathBuf::from))
        .collect()
}

fn parse_dependencies(package: &Value) -> std::result::Result<Vec<DeclaredDependency>, String> {
    let Some(raw_dependencies) = package.get("dependencies") else {
        return Ok(Vec::new());
    };
    let dependencies = raw_dependencies
        .as_array()
        .ok_or_else(|| "metadata 字段 dependencies 不是数组".to_owned())?;
    dependencies
        .iter()
        .map(|dependency| {
            let name = required_string(dependency, "name")?.to_owned();
            let path = dependency
                .get("path")
                .and_then(Value::as_str)
                .map(PathBuf::from);
            let kind = dependency
                .get("kind")
                .and_then(Value::as_str)
                .map(str::to_owned);
            let optional = dependency
                .get("optional")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let target = dependency
                .get("target")
                .and_then(Value::as_str)
                .map(str::to_owned);
            let rename = dependency
                .get("rename")
                .and_then(Value::as_str)
                .map(str::to_owned);
            Ok(DeclaredDependency {
                name,
                path,
                kind,
                optional,
                target,
                rename,
            })
        })
        .collect()
}

pub(crate) fn required_array<'a>(
    value: &'a Value,
    key: &str,
) -> std::result::Result<&'a [Value], String> {
    value
        .get(key)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .ok_or_else(|| format!("metadata 字段 {key} 缺失或不是数组"))
}

pub(crate) fn required_string<'a>(
    value: &'a Value,
    key: &str,
) -> std::result::Result<&'a str, String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("metadata 字段 {key} 缺失或不是字符串"))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use serde_json::json;

    use super::parse_workspace_metadata;

    #[test]
    fn parses_workspace_members_targets_and_internal_dependencies() -> Result<(), String> {
        let raw = json!({
            "workspace_members": [
                "path+file:///repo/crates/core#core@0.1.0",
                "path+file:///repo/crates/app#app@0.1.0"
            ],
            "packages": [
                {
                    "id": "path+file:///repo/crates/core#core@0.1.0",
                    "name": "core",
                    "manifest_path": "/repo/crates/core/Cargo.toml",
                    "targets": [
                        { "src_path": "/repo/crates/core/src/lib.rs" }
                    ],
                    "dependencies": []
                },
                {
                    "id": "path+file:///repo/crates/app#app@0.1.0",
                    "name": "app",
                    "manifest_path": "/repo/crates/app/Cargo.toml",
                    "targets": [
                        { "src_path": "/repo/crates/app/src/main.rs" },
                        { "src_path": "/repo/.githooks/hooks.rs" }
                    ],
                    "dependencies": [
                        {
                            "name": "core",
                            "path": "/repo/crates/app/../core",
                            "kind": null,
                            "optional": false,
                            "target": null,
                            "rename": null
                        },
                        {
                            "name": "core",
                            "path": "/elsewhere/core",
                            "kind": "dev",
                            "optional": false,
                            "target": null,
                            "rename": "external_core"
                        },
                        {
                            "name": "serde",
                            "path": null,
                            "kind": null,
                            "optional": true,
                            "target": "cfg(unix)",
                            "rename": null
                        }
                    ]
                },
                {
                    "id": "registry+https://github.com/rust-lang/crates.io-index#serde@1.0.0",
                    "name": "serde",
                    "manifest_path": "/cache/serde/Cargo.toml",
                    "targets": [],
                    "dependencies": []
                }
            ]
        });

        let workspace = parse_workspace_metadata(&raw)?;
        assert_eq!(workspace.packages.len(), 2);

        let app = &workspace.packages[1];
        assert_eq!(app.name, "app");
        assert_eq!(app.directory, PathBuf::from("/repo/crates/app"));
        assert_eq!(
            app.targets,
            vec![
                PathBuf::from("/repo/crates/app/src/main.rs"),
                PathBuf::from("/repo/.githooks/hooks.rs"),
            ]
        );
        assert_eq!(workspace.workspace_dependencies(app), vec!["core"]);
        Ok(())
    }

    #[test]
    fn rejects_missing_workspace_member_or_required_fields() {
        let missing_member = json!({
            "workspace_members": ["missing#0.1.0"],
            "packages": []
        });
        let error = parse_workspace_metadata(&missing_member)
            .err()
            .unwrap_or_default();
        assert!(
            error.contains("workspace member 在 packages 中缺失"),
            "实际错误：{error}"
        );

        let missing_packages = json!({
            "workspace_members": []
        });
        let error = parse_workspace_metadata(&missing_packages)
            .err()
            .unwrap_or_default();
        assert!(
            error.contains("metadata 字段 packages 缺失或不是数组"),
            "实际错误：{error}"
        );
    }
}
