//! 使用 Cargo 元数据检查 workspace 的直接依赖边。

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde_json::Value;

use crate::command;
use crate::metadata::{
    self, DeclaredDependency, WorkspaceMetadata, required_array, required_string,
};
use crate::paths::{self, Project};

#[cfg(test)]
mod tests;

struct Layer {
    package: &'static str,
    rank: u8,
    allowed: &'static [&'static str],
}

const BEVY_ADAPTERS: &[&str] = &["historia-bevy"];

// 与 ai-docs/standards/layering.md 的允许边一同维护。
const LAYERS: &[Layer] = &[
    Layer {
        package: "aoidos-foundation",
        rank: 1,
        allowed: &[],
    },
    Layer {
        package: "aoidos-platform",
        rank: 1,
        allowed: &[],
    },
    Layer {
        package: "historia-core",
        rank: 1,
        allowed: &[],
    },
    Layer {
        package: "historia-luau",
        rank: 2,
        allowed: &["aoidos-platform", "historia-core"],
    },
    Layer {
        package: "historia-workshop",
        rank: 3,
        allowed: &["aoidos-platform", "historia-core", "historia-luau"],
    },
    Layer {
        package: "historia-bevy",
        rank: 4,
        allowed: &[
            "aoidos-foundation",
            "aoidos-platform",
            "historia-core",
            "historia-luau",
            "historia-workshop",
        ],
    },
    Layer {
        package: "xtask",
        rank: 5,
        allowed: &["aoidos-platform", "historia-luau"],
    },
];

struct Member<'a> {
    layer: &'a Layer,
    directory: PathBuf,
    dependencies: Vec<DeclaredDependency>,
}

pub(crate) fn check(project: &Project) -> crate::Result {
    let metadata = WorkspaceMetadata::load_no_deps(project)?;
    let validate = |error| format!("Cargo 分层检查失败：\n{error}");
    let members = map_workspace_members(metadata, LAYERS).map_err(validate)?;
    if validate_declared_edges(&members).map_err(validate)? {
        let resolved = metadata::load_raw(project, "--all-features")?;
        validate_resolved_edges(&members, &resolved).map_err(validate)?;
    }
    if members
        .values()
        .any(|member| member.layer.package == "historia-bevy")
    {
        validate_default_desktop(project)?;
    }
    Ok(())
}

fn validate_default_desktop(project: &Project) -> crate::Result {
    let output = command::output(project.cargo().args([
        "tree",
        "--locked",
        "--color",
        "never",
        "--package",
        "historia-bevy",
        "--edges",
        "normal,build",
        "--prefix",
        "none",
        "--format",
        "{p}",
        "--target",
        "all",
    ]))?;
    let excluded = ["historia-workshop", "aoidos-foundation", "bevy_pbr"];
    let tree = String::from_utf8(output.stdout)?;
    if let Some(package) = tree
        .lines()
        .filter_map(|line| line.split_whitespace().next())
        .find(|package| excluded.contains(package))
    {
        return Err(format!("Cargo 分层检查失败：默认桌面依赖图包含 {package}").into());
    }
    Ok(())
}

#[cfg(test)]
fn workspace_members<'a>(
    raw: &Value,
    layers: &'a [Layer],
) -> Result<BTreeMap<String, Member<'a>>, String> {
    map_workspace_members(metadata::parse_workspace_metadata(raw)?, layers)
}

fn map_workspace_members<'a>(
    metadata: WorkspaceMetadata,
    layers: &'a [Layer],
) -> Result<BTreeMap<String, Member<'a>>, String> {
    let mut members = BTreeMap::new();
    for package in metadata.packages {
        let layer = layers
            .iter()
            .find(|layer| layer.package == package.name)
            .ok_or_else(|| {
                format!(
                    "workspace crate 未登记分层：{}（{}）",
                    package.name,
                    package.manifest_path.display()
                )
            })?;
        members.insert(
            package.id,
            Member {
                layer,
                directory: package.directory,
                dependencies: package.dependencies,
            },
        );
    }
    Ok(members)
}

