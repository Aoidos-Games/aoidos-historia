//! 验证变更路径分类、反向依赖闭包以及测试和检查范围选择。

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use super::*;
use crate::Result;

fn write_plan_output(
    plan: &Plan,
    paths: &[String],
    ci_input: bool,
    output: impl std::io::Write,
) -> Result {
    write_plan_output_with_force(plan, paths, ci_input, false, output)
}

fn sample_packages(root: &Path) -> Packages {
    let package = |name: &str, extra_targets: &[&str], dependencies: &[&str]| {
        let mut targets = vec![root.join(format!("crates/{name}/src/lib.rs"))];
        targets.extend(extra_targets.iter().map(|target| root.join(target)));
        Package {
            manifest: root.join(format!("crates/{name}/Cargo.toml")),
            targets,
            dependencies: dependencies.iter().map(|dep| (*dep).to_owned()).collect(),
        }
    };
    BTreeMap::from([
        (
            "historia-core".to_owned(),
            package("historia-core", &[], &[]),
        ),
        (
            "historia-luau".to_owned(),
            package(
                "historia-luau",
                &["tests/rust/scenario_migration.rs"],
                &["historia-core"],
            ),
        ),
        (
            "historia-bevy".to_owned(),
            package("historia-bevy", &[], &["historia-core", "historia-luau"]),
        ),
        (
            "xtask".to_owned(),
            package("xtask", &[".githooks/hooks.rs"], &["historia-luau"]),
        ),
    ])
}

#[test]
fn reverse_dependency_closure_is_transitive() {
    let reverse = BTreeMap::from([
        ("base".to_owned(), BTreeSet::from(["middle".to_owned()])),
        ("middle".to_owned(), BTreeSet::from(["app".to_owned()])),
    ]);
    assert_eq!(
        dependency_closure(BTreeSet::from(["base".to_owned()]), &reverse),
        BTreeSet::from(["base".to_owned(), "middle".to_owned(), "app".to_owned()])
    );
}

#[test]
fn markdown_is_recognized_at_any_depth_and_other_document_paths_are_exact() {
    for path in [
        "ai-docs/task/006-ci-checks-and-nightly.md",
        "ai-docs/architecture/README.md",
        "README.md",
        "AGENTS.md",
        "SECURITY.md",
        "crates/historia-core/README.md",
        "tests/luau/README.md",
        "scenarios/tea-at-the-ferry/README.md",
        ".githooks/README.md",
        ".github/README.md",
        ".cargo/README.md",
        "LICENSE",
        ".gitignore",
        ".brooks-lint-history.json",
    ] {
        assert!(is_document_path(path), "{path} 应识别为纯文档路径");
    }

    for path in [
        "ai-docs/unregistered-input.js",
        "ai-docs/data.toml",
        "ai-docs/LICENSE",
        "ai-docs/.gitignore",
        "ai-docs/.brooks-lint-history.json",
    ] {
        assert!(!is_document_path(path), "{path} 不应被当作纯文档跳过");
    }
}

#[test]
fn document_paths_leave_the_plan_for_other_paths_unchanged() {
    let root = Path::new("/repo");
    let packages = sample_packages(root);

    let license = "LICENSE".to_owned();
    let code_readme = "crates/historia-core/README.md".to_owned();
    let mut docs = vec![
        "ai-docs/task/006-ci-checks-and-nightly.md".to_owned(),
        code_readme.clone(),
        ".github/actions/changed-paths/README.md".to_owned(),
    ];
    assert_eq!(
        make_plan_with_packages(std::slice::from_ref(&license), root, &packages),
        Plan::default()
    );
    assert_eq!(
        make_plan_with_packages(&docs, root, &packages),
        Plan::default()
    );
    docs.push(license.clone());
    assert_eq!(
        make_plan_with_packages(&docs, root, &packages),
        Plan::default()
    );

    let code_path = "crates/historia-bevy/src/ui.rs".to_owned();
    let code = make_plan_with_packages(std::slice::from_ref(&code_path), root, &packages);
    assert!(code.code && code.rust && !code.full);
    let mixed =
        make_plan_with_packages(&[license.clone(), code_readme, code_path], root, &packages);
    assert_eq!(mixed, code);

    let unknown = make_plan_with_packages(
        &[license, "ai-docs/diagram.svg".to_owned()],
        root,
        &packages,
    );
    assert!(unknown.full && unknown.code && unknown.format && unknown.full_tests);
}

#[test]
fn core_crate_change_triggers_full_downstream_and_diagnostics() {
    let root = Path::new("/repo");
    let packages = sample_packages(root);

    let core = make_plan_with_packages(
        &["crates/historia-core/src/model.rs".to_owned()],
        root,
        &packages,
    );
    assert!(!core.full);
    assert!(core.rust && core.code && core.format);
    assert_eq!(
        core.packages_l1,
        BTreeSet::from(["historia-core".to_owned()])
    );
    assert_eq!(
        core.packages_l2,
        BTreeSet::from([
            "historia-luau".to_owned(),
            "historia-bevy".to_owned(),
            "xtask".to_owned()
        ])
    );
    assert_eq!(
        core.rust_lint_packages,
        BTreeSet::from(["historia-core".to_owned()])
    );
    assert_eq!(
        core.rust_format_packages,
        BTreeSet::from(["historia-core".to_owned()])
    );
    assert!(core.full_tests);
    assert!(core.needs_desktop_prereqs);
    assert!(core.miri && core.sanitize_asan);
    assert!(!core.luau_lint && !core.luau_format && !core.scenarios && !core.negative_luau);
}

