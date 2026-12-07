#![allow(clippy::expect_used, reason = "拒绝用例需要断言并检查错误")]

use serde_json::{Value, json};

use super::{LAYERS, Layer, validate_declared_edges, validate_resolved_edges, workspace_members};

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

fn validate_cargo_metadata(graph: &Value, layers: &[Layer]) -> Result<bool, String> {
    validate_declared_edges(&workspace_members(graph, layers)?)
}

fn resolved_edge(source: &Value, target: &Value, name: &str, declaration: &Value) -> Value {
    json!({"resolve": {"nodes": [{
        "id": source["id"],
        "deps": [{
            "name": name,
            "pkg": target,
            "dep_kinds": [{"kind": declaration["kind"], "target": declaration["target"]}],
        }],
    }]}})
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

    assert_eq!(validate_cargo_metadata(&graph, LAYERS), Ok(false));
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
    assert_eq!(validate_cargo_metadata(&graph, LAYERS), Ok(false));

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

    let error = validate_cargo_metadata(&graph, LAYERS).expect_err("应拒绝适配器之外的 Bevy 依赖");
    for diagnostic in [
        "historia-core (L1) -> bevy（normal, rename = display）",
        "historia-workshop (L3) -> bevy_ui（build, optional, target = cfg(windows), rename = display-ui）",
        "xtask (L5) -> bevy_ui（dev）",
    ] {
        assert!(
            error.contains(diagnostic),
            "缺少 {diagnostic}，实际：{error}"
        );
    }
}

#[test]
fn rejects_aoidos_to_historia_even_if_registered_or_external() {
    let layers = &[
        Layer {
            package: "historia-core",
            rank: 1,
            allowed: &[],
        },
        Layer {
            package: "aoidos-game",
            rank: 2,
            allowed: &["historia-core"],
        },
    ];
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

    let error = validate_cargo_metadata(&graph, layers).expect_err("应拒绝旧命名空间对新包的依赖");
    assert!(error.contains("aoidos-game (L2) -> historia-core（normal）"));
    assert!(
        error.contains("aoidos-game (L2) -> historia-core（build, optional, target = cfg(unix)）")
    );
    assert!(error.contains("aoidos-game (L2) -> historia-script（dev, rename = script）"));
}

#[test]
fn requires_optional_desktop_workshop_dependency_and_rejects_other_consumers() {
    let graph = metadata(&[
        member("historia-workshop", &[]),
        member("historia-bevy", &[dependency("historia-workshop")]),
        member("xtask", &[dependency("historia-workshop")]),
    ]);

    let error = validate_cargo_metadata(&graph, LAYERS).expect_err("应拒绝未登记或必选的工坊依赖");
    assert!(error.contains(
        "historia-bevy (L4) -> historia-workshop（normal）：桌面的工坊依赖必须是可选普通依赖"
    ));
    assert!(error.contains("xtask (L5) -> historia-workshop (L3)（normal）：依赖边未登记"));
}

#[test]
fn ignores_external_dependencies_with_workspace_names() {
    let mut registry = dependency("historia-core");
    registry["path"] = Value::Null;
    let mut local = dependency("historia-bevy");
    local["path"] = json!("/elsewhere/historia-bevy");
    let xtask = member("xtask", &[registry.clone(), local]);
    let resolved = resolved_edge(
        &xtask,
        &json!("registry+https://github.com/rust-lang/crates.io-index#historia-core@0.1.0"),
        "historia_core",
        &registry,
    );
    let graph = metadata(&[
        member("historia-core", &[]),
        member("historia-bevy", &[]),
        xtask,
    ]);
    let members = workspace_members(&graph, LAYERS).expect("夹具元数据应有效");

    assert_eq!(validate_declared_edges(&members), Ok(true));
    assert_eq!(validate_resolved_edges(&members, &resolved), Ok(()));
}

