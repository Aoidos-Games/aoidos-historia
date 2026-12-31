//! 复用 `yuki-xtask::layering` 检查 workspace 分层，并补充本仓专属的桌面/工坊约束。

use std::collections::BTreeMap;

use serde_json::Value;
use yuki_xtask::layering::{LayerSpec, LayeringPolicy};

use crate::command;
use crate::metadata::{DeclaredDependency, WorkspaceMetadata};
use crate::paths::Project;

#[cfg(test)]
mod tests;

// 与 ai-docs/standards/layering.md 的允许边一同维护。
const LAYERS: &[LayerSpec] = &[
    LayerSpec {
        package: "historia-core",
        rank: 1,
        allowed: &[],
        zero_required_dependencies: false,
    },
    LayerSpec {
        package: "historia-luau",
        rank: 2,
        allowed: &["historia-core"],
        zero_required_dependencies: false,
    },
    LayerSpec {
        package: "historia-workshop",
        rank: 3,
        allowed: &["historia-core", "historia-luau"],
        zero_required_dependencies: false,
    },
    LayerSpec {
        package: "historia-bevy",
        rank: 4,
        allowed: &["historia-core", "historia-luau", "historia-workshop"],
        zero_required_dependencies: false,
    },
    LayerSpec {
        package: "xtask",
        rank: 5,
        allowed: &["historia-core", "historia-luau"],
        zero_required_dependencies: false,
    },
];

const POLICY: LayeringPolicy = LayeringPolicy {
    layers: LAYERS,
    forbidden_engine_prefixes: &["bevy"],
    max_engine_free_rank: 3,
    forbidden_product_prefixes: &["historia-"],
};

pub(crate) fn check(project: &Project) -> crate::Result {
    let resolved = yuki_xtask::metadata::load_resolved_locked(project.kit())?;
    let workspace = yuki_xtask::metadata::parse_workspace_metadata(&resolved)?;
    yuki_xtask::layering::validate_metadata_with_resolved(&workspace, &resolved, &POLICY)
        .map_err(|error| format!("Cargo 分层检查失败：\n{error}"))?;
    validate_kit_sources(&resolved).map_err(|error| format!("Cargo 分层检查失败：\n{error}"))?;
    validate_historia_rules(&workspace)
        .map_err(|error| format!("Cargo 分层检查失败：\n{error}"))?;
    if workspace
        .packages
        .iter()
        .any(|package| package.name == "historia-bevy")
    {
        validate_default_desktop(project)?;
    }
    Ok(())
}

// 直接依赖和传递依赖必须复用同一个 Cargo 来源，否则同名类型和缓存会分裂。
fn validate_kit_sources(resolved: &Value) -> Result<(), String> {
    let packages = resolved["packages"]
        .as_array()
        .ok_or_else(|| "Cargo 元数据缺少 packages 数组".to_owned())?;
    for (repository, names) in [
        (
            "https://github.com/Aoidos-Games/aoidos-kit",
            ["aoidos-platform", "aoidos-foundation"].as_slice(),
        ),
        (
            "https://github.com/Yuki-Nagori/yuki-kit",
            // 工具、平台和性能包必须来自同一锁定提交。
            ["yuki-platform", "yuki-xtask", "yuki-perf"].as_slice(),
        ),
    ] {
        let mut sources = BTreeMap::new();
        for package in packages {
            let Some(name) = package["name"].as_str().filter(|name| names.contains(name)) else {
                continue;
            };
            let source = package["source"].as_str().unwrap_or("本地路径");
            if git_repository(source) != Some(repository) {
                return Err(format!(
                    "{name} 的来源为 {source}，应统一从 {repository} 解析，请检查直接和传递依赖"
                ));
            }
            if let Some(previous) = sources.insert(name, source)
                && previous != source
            {
                return Err(format!(
                    "{name} 的直接依赖和传递依赖来源不同（{previous}、{source}），请统一 rev 并更新锁文件"
                ));
            }
        }

        let first = names[0];
        let first_source = sources
            .get(first)
            .ok_or_else(|| format!("{first} 未从 {repository} 解析，请检查依赖声明和锁文件"))?;
        for name in &names[1..] {
            let source = sources
                .get(name)
                .ok_or_else(|| format!("{name} 未从 {repository} 解析，请检查依赖声明和锁文件"))?;
            if source != first_source {
                return Err(format!(
                    "{first}/{name} 的来源不同（{first_source}、{source}），请统一完整 rev/commit 并更新锁文件"
                ));
            }
        }
    }
    Ok(())
}