#[test]
fn luau_crate_change_propagates_to_bevy_and_xtask() {
    let root = Path::new("/repo");
    let packages = sample_packages(root);

    let luau = make_plan_with_packages(
        &["crates/historia-luau/src/locale.rs".to_owned()],
        root,
        &packages,
    );
    assert!(!luau.full && !luau.full_tests);
    assert_eq!(
        luau.packages_l1,
        BTreeSet::from(["historia-luau".to_owned()])
    );
    assert_eq!(
        luau.packages_l2,
        BTreeSet::from(["historia-bevy".to_owned(), "xtask".to_owned()])
    );
    assert!(luau.needs_desktop_prereqs);
    assert!(!luau.miri && luau.sanitize_asan);
}

#[test]
fn bevy_crate_change_stays_isolated_with_desktop_prereqs() {
    let root = Path::new("/repo");
    let packages = sample_packages(root);

    let bevy = make_plan_with_packages(
        &["crates/historia-bevy/src/ui.rs".to_owned()],
        root,
        &packages,
    );
    assert!(!bevy.full && !bevy.full_tests);
    assert_eq!(
        bevy.packages_l1,
        BTreeSet::from(["historia-bevy".to_owned()])
    );
    assert!(bevy.packages_l2.is_empty());
    assert!(bevy.needs_desktop_prereqs);
    assert!(!bevy.miri && !bevy.sanitize_asan && !bevy.runner_tests);
}

#[test]
fn xtask_main_change_enables_all_runner_checks_without_desktop_prereqs() {
    let root = Path::new("/repo");
    let packages = sample_packages(root);

    let xtask = make_plan_with_packages(&["crates/xtask/src/main.rs".to_owned()], root, &packages);
    assert!(!xtask.full && !xtask.full_tests);
    assert_eq!(xtask.packages_l1, BTreeSet::from(["xtask".to_owned()]));
    assert!(xtask.packages_l2.is_empty());
    assert!(xtask.runner_tests);
    assert!(
        xtask.cargo_deps
            && xtask.layering
            && xtask.luau_lint_all
            && xtask.luau_format_all
            && xtask.scenarios
            && xtask.negative_luau
            && xtask.hooks
    );
    assert!(!xtask.needs_desktop_prereqs);
    assert!(xtask.miri && xtask.sanitize_asan);
}

#[test]
fn xtask_test_scope_change_only_enables_runner_tests() {
    let root = Path::new("/repo");
    let packages = sample_packages(root);

    let xtask_scope = make_plan_with_packages(
        &["crates/xtask/src/test_scope.rs".to_owned()],
        root,
        &packages,
    );
    assert!(!xtask_scope.full && !xtask_scope.full_tests && xtask_scope.runner_tests);
    assert!(
        !xtask_scope.layering
            && !xtask_scope.luau_lint
            && !xtask_scope.scenarios
            && !xtask_scope.hooks
    );
}

#[test]
fn xtask_submodules_enable_their_owned_check_domains() {
    let root = Path::new("/repo");
    let packages = sample_packages(root);

    let layering = make_plan_with_packages(
        &["crates/xtask/src/layering.rs".to_owned()],
        root,
        &packages,
    );
    assert!(layering.layering && layering.runner_tests && !layering.full);
    assert!(!layering.scenarios && !layering.luau_lint);

    let checks =
        make_plan_with_packages(&["crates/xtask/src/checks.rs".to_owned()], root, &packages);
    assert!(checks.luau_lint && checks.luau_lint_all);
    assert!(checks.luau_format && checks.luau_format_all);
    assert!(checks.scenarios && checks.negative_luau);
    assert!(!checks.full);

    let diagnostics = make_plan_with_packages(
        &["crates/xtask/src/diagnostics.rs".to_owned()],
        root,
        &packages,
    );
    assert!(diagnostics.cargo_deps && diagnostics.miri && diagnostics.sanitize_asan);
    assert!(!diagnostics.full);

    let tools = make_plan_with_packages(
        &["crates/xtask/src/tools/lock.rs".to_owned()],
        root,
        &packages,
    );
    assert!(
        tools.cargo_deps
            && tools.luau_lint
            && tools.luau_format
            && tools.negative_luau
            && tools.hooks
    );
    assert!(tools.luau_lint_all && tools.luau_format_all);

    let hooks = make_plan_with_packages(&["crates/xtask/src/hooks.rs".to_owned()], root, &packages);
    assert!(hooks.hooks && hooks.runner_tests);
}

