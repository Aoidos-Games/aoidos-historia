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
    let graph = metadata(&[
        member("historia-core", &[]),
        member("historia-luau", &[dependency("historia-core")]),
        member(
            "historia-bevy",
            &[dependency("historia-core"), dependency("historia-luau")],
        ),
        member("xtask", &[alias]),
    ]);

    assert_eq!(validate_cargo_metadata(&graph, LAYERS), Ok(false));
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
    assert!(error.contains("historia-core (L1) -> historia-bevy (L3)"));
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
    assert!(error.contains("historia-luau (L2) -> historia-bevy (L3)"));
    assert!(error.contains("normal, optional, target = cfg(windows)"));
}

#[test]
fn rejects_unlisted_downward_build_dependency() {
    let mut build = dependency("historia-core");
    build["kind"] = json!("build");
    let graph = metadata(&[member("historia-core", &[]), member("xtask", &[build])]);

    let error = validate_cargo_metadata(&graph, LAYERS).expect_err("应拒绝未登记的下行边");
    assert!(error.contains("xtask (L4) -> historia-core (L1)"));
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
    assert!(error.contains("historia-core (L1) -> xtask (L4)"));
}

#[test]
fn rejects_unknown_workspace_member_without_edges() {
    let graph = metadata(&[member("new-crate", &[])]);

    let error = validate_cargo_metadata(&graph, LAYERS).expect_err("应拒绝未登记的成员");
    assert!(error.contains("workspace crate 未登记分层：new-crate"));
}