fn git_repository(source: &str) -> Option<&str> {
    let repository = source.strip_prefix("git+")?.split(['?', '#']).next()?;
    Some(repository.strip_suffix(".git").unwrap_or(repository))
}

fn validate_historia_rules(metadata: &WorkspaceMetadata) -> Result<(), String> {
    let mut violations = Vec::new();
    for package in &metadata.packages {
        for dependency in &package.dependencies {
            if package.name.starts_with("historia-") {
                let allowed = match dependency.name.as_str() {
                    "yuki-xtask" | "yuki-perf" => false,
                    "yuki-platform" => {
                        matches!(
                            package.name.as_str(),
                            "historia-luau" | "historia-workshop" | "historia-bevy"
                        ) && dependency.kind.as_deref() == Some("dev")
                    }
                    _ => true,
                };
                if !allowed {
                    violations.push(format!(
                        "禁止的直接依赖：{} -> {}（{}）：产品层仅允许 L2 至 L4 在开发依赖中直接引用 yuki-platform",
                        package.name,
                        dependency.name,
                        dependency_description(dependency)
                    ));
                }
            }
            if package.name == "historia-bevy"
                && dependency.name == "historia-workshop"
                && (!dependency.optional || dependency.kind.is_some())
            {
                let description = dependency_description(dependency);
                violations.push(format!(
                    "禁止的直接依赖：historia-bevy (L4) -> historia-workshop（{description}）：桌面的工坊依赖必须是可选普通依赖"
                ));
            }
            if package.name != "historia-bevy"
                && (dependency.name == "bevy" || dependency.name.starts_with("bevy_"))
            {
                let description = dependency_description(dependency);
                violations.push(format!(
                    "禁止的直接依赖：{} -> {}（{description}）：仅允许 historia-bevy 依赖 Bevy",
                    package.name, dependency.name
                ));
            }
            if package.name.starts_with("aoidos-") && dependency.name.starts_with("historia-") {
                let description = dependency_description(dependency);
                violations.push(format!(
                    "禁止的直接依赖：{} -> {}（{description}）：aoidos-* 禁止反向依赖 historia-*",
                    package.name, dependency.name
                ));
            }
        }
    }
    if violations.is_empty() {
        Ok(())
    } else {
        Err(violations.join("\n"))
    }
}

fn dependency_description(declaration: &DeclaredDependency) -> String {
    let mut description = declaration.kind.as_deref().unwrap_or("normal").to_owned();
    if declaration.optional {
        description.push_str(", optional");
    }
    if let Some(target) = declaration.target.as_deref() {
        description.push_str(", target = ");
        description.push_str(target);
    }
    if let Some(alias) = declaration.rename.as_deref() {
        description.push_str(", rename = ");
        description.push_str(alias);
    }
    description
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
    validate_default_tree(&String::from_utf8(output.stdout)?)
}

fn validate_default_tree(tree: &str) -> crate::Result {
    let excluded = [
        "historia-workshop",
        "aoidos-foundation",
        "bevy_pbr",
        "yuki-xtask",
        "yuki-perf",
    ];
    if let Some(package) = tree
        .lines()
        .filter_map(|line| line.split_whitespace().next())
        .find(|package| excluded.contains(package))
    {
        return Err(format!("Cargo 分层检查失败：默认桌面依赖图包含 {package}").into());
    }
    Ok(())
}