#[test]
fn scenario_luau_and_manifest_files_route_to_runtime_and_scenario_checks() {
    let root = Path::new("/repo");
    let packages = sample_packages(root);

    let scenario_luau = make_plan_with_packages(
        &["scenarios/tea-at-the-ferry/main.luau".to_owned()],
        root,
        &packages,
    );
    assert!(!scenario_luau.full);
    assert!(scenario_luau.scenarios && scenario_luau.luau_lint && scenario_luau.luau_format);
    assert!(scenario_luau.format && scenario_luau.code && scenario_luau.rust);
    assert_eq!(
        scenario_luau.packages_l1,
        BTreeSet::from(["historia-luau".to_owned(), "historia-bevy".to_owned()])
    );
    assert_eq!(
        scenario_luau.packages_l2,
        BTreeSet::from(["xtask".to_owned()])
    );
    assert!(scenario_luau.rust_lint_packages.is_empty());
    assert!(scenario_luau.needs_desktop_prereqs);

    let scenario_toml = make_plan_with_packages(
        &["scenarios/tea-at-the-ferry/scenario.toml".to_owned()],
        root,
        &packages,
    );
    assert!(scenario_toml.scenarios && !scenario_toml.luau_lint);
    assert!(!scenario_toml.luau_format && !scenario_toml.format);
    assert!(!scenario_toml.miri && scenario_toml.sanitize_asan);
}

#[test]
fn luau_crate_type_definitions_and_templates_route_without_rust_lint() {
    let root = Path::new("/repo");
    let packages = sample_packages(root);

    let decl = make_plan_with_packages(
        &["crates/historia-luau/types/historia.d.luau".to_owned()],
        root,
        &packages,
    );
    assert!(decl.luau_lint && decl.luau_lint_all && decl.scenarios && decl.negative_luau);
    assert!(decl.rust && !decl.luau_format && !decl.format);
    assert_eq!(
        decl.packages_l1,
        BTreeSet::from(["historia-luau".to_owned()])
    );
    assert!(decl.rust_lint_packages.is_empty());

    let template = make_plan_with_packages(
        &["crates/historia-luau/src/workshop/template.luau".to_owned()],
        root,
        &packages,
    );
    assert!(template.luau_format && template.luau_lint && template.scenarios && template.rust);
    assert!(template.format && template.rust_lint_packages.is_empty());
    assert_eq!(
        template.packages_l1,
        BTreeSet::from(["historia-luau".to_owned()])
    );
}

#[test]
fn negative_luau_fixtures_route_by_toolchain_and_package_scope() {
    let root = Path::new("/repo");
    let packages = sample_packages(root);

    let neg_toolchain = make_plan_with_packages(
        &["tests/luau/fixtures/negative/toolchain/type-mismatch.luau".to_owned()],
        root,
        &packages,
    );
    assert!(neg_toolchain.negative_luau && neg_toolchain.code);
    assert!(!neg_toolchain.rust && !neg_toolchain.luau_lint && !neg_toolchain.luau_format);
    assert!(neg_toolchain.packages().is_empty());

    let neg_pkg = make_plan_with_packages(
        &["tests/luau/fixtures/negative/packages/incompatible/scenario.toml".to_owned()],
        root,
        &packages,
    );
    assert!(neg_pkg.negative_luau && neg_pkg.rust);
    assert_eq!(
        neg_pkg.packages_l1,
        BTreeSet::from(["historia-luau".to_owned()])
    );
}

#[test]
fn positive_luau_package_and_script_api_fixtures_route_to_historia_luau() {
    let root = Path::new("/repo");
    let packages = sample_packages(root);

    let pos_pkg = make_plan_with_packages(
        &["tests/luau/fixtures/positive/packages/rollback/main.luau".to_owned()],
        root,
        &packages,
    );
    assert!(pos_pkg.scenarios && pos_pkg.luau_lint && pos_pkg.luau_format && pos_pkg.rust);
    assert_eq!(
        pos_pkg.packages_l1,
        BTreeSet::from(["historia-luau".to_owned()])
    );

    let pos_pkg_toml = make_plan_with_packages(
        &["tests/luau/fixtures/positive/packages/rollback/scenario.toml".to_owned()],
        root,
        &packages,
    );
    assert!(pos_pkg_toml.scenarios && pos_pkg_toml.rust);
    assert!(!pos_pkg_toml.luau_lint && !pos_pkg_toml.luau_format);

    let script_api = make_plan_with_packages(
        &["tests/luau/fixtures/positive/script-api.luau".to_owned()],
        root,
        &packages,
    );
    assert!(script_api.luau_lint && script_api.luau_format && script_api.rust);
    assert!(!script_api.scenarios);
    assert_eq!(
        script_api.packages_l1,
        BTreeSet::from(["historia-luau".to_owned()])
    );
}

#[test]
fn luau_toolchain_definitions_and_fixtures_trigger_full_luau_lint_without_rust() {
    let root = Path::new("/repo");
    let packages = sample_packages(root);

    let decl_def = make_plan_with_packages(
        &["tests/luau/definitions/toolchain.d.luau".to_owned()],
        root,
        &packages,
    );
    assert!(decl_def.luau_lint && decl_def.luau_lint_all && decl_def.negative_luau);
    assert!(!decl_def.luau_format && !decl_def.rust && !decl_def.full);

    let pos_toolchain = make_plan_with_packages(
        &["tests/luau/fixtures/positive/toolchain/typed-function.luau".to_owned()],
        root,
        &packages,
    );
    assert!(
        pos_toolchain.luau_lint
            && pos_toolchain.luau_lint_all
            && pos_toolchain.luau_format
            && pos_toolchain.negative_luau
    );
    assert!(!pos_toolchain.rust && !pos_toolchain.full);
}

