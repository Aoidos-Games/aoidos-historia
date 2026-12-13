//! 复用 `aoidos-xtask::layering` 检查 workspace 分层，并补充本仓专属的桌面/工坊约束。

use aoidos_xtask::layering::{LayerSpec, LayeringPolicy};

use crate::command;
use crate::metadata::{self, DeclaredDependency, WorkspaceMetadata};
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
        allowed: &["historia-luau"],
        zero_required_dependencies: false,
    },
];

const POLICY: LayeringPolicy = LayeringPolicy {
    layers: LAYERS,
    forbidden_engine_prefixes: &["bevy"],
    max_engine_free_rank: 3,
    engine_adapters: &["historia-bevy"],
    forbidden_product_prefixes: &["historia-"],
};

pub(crate) fn check(project: &Project) -> crate::Result {
    aoidos_xtask::layering::check_locked(project.kit(), &POLICY)?;
    let metadata = metadata::load_no_deps(project)?;
    validate_historia_rules(&metadata).map_err(|error| format!("Cargo 分层检查失败：\n{error}"))?;
    if metadata
        .packages
        .iter()
        .any(|package| package.name == "historia-bevy")
    {
        validate_default_desktop(project)?;
    }
    Ok(())
}

fn validate_historia_rules(metadata: &WorkspaceMetadata) -> Result<(), String> {
    let mut violations = Vec::new();
    for package in &metadata.packages {
        if package.name != "historia-bevy" {
            continue;
        }
        for dependency in &package.dependencies {
            if dependency.name == "historia-workshop"
                && (!dependency.optional || dependency.kind.is_some())
            {
                let description = dependency_description(dependency);
                violations.push(format!(
                    "禁止的直接依赖：historia-bevy (L4) -> historia-workshop（{description}）：桌面的工坊依赖必须是可选普通依赖"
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