// 直接声明保留 Cargo 解析器可能省去的依赖边，如未启用的可选依赖。
fn validate_declared_edges(members: &BTreeMap<String, Member<'_>>) -> Result<bool, String> {
    let mut resolve_needed = false;
    let mut violations = Vec::new();
    for source in members.values() {
        for dependency in &source.dependencies {
            // Cargo 的 name 是实际包名，重命名只记录在 rename 字段。
            if let Some(violation) = direct_dependency_violation(source.layer, dependency) {
                violations.push(violation);
                continue;
            }
            let Some(destination) = members
                .values()
                .find(|member| member.layer.package == dependency.name)
            else {
                continue;
            };
            let Some(path) = dependency.path.as_deref() else {
                // 同名的注册表或 Git 声明可能经 Cargo 补丁解析为 workspace 包。
                resolve_needed = true;
                continue;
            };
            if paths::normalize_path(path) == paths::normalize_path(&destination.directory)
                && let Some(violation) = edge_violation(
                    source.layer,
                    destination.layer,
                    dependency.kind.as_deref(),
                    dependency.target.as_deref(),
                    Some(dependency),
                )
            {
                violations.push(violation);
            }
        }
    }
    if violations.is_empty() {
        Ok(resolve_needed)
    } else {
        Err(violations.join("\n"))
    }
}

fn validate_resolved_edges(
    members: &BTreeMap<String, Member<'_>>,
    resolved: &Value,
) -> Result<(), String> {
    let mut violations = Vec::new();
    for node in required_array(&resolved["resolve"], "nodes")? {
        let id = required_string(node, "id")?;
        let Some(source) = members.get(id) else {
            continue;
        };
        for edge in required_array(node, "deps")? {
            let destination_id = required_string(edge, "pkg")?;
            let Some(destination) = members.get(destination_id) else {
                continue;
            };
            let alias = required_string(edge, "name")?;
            for kind in required_array(edge, "dep_kinds")? {
                let kind_name = kind["kind"].as_str();
                let target = kind["target"].as_str();
                let declaration = source.dependencies.iter().find(|declaration| {
                    declaration.name == destination.layer.package
                        && declaration.kind.as_deref() == kind_name
                        && declaration.target.as_deref() == target
                        && declaration
                            .rename
                            .as_deref()
                            .is_none_or(|name| name.replace('-', "_") == alias)
                });
                if let Some(violation) = edge_violation(
                    source.layer,
                    destination.layer,
                    kind_name,
                    target,
                    declaration,
                ) {
                    violations.push(violation);
                }
            }
        }
    }
    if violations.is_empty() {
        Ok(())
    } else {
        Err(violations.join("\n"))
    }
}

fn direct_dependency_violation(source: &Layer, dependency: &DeclaredDependency) -> Option<String> {
    let destination = dependency.name.as_str();
    let reason = if (destination == "bevy" || destination.starts_with("bevy_"))
        && !BEVY_ADAPTERS.contains(&source.package)
    {
        "只有登记的 Bevy 适配器可直接依赖 Bevy"
    } else if source.package.starts_with("aoidos-") && destination.starts_with("historia-") {
        "aoidos-* crate 不得依赖 historia-* crate"
    } else if source.package == "historia-bevy"
        && destination == "historia-workshop"
        && (!dependency.optional || dependency.kind.is_some())
    {
        "桌面的工坊依赖必须是可选普通依赖"
    } else {
        return None;
    };
    let description = dependency_description(
        dependency.kind.as_deref(),
        dependency.target.as_deref(),
        Some(dependency),
    );
    Some(format!(
        "禁止的直接依赖：{} (L{}) -> {destination}（{description}）：{reason}",
        source.package, source.rank,
    ))
}

fn edge_violation(
    source: &Layer,
    destination: &Layer,
    kind: Option<&str>,
    target: Option<&str>,
    declaration: Option<&DeclaredDependency>,
) -> Option<String> {
    let reason = if source.rank <= destination.rank {
        "依赖必须指向严格更低的等级"
    } else if !source.allowed.contains(&destination.package) {
        "依赖边未登记"
    } else {
        return None;
    };
    let description = dependency_description(kind, target, declaration);
    Some(format!(
        "禁止的 workspace 依赖边：{} (L{}) -> {} (L{})（{description}）：{reason}",
        source.package, source.rank, destination.package, destination.rank,
    ))
}

fn dependency_description(
    kind: Option<&str>,
    target: Option<&str>,
    declaration: Option<&DeclaredDependency>,
) -> String {
    let mut description = kind.unwrap_or("normal").to_owned();
    if declaration.is_some_and(|value| value.optional) {
        description.push_str(", optional");
    }
    if let Some(target) = target {
        description.push_str(", target = ");
        description.push_str(target);
    }
    if let Some(alias) = declaration.and_then(|value| value.rename.as_deref()) {
        description.push_str(", rename = ");
        description.push_str(alias);
    }
    description
}