#[test]
fn dependency_policy_and_ci_workflow_files_route_without_rust_builds() {
    let root = Path::new("/repo");
    let packages = sample_packages(root);

    let deny = make_plan_with_packages(&["deny.toml".to_owned()], root, &packages);
    assert!(deny.cargo_deps);
    assert!(!deny.code && !deny.format && !deny.rust && !deny.runner_tests && !deny.full);

    let dependabot =
        make_plan_with_packages(&[".github/dependabot.yml".to_owned()], root, &packages);
    assert!(dependabot.runner_tests);
    assert!(!dependabot.cargo_deps && !dependabot.code && !dependabot.rust && !dependabot.full);

    for path in [
        ".github/workflows/ci.yml",
        ".github/workflows/nightly.yml",
        ".github/workflows/cold-start.yml",
        ".github/actions/changed-paths/action.yml",
    ] {
        let plan = make_plan_with_packages(&[path.to_owned()], root, &packages);
        assert!(plan.runner_tests, "{path}");
        assert!(!plan.rust && !plan.code && !plan.full, "{path}");
    }
}

#[test]
fn github_actions_for_desktop_and_toolchain_route_to_owned_packages() {
    let root = Path::new("/repo");
    let packages = sample_packages(root);

    let desktop_action = make_plan_with_packages(
        &[".github/actions/linux-desktop-prereqs/action.yml".to_owned()],
        root,
        &packages,
    );
    assert!(desktop_action.needs_desktop_prereqs && desktop_action.rust);
    assert_eq!(
        desktop_action.packages_l1,
        BTreeSet::from(["historia-bevy".to_owned()])
    );

    let toolchain_action = make_plan_with_packages(
        &[".github/actions/project-toolchain/action.yml".to_owned()],
        root,
        &packages,
    );
    assert!(
        toolchain_action.runner_tests
            && toolchain_action.cargo_deps
            && toolchain_action.luau_format
            && toolchain_action.luau_format_all
            && toolchain_action.luau_lint
            && toolchain_action.luau_lint_all
            && toolchain_action.rust
    );
    assert_eq!(
        toolchain_action.packages_l1,
        BTreeSet::from(["xtask".to_owned()])
    );
    assert_eq!(
        toolchain_action.rust_lint_packages,
        BTreeSet::from(["xtask".to_owned()])
    );
}

#[test]
fn hooks_assets_and_vscode_settings_route_to_their_target_checks() {
    let root = Path::new("/repo");
    let packages = sample_packages(root);

    let hooks = make_plan_with_packages(&[".githooks/hooks.rs".to_owned()], root, &packages);
    assert!(hooks.rust && hooks.hooks);
    assert_eq!(hooks.packages_l1, BTreeSet::from(["xtask".to_owned()]));
    assert_eq!(
        hooks.rust_lint_packages,
        BTreeSet::from(["xtask".to_owned()])
    );

    let assets = make_plan_with_packages(
        &["assets/fonts/NotoSansSC-Regular.otf".to_owned()],
        root,
        &packages,
    );
    assert!(assets.rust && assets.needs_desktop_prereqs && !assets.miri);
    assert_eq!(
        assets.packages_l1,
        BTreeSet::from(["historia-bevy".to_owned()])
    );
    assert_eq!(
        assets.rust_lint_packages,
        BTreeSet::from(["historia-bevy".to_owned()])
    );

    let vscode = make_plan_with_packages(&[".vscode/settings.json".to_owned()], root, &packages);
    assert!(vscode.luau_lint && vscode.luau_lint_all && vscode.code);
    assert!(!vscode.rust && !vscode.format);
}

#[test]
fn crate_manifests_and_registered_integration_tests_route_to_owning_package() {
    let root = Path::new("/repo");
    let packages = sample_packages(root);

    let manifest = make_plan_with_packages(
        &["crates/historia-core/Cargo.toml".to_owned()],
        root,
        &packages,
    );
    assert!(manifest.cargo_deps && manifest.layering && manifest.rust && !manifest.full);
    assert_eq!(
        manifest.packages_l1,
        BTreeSet::from(["historia-core".to_owned()])
    );

    let integration = make_plan_with_packages(
        &["tests/rust/scenario_migration.rs".to_owned()],
        root,
        &packages,
    );
    assert!(integration.rust && !integration.full);
    assert_eq!(
        integration.packages_l1,
        BTreeSet::from(["historia-luau".to_owned()])
    );
}

#[test]
fn root_configs_and_unregistered_paths_fall_back_to_full_scope() {
    let root = Path::new("/repo");
    let packages = sample_packages(root);

    for fallback in [
        "Cargo.toml",
        "Cargo.lock",
        ".cargo/config.toml",
        ".luaurc",
        "stylua.toml",
        "crates/unregistered/src/lib.rs",
        "tests/rust/unregistered.rs",
        "unregistered/file.txt",
    ] {
        let plan = make_plan_with_packages(&[fallback.to_owned()], root, &packages);
        assert!(
            plan.full && plan.full_tests && plan.code && plan.format,
            "{fallback}"
        );
        assert!(
            plan.rust && plan.luau_lint_all && plan.luau_format_all,
            "{fallback}"
        );
        assert!(
            plan.layering && plan.scenarios && plan.negative_luau && plan.hooks,
            "{fallback}"
        );
        assert!(
            plan.miri && plan.sanitize_asan && plan.needs_desktop_prereqs,
            "{fallback}"
        );
        assert_eq!(plan.packages().len(), 4, "{fallback}");
        assert_eq!(plan.rust_lint_packages.len(), 4, "{fallback}");
    }
}

