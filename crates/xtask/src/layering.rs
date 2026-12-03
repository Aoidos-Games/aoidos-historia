//! 使用 Cargo 元数据检查 workspace 的直接依赖边。

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde_json::Value;

use crate::{command, paths::Project};

#[cfg(test)]
mod tests;

struct Layer {
    package: &'static str,
    rank: u8,
    allowed: &'static [&'static str],
}

// 与 ai-docs/standards/layering.md 的允许边一同维护。
const LAYERS: &[Layer] = &[
    Layer {
        package: "historia-core",
        rank: 1,
        allowed: &[],
    },
    Layer {
        package: "historia-luau",
        rank: 2,
        allowed: &["historia-core"],
    },
    Layer {
        package: "historia-bevy",
        rank: 3,
        allowed: &["historia-core", "historia-luau"],
    },
    Layer {
        package: "xtask",
        rank: 4,
        allowed: &["historia-luau"],
    },
];

struct Member<'a> {
    layer: &'a Layer,
    directory: &'a Path,
    dependencies: &'a [Value],
}

pub(crate) fn check(project: &Project) -> crate::Result {
    let metadata = cargo_metadata(project, "--no-deps")?;
    let validate = |error| format!("Cargo 分层检查失败：\n{error}");
    let members = workspace_members(&metadata, LAYERS).map_err(validate)?;
    if validate_declared_edges(&members).map_err(validate)? {
        let resolved = cargo_metadata(project, "--all-features")?;
        validate_resolved_edges(&members, &resolved).map_err(validate)?;
    }
    Ok(())
}

fn cargo_metadata(project: &Project, scope: &str) -> crate::Result<Value> {
    let output = command::output(project.cargo().args([
        "metadata",
        "--locked",
        scope,
        "--format-version",
        "1",
    ]))?;
    serde_json::from_slice(&output.stdout)
        .map_err(|error| format!("无法读取 Cargo 元数据：{error}").into())
}

fn workspace_members<'a>(
    metadata: &'a Value,
    layers: &'a [Layer],
) -> Result<BTreeMap<&'a str, Member<'a>>, String> {
    let mut member_ids = required_array(metadata, "workspace_members")?
        .iter()
        .map(|id| {
            id.as_str()
                .ok_or_else(|| "workspace member id 不是字符串".to_owned())
        })
        .collect::<Result<BTreeSet<_>, _>>()?;

    let mut members = BTreeMap::new();
    for package in required_array(metadata, "packages")? {
        let id = required_string(package, "id")?;
        if !member_ids.remove(id) {
            continue;
        }
        let name = required_string(package, "name")?;
        let manifest = required_string(package, "manifest_path")?;
        let directory = Path::new(manifest)
            .parent()
            .ok_or_else(|| format!("{name} 的 manifest 缺少父目录：{manifest}"))?;
        let layer = layers
            .iter()
            .find(|layer| layer.package == name)
            .ok_or_else(|| format!("workspace crate 未登记分层：{name}（{manifest}）"))?;
        let dependencies = required_array(package, "dependencies")?;
        members.insert(
            id,
            Member {
                layer,
                directory,
                dependencies,
            },
        );
    }
    if let Some(missing) = member_ids.first() {
        return Err(format!("workspace member 在 packages 中缺失：{missing}"));
    }
    Ok(members)
}

// 直接声明保留 Cargo 解析器可能省去的依赖边，如未启用的可选依赖。
fn validate_declared_edges(members: &BTreeMap<&str, Member<'_>>) -> Result<bool, String> {
    let mut resolve_needed = false;
    let mut violations = Vec::new();
    for source in members.values() {
        for dependency in source.dependencies {
            // Cargo 的 name 是实际包名，重命名只记录在 rename 字段。
            let name = required_string(dependency, "name")?;
            let Some(destination) = members.values().find(|member| member.layer.package == name)
            else {
                continue;
            };
            let Some(path) = dependency.get("path").and_then(Value::as_str) else {
                // 同名的注册表或 Git 声明可能经 Cargo 补丁解析为 workspace 包。
                resolve_needed = true;
                continue;
            };
            if Path::new(path) == destination.directory
                && let Some(violation) = edge_violation(
                    source.layer,
                    destination.layer,
                    dependency,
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
    members: &BTreeMap<&str, Member<'_>>,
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
                let declaration = source.dependencies.iter().find(|declaration| {
                    declaration["name"] == destination.layer.package
                        && declaration["kind"] == kind["kind"]
                        && declaration["target"] == kind["target"]
                        && declaration["rename"]
                            .as_str()
                            .is_none_or(|name| name.replace('-', "_") == alias)
                });
                if let Some(violation) =
                    edge_violation(source.layer, destination.layer, kind, declaration)
                {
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

fn edge_violation(
    source: &Layer,
    destination: &Layer,
    kind: &Value,
    declaration: Option<&Value>,
) -> Option<String> {
    let reason = if source.rank <= destination.rank {
        "依赖必须指向严格更低的等级"
    } else if !source.allowed.contains(&destination.package) {
        "依赖边未登记"
    } else {
        return None;
    };
    let mut description = kind["kind"].as_str().unwrap_or("normal").to_owned();
    if declaration.is_some_and(|value| value["optional"] == true) {
        description.push_str(", optional");
    }
    if let Some(target) = kind["target"].as_str() {
        description.push_str(", target = ");
        description.push_str(target);
    }
    if let Some(alias) = declaration.and_then(|value| value["rename"].as_str()) {
        description.push_str(", rename = ");
        description.push_str(alias);
    }
    Some(format!(
        "禁止的 workspace 依赖边：{} (L{}) -> {} (L{})（{description}）：{reason}",
        source.package, source.rank, destination.package, destination.rank,
    ))
}

fn required_array<'a>(value: &'a Value, key: &str) -> Result<&'a [Value], String> {
    value
        .get(key)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .ok_or_else(|| format!("metadata 字段 {key} 缺失或不是数组"))
}

fn required_string<'a>(value: &'a Value, key: &str) -> Result<&'a str, String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("metadata 字段 {key} 缺失或不是字符串"))
}