#[test]
fn rejects_a_registry_declaration_patched_to_a_workspace_member() {
    let mut declaration = dependency("historia-bevy");
    declaration["path"] = Value::Null;
    declaration["rename"] = json!("display-engine");
    declaration["kind"] = json!("build");
    declaration["target"] = json!("cfg(windows)");
    declaration["optional"] = json!(true);
    let core = member("historia-core", std::slice::from_ref(&declaration));
    let bevy = member("historia-bevy", &[]);
    let resolved = resolved_edge(&core, &bevy["id"], "display_engine", &declaration);
    let graph = metadata(&[core, bevy]);
    let members = workspace_members(&graph, LAYERS).expect("夹具元数据应有效");

    assert_eq!(validate_declared_edges(&members), Ok(true));
    let error =
        validate_resolved_edges(&members, &resolved).expect_err("应拒绝经补丁引入的反向依赖");
    assert!(error.contains("historia-core (L1) -> historia-bevy (L4)"));
    assert!(error.contains("build, optional, target = cfg(windows), rename = display-engine"));
}

#[test]
fn rejects_renamed_reverse_dev_dependency() {
    let mut reverse = dependency("historia-luau");
    reverse["rename"] = json!("script_host");
    reverse["kind"] = json!("dev");
    let graph = metadata(&[
        member("historia-core", &[reverse]),
        member("historia-luau", &[]),
    ]);

    let error = validate_cargo_metadata(&graph, LAYERS).expect_err("应拒绝反向开发依赖");
    assert!(error.contains("historia-core (L1) -> historia-luau (L2)"));
    assert!(error.contains("dev, rename = script_host"));
}

#[test]
fn rejects_optional_platform_dependency() {
    let mut reverse = dependency("historia-bevy");
    reverse["optional"] = json!(true);
    reverse["target"] = json!("cfg(windows)");
    let graph = metadata(&[
        member("historia-bevy", &[]),
        member("historia-luau", &[reverse]),
    ]);

    let error = validate_cargo_metadata(&graph, LAYERS).expect_err("应拒绝可选平台依赖");
    assert!(error.contains("historia-luau (L2) -> historia-bevy (L4)"));
    assert!(error.contains("normal, optional, target = cfg(windows)"));
}

#[test]
fn rejects_unlisted_downward_build_dependency() {
    let mut build = dependency("historia-core");
    build["kind"] = json!("build");
    let graph = metadata(&[member("historia-core", &[]), member("xtask", &[build])]);

    let error = validate_cargo_metadata(&graph, LAYERS).expect_err("应拒绝未登记的下行边");
    assert!(error.contains("xtask (L5) -> historia-core (L1)"));
    assert!(error.contains("build"));
    assert!(error.contains("依赖边未登记"));
}

#[test]
fn rejects_same_rank_even_if_listed() {
    let layers = &[
        Layer {
            package: "first",
            rank: 1,
            allowed: &["second"],
        },
        Layer {
            package: "second",
            rank: 1,
            allowed: &[],
        },
    ];
    let graph = metadata(&[
        member("first", &[dependency("second")]),
        member("second", &[]),
    ]);

    let error = validate_cargo_metadata(&graph, layers).expect_err("应拒绝同级依赖");
    assert!(error.contains("first (L1) -> second (L1)"));
    assert!(error.contains("严格更低"));
}

#[test]
fn rejects_self_dependency() {
    let graph = metadata(&[member("historia-core", &[dependency("historia-core")])]);

    let error = validate_cargo_metadata(&graph, LAYERS).expect_err("应拒绝自依赖");
    assert!(error.contains("historia-core (L1) -> historia-core (L1)"));
}

#[test]
fn rejects_multi_member_cycle() {
    let graph = metadata(&[
        member("historia-core", &[dependency("xtask")]),
        member("historia-luau", &[dependency("historia-core")]),
        member("xtask", &[dependency("historia-luau")]),
    ]);

    let error = validate_cargo_metadata(&graph, LAYERS).expect_err("应拒绝多节点环");
    assert!(error.contains("historia-core (L1) -> xtask (L5)"));
}

#[test]
fn rejects_unknown_workspace_member_without_edges() {
    let graph = metadata(&[member("new-crate", &[])]);

    let error = validate_cargo_metadata(&graph, LAYERS).expect_err("应拒绝未登记的成员");
    assert!(error.contains("workspace crate 未登记分层：new-crate"));
}