#[test]
fn empty_ci_output_sets_full_scope_and_all_fields() -> Result {
    let root = Path::new("/repo");
    let packages = sample_packages(root);

    let empty_plan = make_plan_with_packages(&[], root, &packages);
    assert!(empty_plan.full && empty_plan.full_tests && empty_plan.format && empty_plan.code);
    assert_eq!(empty_plan.packages().len(), 4);

    let mut ci_outputs = Vec::new();
    write_plan_output(&empty_plan, &[], true, &mut ci_outputs)?;
    let ci_outputs = String::from_utf8(ci_outputs)?;
    for expected in [
        "full_scope=true",
        "full_tests=true",
        "code=true",
        "format=true",
        "luau_format=true",
        "luau_format_all=true",
        "luau_lint=true",
        "luau_lint_all=true",
        "layering=true",
        "scenarios=true",
        "negative_luau=true",
        "hooks=true",
        "runner_tests=true",
        "needs_desktop_prereqs=true",
        "miri=true",
        "sanitize_asan=true",
        "changed_paths=[]",
    ] {
        assert!(
            ci_outputs.lines().any(|line| line == expected),
            "缺少输出项 {expected}\n{ci_outputs}"
        );
    }

    let mut local_outputs = Vec::new();
    write_plan_output(&Plan::default(), &[], false, &mut local_outputs)?;
    let local_outputs = String::from_utf8(local_outputs)?;
    assert!(
        !local_outputs
            .lines()
            .any(|line| line.starts_with("full_scope="))
    );
    assert!(local_outputs.lines().any(|line| line == "format=false"));
    assert!(local_outputs.lines().any(|line| line == "changed_paths=[]"));
    Ok(())
}

#[test]
fn parse_plan_args_accepts_ci_and_base_flags_and_rejects_invalid_combinations() -> Result {
    assert_eq!(parse_plan_args(&[])?, (false, "origin/main"));
    assert_eq!(parse_plan_args(&["--ci"])?, (true, "origin/main"));
    assert_eq!(parse_plan_args(&["--base", "main"])?, (false, "main"));
    assert!(
        parse_plan_args(&["--base"]).is_err(),
        "缺少 --base 参数应报错"
    );
    assert!(
        parse_plan_args(&["--ci", "--base", "main"]).is_err(),
        "--ci 与 --base 混用应报错"
    );
    assert!(parse_plan_args(&["--unknown"]).is_err(), "未知参数应报错");
    Ok(())
}

#[test]
fn parse_scope_args_parses_level_and_base_flags_and_rejects_invalid_inputs() -> Result {
    assert_eq!(parse_scope_args(&[])?, ("all", "origin/main"));
    assert_eq!(parse_scope_args(&["l1"])?, ("l1", "origin/main"));
    assert_eq!(parse_scope_args(&["--base", "HEAD~1"])?, ("all", "HEAD~1"));
    assert_eq!(parse_scope_args(&["l2", "--base", "main"])?, ("l2", "main"));
    assert!(
        parse_scope_args(&["--base"]).is_err(),
        "缺少 --base 参数应报错"
    );
    assert!(
        parse_scope_args(&["l1", "l2"]).is_err(),
        "重复范围参数应报错"
    );
    assert!(parse_scope_args(&["other"]).is_err(), "非法范围名应报错");
    Ok(())
}

#[test]
fn parse_base_args_parses_optional_base_ref_and_rejects_invalid_inputs() -> Result {
    assert_eq!(
        parse_base_args(&[], "cargo verify-changed [--base <ref>]")?,
        "origin/main"
    );
    assert_eq!(
        parse_base_args(&["--base", "main"], "cargo verify-changed [--base <ref>]")?,
        "main"
    );
    assert!(
        parse_base_args(&["--base"], "cargo verify-changed [--base <ref>]").is_err(),
        "缺少 --base 参数应报错"
    );
    assert!(
        parse_base_args(&["extra"], "cargo verify-changed [--base <ref>]").is_err(),
        "多余参数应报错"
    );
    Ok(())
}

