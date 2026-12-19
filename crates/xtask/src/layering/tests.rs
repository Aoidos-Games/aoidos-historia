#![allow(clippy::expect_used, reason = "拒绝用例需要断言并检查错误")]

use serde_json::{Value, json};
use yuki_xtask::layering::{LayerSpec, LayeringPolicy, validate_metadata};

use super::{POLICY, validate_historia_rules};
use crate::metadata::parse_workspace_metadata;

fn member(name: &str, dependencies: &[Value]) -> Value {
    json!({
        "id": format!("path+file:///repo/crates/{name}#{name}@0.1.0"),
        "name": name,
        "manifest_path": format!("/repo/crates/{name}/Cargo.toml"),
        "dependencies": dependencies,
    })
}

fn dependency(name: &str) -> Value {
    json!({
        "name": name,
        "path": format!("/repo/crates/{name}"),
        "kind": null,
        "optional": false,
        "target": null,
        "rename": null,
    })
}

fn metadata(packages: &[Value]) -> Value {
    json!({
        "packages": packages,
        "workspace_members": packages.iter().map(|package| &package["id"]).collect::<Vec<_>>(),
    })
}

fn validate_cargo_metadata(graph: &Value, policy: &LayeringPolicy) -> Result<(), String> {
    let parsed = parse_workspace_metadata(graph)?;
    let mut violations = Vec::new();
    if let Err(error) = validate_historia_rules(&parsed) {
        violations.push(error);
    }
    if let Err(error) = validate_metadata(parsed, policy) {
        violations.push(error);
    }
    if violations.is_empty() {
        Ok(())
    } else {
        Err(violations.join("\n"))
    }
}

#[test]
fn accepts_each_registered_downward_edge() {
    let mut alias = dependency("historia-luau");
    alias["rename"] = json!("script_host");
    let mut workshop = dependency("historia-workshop");
    workshop["optional"] = json!(true);
    let graph = metadata(&[
        member("historia-core", &[]),
        member("historia-luau", &[dependency("historia-core")]),
        member(
            "historia-workshop",
            &[dependency("historia-core"), dependency("historia-luau")],
        ),
        member(
            "historia-bevy",
            &[
                dependency("historia-core"),
                dependency("historia-luau"),
                workshop,
            ],
        ),
        member("xtask", &[alias]),
    ]);

    assert_eq!(validate_cargo_metadata(&graph, &POLICY), Ok(()));
}

#[test]
fn allows_bevy_only_in_registered_adapters_and_matches_real_package_names() {
    let registry_bevy = json!({ "name": "bevy", "rename": "display" });
    let bevy_ui = dependency("bevy_ui");
    let named_bevy = json!({ "name": "serde", "rename": "bevy" });
    let graph = metadata(&[
        member("historia-core", &[named_bevy]),
        member("historia-bevy", &[registry_bevy.clone(), bevy_ui.clone()]),
    ]);
    assert_eq!(validate_cargo_metadata(&graph, &POLICY), Ok(()));

    let mut windows_build = bevy_ui.clone();
    windows_build["kind"] = json!("build");
    windows_build["optional"] = json!(true);
    windows_build["target"] = json!("cfg(windows)");
    windows_build["rename"] = json!("display-ui");
    let mut dev = bevy_ui;
    dev["kind"] = json!("dev");
    let graph = metadata(&[
        member("historia-core", &[registry_bevy]),
        member("historia-workshop", &[windows_build]),
        member("xtask", &[dev]),
    ]);

    let mut errors = Vec::new();
    if let Err(err) = validate_cargo_metadata(&graph, &POLICY) {
        errors.push(err);
    }
    let parsed =
        crate::metadata::parse_workspace_metadata(&graph).expect("fixture metadata should parse");
    if let Err(err) = validate_historia_rules(&parsed) {
        errors.push(err);
    }
    let error = errors.join("\n");
    for diagnostic in [
        "historia-core (L1) -> bevy（normal, rename = display）",
        "historia-workshop (L3) -> bevy_ui（build, optional, target = cfg(windows), rename = display-ui）",
        "xtask -> bevy_ui（dev）",
    ] {
        assert!(
            error.contains(diagnostic),
            "缺少 {diagnostic}，实际：{error}"
        );
    }
}

#[test]
fn rejects_aoidos_to_historia_even_if_registered_or_external() {
    const TEST_POLICY: LayeringPolicy = LayeringPolicy {
        layers: &[
            LayerSpec {
                package: "historia-core",
                rank: 1,
                allowed: &[],
                zero_required_dependencies: false,
            },
            LayerSpec {
                package: "aoidos-game",
                rank: 2,
                allowed: &["historia-core"],
                zero_required_dependencies: false,
            },
        ],
        forbidden_engine_prefixes: &["bevy"],
        max_engine_free_rank: 3,
        forbidden_product_prefixes: &["historia-"],
    };
    let local = dependency("historia-core");
    let mut external = local.clone();
    external["path"] = json!("/elsewhere/historia-core");
    external["kind"] = json!("build");
    external["optional"] = json!(true);
    external["target"] = json!("cfg(unix)");
    let registry = json!({"name": "historia-script", "kind": "dev", "rename": "script"});
    let graph = metadata(&[
        member("historia-core", &[]),
        member("aoidos-game", &[local, external, registry]),
    ]);

    let mut errors = Vec::new();
    if let Err(err) = validate_cargo_metadata(&graph, &TEST_POLICY) {
        errors.push(err);
    }
    let parsed =
        crate::metadata::parse_workspace_metadata(&graph).expect("fixture metadata should parse");
    if let Err(err) = validate_historia_rules(&parsed) {
        errors.push(err);
    }
    let error = errors.join("\n");
    for diagnostic in [
        "aoidos-game -> historia-core（normal）",
        "aoidos-game -> historia-core（build, optional, target = cfg(unix)）",
        "aoidos-game -> historia-script（dev, rename = script）",
    ] {
        assert!(
            error.contains(diagnostic),
            "缺少 {diagnostic}，实际：{error}"
        );
    }
}

#[test]
fn requires_optional_desktop_workshop_dependency_and_rejects_other_consumers() {
    let mut dev_optional = dependency("historia-workshop");
    dev_optional["optional"] = json!(true);
    dev_optional["kind"] = json!("dev");
    let graph = metadata(&[
        member("historia-workshop", &[]),
        member(
            "historia-bevy",
            &[dependency("historia-workshop"), dev_optional],
        ),
        member("xtask", &[dependency("historia-workshop")]),
    ]);

    let error =
        validate_cargo_metadata(&graph, &POLICY).expect_err("应拒绝未登记、必选或非普通的工坊依赖");
    for diagnostic in [
        "historia-bevy (L4) -> historia-workshop（normal）：桌面的工坊依赖必须是可选普通依赖",
        "historia-bevy (L4) -> historia-workshop（dev, optional）：桌面的工坊依赖必须是可选普通依赖",
        "xtask (L5) -> historia-workshop (L3)（normal）：依赖边未登记",
    ] {
        assert!(
            error.contains(diagnostic),
            "缺少 {diagnostic}，实际：{error}"
        );
    }
}
