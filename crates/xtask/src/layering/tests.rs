#![allow(clippy::expect_used, reason = "拒绝用例需要断言并检查错误")]

use serde_json::{Value, json};
use yuki_xtask::layering::{LayerSpec, LayeringPolicy, validate_metadata};

use super::{POLICY, validate_default_tree, validate_historia_rules, validate_kit_sources};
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

fn resolved_package(name: &str, source: &str) -> Value {
    json!({"name": name, "source": source})
}

fn kit_graph(aoidos_rev: &str, yuki_rev: &str) -> Value {
    json!({"packages": [
        resolved_package("aoidos-platform", &format!("git+https://github.com/Aoidos-Games/aoidos-kit.git?rev={aoidos_rev}#{aoidos_rev}")),
        resolved_package("aoidos-foundation", &format!("git+https://github.com/Aoidos-Games/aoidos-kit.git?rev={aoidos_rev}#{aoidos_rev}")),
        resolved_package("yuki-platform", &format!("git+https://github.com/Yuki-Nagori/yuki-kit?rev={yuki_rev}#{yuki_rev}")),
        resolved_package("yuki-xtask", &format!("git+https://github.com/Yuki-Nagori/yuki-kit?rev={yuki_rev}#{yuki_rev}")),
        resolved_package("yuki-perf", &format!("git+https://github.com/Yuki-Nagori/yuki-kit?rev={yuki_rev}#{yuki_rev}")),
    ]})
}

#[test]
fn accepts_matching_kit_sources_and_ignores_unrelated_packages() {
    let mut graph = kit_graph("full-aoidos-commit", "full-yuki-commit");
    graph["packages"]
        .as_array_mut()
        .expect("解析图应有 packages 数组")
        .push(resolved_package(
            "unrelated",
            "git+https://example.invalid/other?rev=old#old",
        ));

    assert_eq!(validate_kit_sources(&graph), Ok(()));
}

#[test]
fn rejects_an_extra_registry_fork_or_local_copy_even_with_the_expected_git_source() {
    for (source, detail) in [
        (
            json!("registry+https://github.com/rust-lang/crates.io-index"),
            "registry+",
        ),
        (
            json!("git+https://example.invalid/fork?rev=yuki#yuki"),
            "example.invalid",
        ),
        (Value::Null, "本地路径"),
    ] {
        let mut graph = kit_graph("aoidos", "yuki");
        graph["packages"]
            .as_array_mut()
            .expect("解析图应有 packages 数组")
            .push(json!({"name": "yuki-platform", "source": source}));
        let error = validate_kit_sources(&graph).expect_err("存在正确来源时也应拒绝额外来源");
        assert!(error.contains("yuki-platform"), "{error}");
        assert!(error.contains(detail), "{error}");
    }
}

#[test]
fn rejects_kit_packages_replaced_by_another_repository() {
    let mut graph = kit_graph("aoidos", "yuki");
    graph["packages"][2]["source"] = json!("git+https://example.invalid/other?rev=yuki#yuki");
    let error = validate_kit_sources(&graph).expect_err("应要求来源与工作区锁定的上游一致");
    assert!(error.contains("yuki-platform"), "{error}");
    assert!(error.contains("Yuki-Nagori/yuki-kit"), "{error}");
}

#[test]
fn rejects_duplicate_transitive_yuki_platform_git_sources_with_actionable_detail() {
    let mut graph = kit_graph("full-aoidos-commit", "full-yuki-commit");
    graph["packages"]
        .as_array_mut()
        .expect("解析图应有 packages 数组")
        .push(resolved_package(
            "yuki-platform",
            "git+https://github.com/Yuki-Nagori/yuki-kit?rev=older#different-full-commit",
        ));

    let error = validate_kit_sources(&graph).expect_err("应拒绝同包的两个 yuki-kit git source");
    assert!(error.contains("yuki-platform"), "实际错误：{error}");
    assert!(error.contains("different-full-commit"), "实际错误：{error}");
    assert!(error.contains("直接依赖和传递依赖"), "实际错误：{error}");
}