#[test]
fn env_parsers_validate_changed_paths_json_and_truthy_flags() -> Result {
    assert_eq!(
        parse_changed_paths_env(r#"["crates/historia-core/src/model.rs"]"#)?,
        vec!["crates/historia-core/src/model.rs"]
    );
    assert!(
        parse_changed_paths_env("not-json").is_err(),
        "非法 JSON 应报错"
    );
    assert!(parse_changed_paths_env("").is_err(), "空字符串应报错");
    assert!(
        parse_changed_paths_env(r#"["a",""]"#).is_err(),
        "含空路径元素应报错"
    );
    assert!(is_truthy_flag("true") && is_truthy_flag(" TRUE "));
    assert!(!is_truthy_flag("false") && !is_truthy_flag("1"));
    Ok(())
}

#[test]
fn selected_packages_and_forced_plan_output_respect_scope_levels() -> Result {
    let full = Plan {
        packages_l2: BTreeSet::from(["historia-core".to_owned(), "xtask".to_owned()]),
        full: true,
        ..Plan::default()
    };
    for scope in ["l1", "l2", "all"] {
        assert_eq!(
            selected_packages(scope, &full)?,
            full.packages(),
            "全量模式下 {scope} 应返回全部包"
        );
    }

    let partial = Plan {
        packages_l1: BTreeSet::from(["historia-luau".to_owned()]),
        packages_l2: BTreeSet::from(["historia-bevy".to_owned(), "xtask".to_owned()]),
        ..Plan::default()
    };
    assert_eq!(
        selected_packages("l1", &partial)?,
        BTreeSet::from(["historia-luau".to_owned()])
    );
    assert_eq!(
        selected_packages("l2", &partial)?,
        BTreeSet::from(["historia-bevy".to_owned(), "xtask".to_owned()])
    );
    assert_eq!(
        selected_packages("all", &partial)?,
        BTreeSet::from([
            "historia-luau".to_owned(),
            "historia-bevy".to_owned(),
            "xtask".to_owned()
        ])
    );
    assert!(
        selected_packages("invalid", &partial).is_err(),
        "非法范围名应报错"
    );

    let mut forced = Vec::new();
    write_plan_output_with_force(&full, &["unknown/file".to_owned()], true, true, &mut forced)?;
    let forced = String::from_utf8(forced)?;
    assert!(forced.lines().any(|line| line == "full_scope=true"));
    assert!(forced.lines().any(|line| line == "full_tests=true"));
    Ok(())
}

#[cfg(not(miri))]
fn changed_format_plan(paths: &[String], project: &Project) -> Result<FormatPlan> {
    let plan = make_plan(paths, project)?;
    Ok(format_plan_from(&plan, paths, project.root()))
}

#[cfg(not(miri))]
fn changed_lint_plan(paths: &[String], project: &Project) -> Result<ChangedLintPlan> {
    let plan = make_plan(paths, project)?;
    Ok(lint_plan_from(&plan, paths, project.root()))
}

#[cfg(not(miri))]
#[test]
fn changed_format_plan_filters_deleted_and_negative_luau_and_tracks_xtask_checks() -> Result {
    let project = Project::load()?;
    let root = project.root();

    let real_luau = "scenarios/tea-at-the-ferry/main.luau".to_owned();
    let deleted_luau = "scenarios/tea-at-the-ferry/deleted.luau".to_owned();
    let neg_luau = "tests/luau/fixtures/negative/toolchain/formatting.luau".to_owned();

    let fmt_plan = changed_format_plan(
        &[real_luau.clone(), deleted_luau.clone(), neg_luau.clone()],
        &project,
    )?;
    assert_eq!(
        fmt_plan.luau_files,
        vec![std::path::PathBuf::from(&real_luau)]
    );
    assert!(!fmt_plan.luau_all && !fmt_plan.full);
    assert!(fmt_plan.rust_packages.is_empty());

    let deleted_only_fmt = changed_format_plan(std::slice::from_ref(&deleted_luau), &project)?;
    assert!(deleted_only_fmt.luau_files.is_empty());
    assert!(!deleted_only_fmt.luau_all);

    let neg_only_fmt = changed_format_plan(std::slice::from_ref(&neg_luau), &project)?;
    assert!(neg_only_fmt.luau_files.is_empty());
    assert!(!neg_only_fmt.luau_all && !neg_only_fmt.full);

    let checks_fmt = changed_format_plan(&["crates/xtask/src/checks.rs".to_owned()], &project)?;
    assert!(checks_fmt.luau_all);
    assert_eq!(
        checks_fmt.rust_packages,
        BTreeSet::from(["xtask".to_owned()])
    );
    assert!(root.join(real_luau).is_file());
    Ok(())
}

#[cfg(not(miri))]
#[test]
fn changed_lint_plan_filters_deleted_and_negative_luau_and_expands_declarations() -> Result {
    let project = Project::load()?;

    let real_luau = "scenarios/tea-at-the-ferry/main.luau".to_owned();
    let deleted_luau = "scenarios/tea-at-the-ferry/deleted.luau".to_owned();
    let neg_luau = "tests/luau/fixtures/negative/toolchain/formatting.luau".to_owned();

    let lint_plan = changed_lint_plan(
        &[real_luau.clone(), deleted_luau, neg_luau.clone()],
        &project,
    )?;
    assert!(lint_plan.luau && !lint_plan.luau_all);
    assert_eq!(
        lint_plan.luau_files,
        vec![std::path::PathBuf::from(&real_luau)]
    );
    assert!(lint_plan.scenarios && lint_plan.negative_luau && !lint_plan.full);

    let neg_only_lint = changed_lint_plan(&[neg_luau], &project)?;
    assert!(!neg_only_lint.luau && !neg_only_lint.luau_all);
    assert!(neg_only_lint.luau_files.is_empty());
    assert!(neg_only_lint.negative_luau);

    let decl_lint = changed_lint_plan(
        &["crates/historia-luau/types/historia.d.luau".to_owned()],
        &project,
    )?;
    assert!(decl_lint.luau && decl_lint.luau_all && decl_lint.scenarios && decl_lint.negative_luau);
    assert!(decl_lint.luau_files.is_empty());
    Ok(())
}

#[cfg(not(miri))]
#[test]
fn workspace_metadata_plan_matches_core_reverse_dependency_closure() -> Result {
    let project = Project::load()?;

    // 真实 workspace cargo metadata 验证：确保与样板一致。
    let core_plan = make_plan(&["crates/historia-core/src/model.rs".to_owned()], &project)?;
    assert_eq!(
        core_plan.packages(),
        BTreeSet::from([
            "historia-core".to_owned(),
            "historia-luau".to_owned(),
            "historia-bevy".to_owned(),
            "xtask".to_owned(),
        ])
    );
    assert!(core_plan.full_tests && !core_plan.full);
    Ok(())
}

#[cfg(not(miri))]
#[test]
fn run_rust_packages_validates_json_package_list_arguments() -> Result {
    let project = Project::load()?;

    assert!(run_rust_packages(&project, &["[]"]).is_ok());
    assert!(run_rust_packages(&project, &[]).is_err(), "缺少参数应报错");
    assert!(
        run_rust_packages(&project, &["[]", "extra"]).is_err(),
        "多余参数应报错"
    );
    assert!(
        run_rust_packages(&project, &["not-json"]).is_err(),
        "非法 JSON 应报错"
    );
    assert!(
        run_rust_packages(&project, &[r#"["historia-core",""]"#]).is_err(),
        "含空包名应报错"
    );
    Ok(())
}

#[test]
fn changed_paths_action_and_ci_workflow_expose_all_selector_outputs() -> Result {
    let action = include_str!("../../../../.github/actions/changed-paths/action.yml");
    let workflow = include_str!("../../../../.github/workflows/ci.yml");

    let mut buffer = Vec::new();
    write_plan_output(&Plan::default(), &[], true, &mut buffer)?;
    let keys = String::from_utf8(buffer)?
        .lines()
        .filter_map(|line| line.split_once('=').map(|(key, _)| key.to_owned()))
        .collect::<Vec<_>>();
    assert_eq!(keys.len(), 24);

    for key in &keys {
        let output_decl = format!("  {key}:");
        let output_expr = format!("value: ${{{{ steps.filter.outputs.{key} }}}}");
        let job_expr = format!("{key}: ${{{{ steps.filter.outputs.{key} }}}}");
        assert!(
            action.contains(&output_decl) && action.contains(&output_expr),
            "changed-paths/action.yml 缺少输出 {key}"
        );
        assert!(
            workflow.contains(&job_expr),
            "ci.yml changes job 缺少输出 {key}"
        );
    }

    for expected in [
        "HISTORIA_CHANGED_PATHS_JSON: ${{ needs.changes.outputs.changed_paths }}",
        "HISTORIA_FORCE_FULL: ${{ needs.changes.outputs.full_scope }}",
        "cargo format --changed --check",
        "cargo lint clippy --changed --check",
        "cargo lint luau --changed --check",
        "cargo lint layering --check",
        "cargo lint scenarios --check",
        "cargo lint negative-luau --check",
        "cargo run --quiet --locked --package xtask -- test-rust \"$TEST_PACKAGES\"",
        "cancel-in-progress: ${{ github.event_name == 'pull_request' }}",
    ] {
        assert!(
            workflow.contains(expected),
            "ci.yml 缺少路由片段：{expected}"
        );
    }

    let (_, triggers) = workflow
        .split_once("\non:\n")
        .ok_or("ci.yml 缺少触发规则")?;
    let (triggers, _) = triggers
        .split_once("\n\n")
        .ok_or("ci.yml 缺少触发规则边界")?;
    assert_eq!(
        triggers,
        concat!(
            "  push:\n",
            "    branches: [main]\n",
            "    paths-ignore:\n",
            "      - \"**/*.md\"\n",
            "      - \"LICENSE\"\n",
            "  pull_request:\n",
            "    paths-ignore:\n",
            "      - \"**/*.md\"\n",
            "      - \"LICENSE\"",
        ),
    );

    let (_, main_tests) = workflow
        .split_once("\n  main-full-tests:\n")
        .ok_or("ci.yml 缺少 main-full-tests job")?;
    let (_, condition) = main_tests
        .split_once("\n    if: >-\n")
        .ok_or("main-full-tests 缺少条件")?;
    let (condition, _) = condition
        .split_once("\n    runs-on:")
        .ok_or("main-full-tests 缺少条件边界")?;
    let condition = condition.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(condition.contains(concat!(
        "&& (needs.changes.outputs.code == 'true' ",
        "|| needs.changes.outputs.cargo_deps == 'true' ",
        "|| needs.changes.outputs.runner_tests == 'true')",
    )));
    Ok(())
}

#[cfg(all(unix, not(miri)))]
#[test]
fn changed_paths_action_script_handles_pr_push_zero_sha_and_diff_failures() -> Result {
    let action = include_str!("../../../../.github/actions/changed-paths/action.yml");
    let (_, tail) = action
        .split_once("run: |")
        .ok_or("changed-paths/action.yml 缺少内联 run 脚本")?;
    let script = tail
        .lines()
        .skip(1)
        .map(|line| line.strip_prefix("        ").unwrap_or(line))
        .collect::<Vec<_>>()
        .join("\n");

    let run_case = |event: &str, before: &str, diff_mode: &str| -> Result<String> {
        let timestamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?;
        let output_path = std::env::temp_dir().join(format!(
            "historia-changed-paths-{}-{}",
            std::process::id(),
            timestamp.as_nanos()
        ));
        std::fs::File::create_new(&output_path)?;
        let harness = r#"
set -euo pipefail
git() {
  while [[ ${1:-} == -c ]]; do
    shift 2
  done
  [[ ${1:-} == diff ]] || return 20
  case "$DIFF_MODE" in
    pr)
      [[ "${*: -1}" == "origin/main...HEAD" ]] || return 21
      printf 'crates/historia-core/src/model.rs\n'
      ;;
    push)
      [[ "${*: -2:1}" == "1111111111111111111111111111111111111111" && "${*: -1}" == "HEAD" ]] || return 22
      printf 'deny.toml\n'
      ;;
    empty)
      return 0
      ;;
    fail)
      return 1
      ;;
  esac
}
cargo() {
  local seen_stdin=""
  if ! IFS= read -r -d '' seen_stdin; then
    :
  fi
  if [[ -z "$seen_stdin" ]]; then
    printf 'full_scope=true\nchanged_paths=[]\n'
  else
    printf 'full_scope=false\nseen=%s\n' "${seen_stdin%$'\n'}"
  fi
}
"#;
        let result = std::process::Command::new("/bin/bash")
            .args(["-c", &format!("{harness}\n{script}")])
            .env_clear()
            .env("PATH", "/nonexistent")
            .env("GITHUB_OUTPUT", &output_path)
            .env("EVENT_NAME", event)
            .env("BASE_REF", "main")
            .env("BEFORE", before)
            .env("DIFF_MODE", diff_mode)
            .output();
        let published = std::fs::read_to_string(&output_path);
        let _ = std::fs::remove_file(&output_path);
        let output = result?;
        if !output.status.success() {
            return Err(format!(
                "changed-paths 脚本执行失败：{}",
                String::from_utf8_lossy(&output.stderr)
            )
            .into());
        }
        Ok(published?)
    };

    let pr_out = run_case("pull_request", "", "pr")?;
    assert!(pr_out.contains("full_scope=false\n"), "{pr_out}");
    assert!(
        pr_out.contains("seen=crates/historia-core/src/model.rs\n"),
        "{pr_out}"
    );

    let push_out = run_case("push", "1111111111111111111111111111111111111111", "push")?;
    assert!(push_out.contains("full_scope=false\n"), "{push_out}");
    assert!(push_out.contains("seen=deny.toml\n"), "{push_out}");

    for (event, before, mode) in [
        ("push", "0000000000000000000000000000000000000000", "push"),
        ("push", "", "empty"),
        ("pull_request", "", "fail"),
        ("pull_request", "", "empty"),
    ] {
        let fallback = run_case(event, before, mode)?;
        assert!(
            fallback.contains("full_scope=true\n") && fallback.contains("changed_paths=[]\n"),
            "{event}/{before}/{mode}: {fallback}"
        );
    }
    Ok(())
}

#[cfg(not(miri))]
#[test]
fn local_changed_paths_collects_committed_staged_unstaged_and_unicode_untracked_files() -> Result {
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TempRepo(PathBuf);
    impl Drop for TempRepo {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|err| format!("获取测试时间戳失败：{err}"))?
        .as_nanos();
    let repo_dir = std::env::temp_dir().join(format!(
        "aoidos-historia-local-changed-{}-{unique}",
        std::process::id()
    ));
    std::fs::create_dir_all(&repo_dir)?;
    let _guard = TempRepo(repo_dir.clone());

    let run_git = |args: &[&str]| -> Result {
        let output = std::process::Command::new("git")
            .current_dir(&repo_dir)
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .env_remove("GIT_INDEX_FILE")
            .args(args)
            .output()?;
        if !output.status.success() {
            return Err(format!(
                "git {:?} 失败：{}",
                args,
                String::from_utf8_lossy(&output.stderr)
            )
            .into());
        }
        Ok(())
    };

    run_git(&["init"])?;
    run_git(&["config", "user.name", "Test User"])?;
    run_git(&["config", "user.email", "test@example.com"])?;
    run_git(&["config", "commit.gpgsign", "false"])?;

    std::fs::write(repo_dir.join("README.md"), "init\n")?;
    run_git(&["add", "README.md"])?;
    run_git(&["commit", "-m", "initial commit"])?;
    run_git(&["branch", "-M", "main"])?;
    run_git(&["checkout", "-b", "feature"])?;

    std::fs::write(repo_dir.join("committed.txt"), "committed\n")?;
    run_git(&["add", "committed.txt"])?;
    run_git(&["commit", "-m", "feature commit"])?;

    std::fs::write(repo_dir.join("staged.txt"), "staged\n")?;
    run_git(&["add", "staged.txt"])?;

    std::fs::write(repo_dir.join("README.md"), "modified\n")?;

    let unicode_dir = repo_dir.join("笔记 目录");
    std::fs::create_dir_all(&unicode_dir)?;
    std::fs::write(unicode_dir.join("测试.md"), "untracked unicode\n")?;

    let collected = local_changed_paths(&repo_dir, "main")?;
    assert_eq!(
        collected,
        vec![
            "README.md".to_owned(),
            "committed.txt".to_owned(),
            "staged.txt".to_owned(),
            "笔记 目录/测试.md".to_owned(),
        ]
    );
    assert!(local_changed_paths(&repo_dir, "missing-branch").is_err());
    Ok(())
}