#[test]
fn rejects_mismatched_sources_between_packages_in_each_kit() {
    let graph = json!({"packages": [
        resolved_package("aoidos-platform", "git+https://github.com/Aoidos-Games/aoidos-kit?rev=a#full-a"),
        resolved_package("aoidos-foundation", "git+https://github.com/Aoidos-Games/aoidos-kit?rev=b#full-b"),
        resolved_package("yuki-platform", "git+https://github.com/Yuki-Nagori/yuki-kit?rev=y#full-y"),
        resolved_package("yuki-xtask", "git+https://github.com/Yuki-Nagori/yuki-kit?rev=y#full-y"),
    ]});

    let error = validate_kit_sources(&graph).expect_err("应拒绝同一 kit 的不同完整 source");
    assert!(
        error.contains("aoidos-platform/aoidos-foundation"),
        "实际错误：{error}"
    );
    assert!(error.contains("完整 rev/commit"), "实际错误：{error}");
}

#[test]
fn requires_all_yuki_packages_and_the_same_locked_commit() {
    let mut graph = kit_graph("full-aoidos-commit", "full-yuki-commit");
    graph["packages"]
        .as_array_mut()
        .expect("解析图应有 packages 数组")
        .retain(|package| package["name"] != "yuki-perf");
    let error = validate_kit_sources(&graph).expect_err("缺少 yuki-perf 时应拒绝");
    assert!(error.contains("yuki-perf 未从"), "实际错误：{error}");

    let mut graph = kit_graph("full-aoidos-commit", "full-yuki-commit");
    graph["packages"][4]["source"] =
        json!("git+https://github.com/Yuki-Nagori/yuki-kit?rev=another#different-yuki-commit");
    let error = validate_kit_sources(&graph).expect_err("yuki 三个包必须锁定同一提交");
    assert!(
        error.contains("yuki-platform/yuki-perf"),
        "实际错误：{error}"
    );
    assert!(error.contains("different-yuki-commit"), "实际错误：{error}");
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
fn keeps_yuki_tooling_out_of_product_dependencies() {
    let graph = metadata(&[
        member(
            "historia-luau",
            &[json!({"name": "yuki-platform", "kind": "dev"})],
        ),
        member(
            "historia-workshop",
            &[json!({"name": "yuki-platform", "kind": "dev"})],
        ),
        member(
            "historia-bevy",
            &[json!({"name": "yuki-platform", "kind": "dev"})],
        ),
        member(
            "xtask",
            &[
                dependency("historia-core"),
                json!({"name": "yuki-xtask"}),
                json!({"name": "yuki-perf"}),
                json!({"name": "yuki-platform"}),
            ],
        ),
    ]);
    let parsed = parse_workspace_metadata(&graph).expect("解析允许的工具依赖");
    assert_eq!(validate_historia_rules(&parsed), Ok(()));

    let graph = metadata(&[
        member(
            "historia-core",
            &[json!({"name": "yuki-platform", "kind": "dev"})],
        ),
        member("historia-luau", &[json!({"name": "yuki-platform"})]),
        member(
            "historia-workshop",
            &[json!({"name": "yuki-platform", "kind": "build", "rename": "platform"})],
        ),
        member(
            "historia-bevy",
            &[
                json!({"name": "yuki-xtask", "optional": true}),
                json!({"name": "yuki-perf"}),
            ],
        ),
    ]);
    let parsed = parse_workspace_metadata(&graph).expect("解析越界的工具依赖");
    let error = validate_historia_rules(&parsed).expect_err("应拒绝产品层越界依赖");
    for edge in [
        "historia-core -> yuki-platform（dev）",
        "historia-luau -> yuki-platform（normal）",
        "historia-workshop -> yuki-platform（build, rename = platform）",
        "historia-bevy -> yuki-xtask（normal, optional）",
        "historia-bevy -> yuki-perf（normal）",
    ] {
        assert!(error.contains(edge), "缺少 {edge}，实际为 {error}");
    }
}

#[test]
fn default_desktop_allows_transitive_platform_but_rejects_tooling() {
    let tree = "aoidos-platform v0.1.0\nyuki-platform v0.1.0\n";
    validate_default_tree(tree).expect("默认图允许间接引入平台库");
    for tool in ["yuki-xtask", "yuki-perf"] {
        let error = validate_default_tree(&format!("{tree}{tool} v0.1.0 (*)"))
            .expect_err("默认图不得间接引入工具库");
        assert!(error.to_string().contains(tool), "{error}");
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
        member("xtask", &[dependency("historia-core"), alias]),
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
