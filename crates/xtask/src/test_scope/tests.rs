//! 验证变更路径分类、反向依赖闭包以及测试和检查范围选择。

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use super::*;
use crate::Result;

mod workflows;

/// 逐项校验布尔标志并在失败时输出上下文与具体字段名。
#[track_caller]
fn assert_flags(context: &str, checks: &[(&str, bool, bool)]) {
    for &(field, actual, expected) in checks {
        assert_eq!(
            actual, expected,
            "{context}：{field} 期望为 {expected}，实际为 {actual}"
        );
    }
}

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
            "historia-workshop".to_owned(),
            package(
                "historia-workshop",
                &[],
                &["historia-core", "historia-luau"],
            ),
        ),
        (
            "historia-bevy".to_owned(),
            package(
                "historia-bevy",
                &[],
                &["historia-core", "historia-luau", "historia-workshop"],
            ),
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
    let (l1, l2) = split_l1_l2(&BTreeSet::from(["base".to_owned()]), &reverse);
    assert_eq!(l1, BTreeSet::from(["base".to_owned()]));
    assert_eq!(l2, BTreeSet::from(["middle".to_owned(), "app".to_owned()]));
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
        "scenarios/verification/scenes/ferry/README.md",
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
    assert_flags(
        "historia-bevy 源码变更",
        &[
            ("code", code.code, true),
            ("rust", code.rust, true),
            ("full", code.full, false),
        ],
    );
    let mixed =
        make_plan_with_packages(&[license.clone(), code_readme, code_path], root, &packages);
    assert_eq!(mixed, code);

    let unknown = make_plan_with_packages(
        &[license, "ai-docs/diagram.svg".to_owned()],
        root,
        &packages,
    );
    assert_flags(
        "未登记资源 ai-docs/diagram.svg 混合变更",
        &[
            ("full", unknown.full, true),
            ("code", unknown.code, true),
            ("format", unknown.format, true),
            ("full_tests", unknown.full_tests, true),
        ],
    );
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
    assert_flags(
        "historia-core 源码变更",
        &[
            ("full", core.full, false),
            ("rust", core.rust, true),
            ("code", core.code, true),
            ("format", core.format, true),
            ("full_tests", core.full_tests, true),
            ("needs_desktop_prereqs", core.needs_desktop_prereqs, true),
            ("miri", core.needs_miri(), true),
            ("sanitize_asan", core.needs_asan(), true),
            ("luau_lint", core.luau_lint, false),
            ("luau_format", core.luau_format, false),
            ("scenarios", core.scenarios, false),
            ("negative_luau", core.negative_luau, false),
        ],
    );
    assert_eq!(
        core.packages_l1,
        BTreeSet::from(["historia-core".to_owned()])
    );
    assert_eq!(
        core.packages_l2,
        BTreeSet::from([
            "historia-luau".to_owned(),
            "historia-bevy".to_owned(),
            "historia-workshop".to_owned(),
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
    assert_eq!(
        core.miri_packages,
        BTreeSet::from(["historia-core".to_owned()])
    );
    assert_eq!(
        core.asan_packages,
        BTreeSet::from([
            "historia-core".to_owned(),
            "historia-luau".to_owned(),
            "historia-workshop".to_owned(),
            "xtask".to_owned(),
        ])
    );
}

#[test]
fn diagnostics_combine_changed_inputs_without_promoting_downstream_to_miri() {
    let root = Path::new("/repo");
    let packages = sample_packages(root);
    let mut paths = [
        "crates/historia-luau/src/lib.rs".to_owned(),
        "crates/xtask/src/performance.rs".to_owned(),
        "README.md".to_owned(),
    ];
    for _ in 0..2 {
        let plan = make_plan_with_packages(&paths, root, &packages);
        assert_eq!(plan.miri_packages, BTreeSet::from(["xtask".to_owned()]));
        assert_eq!(
            plan.asan_packages,
            BTreeSet::from(["historia-luau", "historia-workshop", "xtask"].map(str::to_owned))
        );
        paths.reverse();
    }
}

#[test]
fn diagnostic_outputs_stay_disabled_when_no_registered_targets_exist() -> Result {
    let root = Path::new("/repo");
    let mut sample = sample_packages(root);
    let bevy = sample
        .remove("historia-bevy")
        .ok_or("样板缺少 historia-bevy")?;
    let packages = BTreeMap::from([("historia-bevy".to_owned(), bevy)]);
    let plan = make_plan_with_packages(
        &["crates/xtask/src/diagnostics.rs".to_owned()],
        root,
        &packages,
    );
    assert!(!plan.needs_miri(), "无已登记 Miri 目标时不得启动 Miri");
    assert!(!plan.needs_asan(), "无已登记 ASan 目标时不得启动 ASan");
    assert!(plan.miri_packages.is_empty());
    assert!(plan.asan_packages.is_empty());

    let mut outputs = Vec::new();
    plan.write_github_outputs(&mut outputs)?;
    let outputs = String::from_utf8(outputs)?;
    for expected in [
        "miri=false",
        "miri_packages=[]",
        "sanitize_asan=false",
        "asan_packages=[]",
    ] {
        assert!(
            outputs.lines().any(|line| line == expected),
            "缺少空诊断目标对应的关闭门禁 {expected}\n{outputs}"
        );
    }
    Ok(())
}

#[test]
fn luau_crate_change_propagates_to_workshop_bevy_and_xtask() {
    let root = Path::new("/repo");
    let packages = sample_packages(root);

    let luau = make_plan_with_packages(
        &["crates/historia-luau/src/locale.rs".to_owned()],
        root,
        &packages,
    );
    assert_flags(
        "historia-luau 源码变更",
        &[
            ("full", luau.full, false),
            ("full_tests", luau.full_tests, false),
            ("needs_desktop_prereqs", luau.needs_desktop_prereqs, true),
            ("miri", luau.needs_miri(), false),
            ("sanitize_asan", luau.needs_asan(), true),
        ],
    );
    assert_eq!(
        luau.packages_l1,
        BTreeSet::from(["historia-luau".to_owned()])
    );
    assert_eq!(
        luau.packages_l2,
        BTreeSet::from([
            "historia-bevy".to_owned(),
            "historia-workshop".to_owned(),
            "xtask".to_owned(),
        ])
    );
    assert!(luau.miri_packages.is_empty(), "Luau 改动不应启动 Miri");
    assert_eq!(
        luau.asan_packages,
        BTreeSet::from([
            "historia-luau".to_owned(),
            "historia-workshop".to_owned(),
            "xtask".to_owned(),
        ])
    );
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
    assert_flags(
        "historia-bevy 源码变更",
        &[
            ("full", bevy.full, false),
            ("full_tests", bevy.full_tests, false),
            ("needs_desktop_prereqs", bevy.needs_desktop_prereqs, true),
            ("miri", bevy.needs_miri(), false),
            ("sanitize_asan", bevy.needs_asan(), false),
            ("runner_tests", bevy.runner_tests, false),
        ],
    );
    assert_eq!(
        bevy.packages_l1,
        BTreeSet::from(["historia-bevy".to_owned()])
    );
    assert!(bevy.miri_packages.is_empty(), "桌面包改动不应启动 Miri");
    assert!(bevy.asan_packages.is_empty(), "未登记 ASan 包不得启动 ASan");
    assert!(
        bevy.packages_l2.is_empty(),
        "historia-bevy 变更不应触发 L2 下游包，实际：{:?}",
        bevy.packages_l2
    );
}

#[test]
fn xtask_main_change_enables_all_runner_checks_without_desktop_prereqs() {
    let root = Path::new("/repo");
    let packages = sample_packages(root);

    let xtask = make_plan_with_packages(&["crates/xtask/src/main.rs".to_owned()], root, &packages);
    assert_flags(
        "crates/xtask/src/main.rs 变更",
        &[
            ("full", xtask.full, false),
            ("full_tests", xtask.full_tests, false),
            ("runner_tests", xtask.runner_tests, true),
            ("cargo_deps", xtask.cargo_deps, true),
            ("layering", xtask.layering, true),
            ("luau_lint_all", xtask.luau_lint_all, true),
            ("luau_format_all", xtask.luau_format_all, true),
            ("scenarios", xtask.scenarios, true),
            ("negative_luau", xtask.negative_luau, true),
            ("hooks", xtask.hooks, true),
            ("needs_desktop_prereqs", xtask.needs_desktop_prereqs, false),
            ("miri", xtask.needs_miri(), true),
            ("sanitize_asan", xtask.needs_asan(), true),
        ],
    );
    assert_eq!(xtask.packages_l1, BTreeSet::from(["xtask".to_owned()]));
    assert_eq!(
        xtask.miri_packages,
        BTreeSet::from(MIRI_PACKAGES.map(str::to_owned))
    );
    assert_eq!(
        xtask.asan_packages,
        BTreeSet::from(ASAN_PACKAGES.map(str::to_owned))
    );
    assert!(
        xtask.packages_l2.is_empty(),
        "xtask 变更不应触发 L2 下游包，实际：{:?}",
        xtask.packages_l2
    );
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
    assert_flags(
        "crates/xtask/src/test_scope.rs 变更",
        &[
            ("full", xtask_scope.full, false),
            ("full_tests", xtask_scope.full_tests, false),
            ("runner_tests", xtask_scope.runner_tests, true),
            ("layering", xtask_scope.layering, false),
            ("luau_lint", xtask_scope.luau_lint, false),
            ("scenarios", xtask_scope.scenarios, false),
            ("hooks", xtask_scope.hooks, false),
        ],
    );
    assert_eq!(
        xtask_scope.miri_packages,
        BTreeSet::from(["xtask".to_owned()])
    );
    assert_eq!(
        xtask_scope.asan_packages,
        BTreeSet::from(["xtask".to_owned()])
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
    assert_flags(
        "crates/xtask/src/layering.rs 变更",
        &[
            ("layering", layering.layering, true),
            ("runner_tests", layering.runner_tests, true),
            ("full", layering.full, false),
            ("scenarios", layering.scenarios, false),
            ("luau_lint", layering.luau_lint, false),
        ],
    );

    let checks =
        make_plan_with_packages(&["crates/xtask/src/checks.rs".to_owned()], root, &packages);
    assert_flags(
        "crates/xtask/src/checks.rs 变更",
        &[
            ("luau_lint", checks.luau_lint, true),
            ("luau_lint_all", checks.luau_lint_all, true),
            ("luau_format", checks.luau_format, true),
            ("luau_format_all", checks.luau_format_all, true),
            ("scenarios", checks.scenarios, true),
            ("negative_luau", checks.negative_luau, true),
            ("full", checks.full, false),
        ],
    );

    let diagnostics = make_plan_with_packages(
        &["crates/xtask/src/diagnostics.rs".to_owned()],
        root,
        &packages,
    );
    assert_flags(
        "crates/xtask/src/diagnostics.rs 变更",
        &[
            ("cargo_deps", diagnostics.cargo_deps, true),
            ("miri", diagnostics.needs_miri(), true),
            ("sanitize_asan", diagnostics.needs_asan(), true),
            ("full", diagnostics.full, false),
        ],
    );
    assert_eq!(
        diagnostics.miri_packages,
        BTreeSet::from(["historia-core".to_owned(), "xtask".to_owned()])
    );
    assert_eq!(
        diagnostics.asan_packages,
        BTreeSet::from([
            "historia-core".to_owned(),
            "historia-luau".to_owned(),
            "historia-workshop".to_owned(),
            "xtask".to_owned(),
        ])
    );

    let tools = make_plan_with_packages(
        &["crates/xtask/src/tools/lock.rs".to_owned()],
        root,
        &packages,
    );
    assert_flags(
        "crates/xtask/src/tools/lock.rs 变更",
        &[
            ("cargo_deps", tools.cargo_deps, true),
            ("luau_lint", tools.luau_lint, true),
            ("luau_lint_all", tools.luau_lint_all, true),
            ("luau_format", tools.luau_format, true),
            ("luau_format_all", tools.luau_format_all, true),
            ("negative_luau", tools.negative_luau, true),
            ("hooks", tools.hooks, true),
        ],
    );

    let hooks = make_plan_with_packages(&["crates/xtask/src/hooks.rs".to_owned()], root, &packages);
    assert_flags(
        "crates/xtask/src/hooks.rs 变更",
        &[
            ("hooks", hooks.hooks, true),
            ("runner_tests", hooks.runner_tests, true),
        ],
    );

    let metadata = make_plan_with_packages(
        &["crates/xtask/src/metadata.rs".to_owned()],
        root,
        &packages,
    );
    assert_flags(
        "crates/xtask/src/metadata.rs 变更",
        &[
            ("layering", metadata.layering, true),
            ("miri", metadata.needs_miri(), true),
            ("sanitize_asan", metadata.needs_asan(), true),
            ("runner_tests", metadata.runner_tests, true),
            ("luau_lint", metadata.luau_lint, false),
            ("scenarios", metadata.scenarios, false),
            ("hooks", metadata.hooks, false),
            ("full", metadata.full, false),
        ],
    );
    assert_eq!(metadata.miri_packages, diagnostics.miri_packages);
    assert_eq!(metadata.asan_packages, diagnostics.asan_packages);

    for standalone in [
        "crates/xtask/src/performance.rs",
        "crates/xtask/src/scenario_run.rs",
    ] {
        let plan = make_plan_with_packages(&[standalone.to_owned()], root, &packages);
        assert_flags(
            standalone,
            &[
                ("runner_tests", plan.runner_tests, true),
                ("rust", plan.rust, true),
                ("layering", plan.layering, false),
                ("luau_lint", plan.luau_lint, false),
                ("luau_format", plan.luau_format, false),
                ("scenarios", plan.scenarios, false),
                ("negative_luau", plan.negative_luau, false),
                ("hooks", plan.hooks, false),
                ("cargo_deps", plan.cargo_deps, false),
                ("full", plan.full, false),
            ],
        );
    }
}

#[test]
fn scenario_luau_and_manifest_files_route_to_runtime_and_scenario_checks() {
    let root = Path::new("/repo");
    let packages = sample_packages(root);

    let scenario_luau = make_plan_with_packages(
        &["scenarios/verification/scenes/ferry/main.luau".to_owned()],
        root,
        &packages,
    );
    assert_flags(
        "scenarios/verification/scenes/ferry/main.luau 变更",
        &[
            ("full", scenario_luau.full, false),
            ("scenarios", scenario_luau.scenarios, true),
            ("luau_lint", scenario_luau.luau_lint, true),
            ("luau_format", scenario_luau.luau_format, true),
            ("format", scenario_luau.format, true),
            ("code", scenario_luau.code, true),
            ("rust", scenario_luau.rust, true),
            (
                "needs_desktop_prereqs",
                scenario_luau.needs_desktop_prereqs,
                true,
            ),
        ],
    );
    assert_eq!(
        scenario_luau.packages_l1,
        BTreeSet::from(["historia-luau".to_owned(), "historia-bevy".to_owned()])
    );
    assert_eq!(
        scenario_luau.packages_l2,
        BTreeSet::from(["historia-workshop".to_owned(), "xtask".to_owned()])
    );
    assert!(
        scenario_luau.rust_lint_packages.is_empty(),
        "剧本 Luau 变更不应触发 Rust lint，实际：{:?}",
        scenario_luau.rust_lint_packages
    );

    let scenario_toml = make_plan_with_packages(
        &["scenarios/verification/scenario.toml".to_owned()],
        root,
        &packages,
    );
    assert_flags(
        "scenarios/verification/scenario.toml 变更",
        &[
            ("scenarios", scenario_toml.scenarios, true),
            ("luau_lint", scenario_toml.luau_lint, false),
            ("luau_format", scenario_toml.luau_format, false),
            ("format", scenario_toml.format, false),
            ("miri", scenario_toml.needs_miri(), false),
            ("sanitize_asan", scenario_toml.needs_asan(), true),
        ],
    );
}

#[test]
fn luau_type_definitions_and_workshop_templates_route_without_rust_lint() {
    let root = Path::new("/repo");
    let packages = sample_packages(root);

    let decl = make_plan_with_packages(
        &["crates/historia-luau/types/historia.d.luau".to_owned()],
        root,
        &packages,
    );
    assert_flags(
        "historia.d.luau 变更",
        &[
            ("luau_lint", decl.luau_lint, true),
            ("luau_lint_all", decl.luau_lint_all, true),
            ("scenarios", decl.scenarios, true),
            ("negative_luau", decl.negative_luau, true),
            ("rust", decl.rust, true),
            ("luau_format", decl.luau_format, false),
            ("format", decl.format, false),
        ],
    );
    assert_eq!(
        decl.packages_l1,
        BTreeSet::from(["historia-luau".to_owned()])
    );
    assert!(
        decl.rust_lint_packages.is_empty(),
        "类型声明变更不应触发 Rust lint，实际：{:?}",
        decl.rust_lint_packages
    );

    let template = make_plan_with_packages(&[WORKSHOP_TEMPLATE.to_owned()], root, &packages);
    assert_flags(
        "workshop/template.luau 变更",
        &[
            ("luau_format", template.luau_format, true),
            ("luau_lint", template.luau_lint, true),
            ("scenarios", template.scenarios, true),
            ("rust", template.rust, true),
            ("format", template.format, true),
            (
                "needs_desktop_prereqs",
                template.needs_desktop_prereqs,
                true,
            ),
            ("sanitize_asan", template.needs_asan(), true),
            ("full", template.full, false),
        ],
    );
    assert!(
        template.rust_lint_packages.is_empty(),
        "模板 Luau 变更不应触发 Rust lint，实际：{:?}",
        template.rust_lint_packages
    );
    assert_eq!(
        template.packages_l1,
        BTreeSet::from(["historia-workshop".to_owned()])
    );
    assert_eq!(
        template.packages_l2,
        BTreeSet::from(["historia-bevy".to_owned()])
    );
}

#[test]
fn workshop_legacy_fixture_routes_to_workshop_tests_and_luau_lint() {
    let root = Path::new("/repo");
    let packages = sample_packages(root);
    let fixture = format!("{WORKSHOP_LUAU_DIR}/fixtures/schema-1-package/scenes/story/main.luau");
    let plan = make_plan_with_packages(&[fixture], root, &packages);
    assert_flags(
        "工坊旧版 Luau 夹具变更",
        &[
            ("luau_format", plan.luau_format, true),
            ("luau_lint", plan.luau_lint, true),
            ("rust", plan.rust, true),
            ("full", plan.full, false),
        ],
    );
    assert_eq!(
        plan.packages_l1,
        BTreeSet::from(["historia-workshop".to_owned()])
    );
    assert_eq!(
        plan.packages_l2,
        BTreeSet::from(["historia-bevy".to_owned()])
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
    assert_flags(
        "负例 toolchain 夹具变更",
        &[
            ("negative_luau", neg_toolchain.negative_luau, true),
            ("code", neg_toolchain.code, true),
            ("rust", neg_toolchain.rust, false),
            ("luau_lint", neg_toolchain.luau_lint, false),
            ("luau_format", neg_toolchain.luau_format, false),
        ],
    );
    assert!(
        neg_toolchain.packages().is_empty(),
        "负例 toolchain 夹具不应触发 Rust 测试包，实际：{:?}",
        neg_toolchain.packages()
    );

    let neg_pkg = make_plan_with_packages(
        &["tests/luau/fixtures/negative/packages/incompatible/scenario.toml".to_owned()],
        root,
        &packages,
    );
    assert_flags(
        "负例 packages 夹具变更",
        &[
            ("negative_luau", neg_pkg.negative_luau, true),
            ("rust", neg_pkg.rust, true),
        ],
    );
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
        &["tests/luau/fixtures/positive/packages/rollback/scenes/main/main.luau".to_owned()],
        root,
        &packages,
    );
    assert_flags(
        "正例 packages main.luau 变更",
        &[
            ("scenarios", pos_pkg.scenarios, true),
            ("luau_lint", pos_pkg.luau_lint, true),
            ("luau_format", pos_pkg.luau_format, true),
            ("rust", pos_pkg.rust, true),
        ],
    );
    assert_eq!(
        pos_pkg.packages_l1,
        BTreeSet::from(["historia-luau".to_owned()])
    );

    let pos_pkg_toml = make_plan_with_packages(
        &["tests/luau/fixtures/positive/packages/rollback/scenario.toml".to_owned()],
        root,
        &packages,
    );
    assert_flags(
        "正例 packages scenario.toml 变更",
        &[
            ("scenarios", pos_pkg_toml.scenarios, true),
            ("rust", pos_pkg_toml.rust, true),
            ("luau_lint", pos_pkg_toml.luau_lint, false),
            ("luau_format", pos_pkg_toml.luau_format, false),
        ],
    );

    let script_api = make_plan_with_packages(
        &["tests/luau/fixtures/positive/script-api.luau".to_owned()],
        root,
        &packages,
    );
    assert_flags(
        "script-api.luau 变更",
        &[
            ("luau_lint", script_api.luau_lint, true),
            ("luau_format", script_api.luau_format, true),
            ("rust", script_api.rust, true),
            ("scenarios", script_api.scenarios, false),
        ],
    );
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
    assert_flags(
        "toolchain.d.luau 变更",
        &[
            ("luau_lint", decl_def.luau_lint, true),
            ("luau_lint_all", decl_def.luau_lint_all, true),
            ("negative_luau", decl_def.negative_luau, true),
            ("luau_format", decl_def.luau_format, false),
            ("rust", decl_def.rust, false),
            ("full", decl_def.full, false),
        ],
    );

    let pos_toolchain = make_plan_with_packages(
        &["tests/luau/fixtures/positive/toolchain/typed-function.luau".to_owned()],
        root,
        &packages,
    );
    assert_flags(
        "正例 toolchain 夹具变更",
        &[
            ("luau_lint", pos_toolchain.luau_lint, true),
            ("luau_lint_all", pos_toolchain.luau_lint_all, true),
            ("luau_format", pos_toolchain.luau_format, true),
            ("negative_luau", pos_toolchain.negative_luau, true),
            ("rust", pos_toolchain.rust, false),
            ("full", pos_toolchain.full, false),
        ],
    );
}

#[test]
fn dependency_policy_and_ci_workflow_files_route_without_rust_builds() {
    let root = Path::new("/repo");
    let packages = sample_packages(root);

    let deny = make_plan_with_packages(&["deny.toml".to_owned()], root, &packages);
    assert_flags(
        "deny.toml 变更",
        &[
            ("cargo_deps", deny.cargo_deps, true),
            ("code", deny.code, false),
            ("format", deny.format, false),
            ("rust", deny.rust, false),
            ("runner_tests", deny.runner_tests, false),
            ("full", deny.full, false),
        ],
    );

    let dependabot =
        make_plan_with_packages(&[".github/dependabot.yml".to_owned()], root, &packages);
    assert_flags(
        ".github/dependabot.yml 变更",
        &[
            ("runner_tests", dependabot.runner_tests, true),
            ("cargo_deps", dependabot.cargo_deps, false),
            ("code", dependabot.code, false),
            ("rust", dependabot.rust, false),
            ("full", dependabot.full, false),
        ],
    );

    for path in [
        ".github/workflows/ci.yml",
        ".github/workflows/desktop-rehearsal.yml",
        ".github/workflows/weekly.yml",
        ".github/workflows/cold-start.yml",
        ".github/actions/changed-paths/action.yml",
        ".github/actions/desktop-candidate/action.yml",
        ".github/actions/desktop-candidate/handoff.sh",
    ] {
        let plan = make_plan_with_packages(&[path.to_owned()], root, &packages);
        assert_flags(
            path,
            &[
                ("runner_tests", plan.runner_tests, true),
                ("rust", plan.rust, false),
                ("code", plan.code, false),
                ("full", plan.full, false),
                ("full_tests", plan.full_tests, false),
                ("needs_desktop_prereqs", plan.needs_desktop_prereqs, false),
            ],
        );
        assert!(plan.packages_l1.is_empty(), "{path} 不应选择 L1 包");
        assert!(plan.packages_l2.is_empty(), "{path} 不应选择 L2 包");
        assert!(plan.miri_packages.is_empty(), "{path} 不应选择 Miri 目标");
        assert!(plan.asan_packages.is_empty(), "{path} 不应选择 ASan 目标");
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
    assert_flags(
        "linux-desktop-prereqs action 变更",
        &[
            ("runner_tests", desktop_action.runner_tests, true),
            (
                "needs_desktop_prereqs",
                desktop_action.needs_desktop_prereqs,
                true,
            ),
            ("rust", desktop_action.rust, true),
        ],
    );
    assert_eq!(
        desktop_action.packages_l1,
        BTreeSet::from(["historia-bevy".to_owned()])
    );

    let tools = make_plan_with_packages(
        &[".github/actions/luau-tool-cache/action.yml".to_owned()],
        root,
        &packages,
    );
    assert_flags(
        "脚本工具缓存变更",
        &[
            ("runner_tests", tools.runner_tests, true),
            ("negative_luau", tools.negative_luau, true),
            ("full", tools.full, false),
        ],
    );
    assert_eq!(tools.packages(), BTreeSet::new());
}

#[test]
fn hooks_assets_and_vscode_settings_route_to_their_target_checks() {
    let root = Path::new("/repo");
    let packages = sample_packages(root);

    let hooks = make_plan_with_packages(&[".githooks/hooks.rs".to_owned()], root, &packages);
    assert_flags(
        ".githooks/hooks.rs 变更",
        &[("rust", hooks.rust, true), ("hooks", hooks.hooks, true)],
    );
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
    assert_flags(
        "assets 字体变更",
        &[
            ("rust", assets.rust, true),
            ("needs_desktop_prereqs", assets.needs_desktop_prereqs, true),
            ("miri", assets.needs_miri(), false),
        ],
    );
    assert_eq!(
        assets.packages_l1,
        BTreeSet::from(["historia-bevy".to_owned()])
    );
    assert_eq!(
        assets.rust_lint_packages,
        BTreeSet::from(["historia-bevy".to_owned()])
    );

    let vscode = make_plan_with_packages(&[".vscode/settings.json".to_owned()], root, &packages);
    assert_flags(
        ".vscode/settings.json 变更",
        &[
            ("luau_lint", vscode.luau_lint, true),
            ("luau_lint_all", vscode.luau_lint_all, true),
            ("code", vscode.code, true),
            ("rust", vscode.rust, false),
            ("format", vscode.format, false),
        ],
    );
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
    assert_flags(
        "historia-core Cargo.toml 变更",
        &[
            ("cargo_deps", manifest.cargo_deps, true),
            ("layering", manifest.layering, true),
            ("rust", manifest.rust, true),
            ("full", manifest.full, false),
        ],
    );
    assert_eq!(
        manifest.packages_l1,
        BTreeSet::from(["historia-core".to_owned()])
    );

    let integration = make_plan_with_packages(
        &["tests/rust/scenario_migration.rs".to_owned()],
        root,
        &packages,
    );
    assert_flags(
        "tests/rust/scenario_migration.rs 变更",
        &[
            ("rust", integration.rust, true),
            ("full", integration.full, false),
        ],
    );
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
        assert_flags(
            fallback,
            &[
                ("full", plan.full, true),
                ("full_tests", plan.full_tests, true),
                ("code", plan.code, true),
                ("format", plan.format, true),
                ("rust", plan.rust, true),
                ("luau_lint_all", plan.luau_lint_all, true),
                ("luau_format_all", plan.luau_format_all, true),
                ("layering", plan.layering, true),
                ("scenarios", plan.scenarios, true),
                ("negative_luau", plan.negative_luau, true),
                ("hooks", plan.hooks, true),
                ("miri", plan.needs_miri(), true),
                ("sanitize_asan", plan.needs_asan(), true),
                ("needs_desktop_prereqs", plan.needs_desktop_prereqs, true),
            ],
        );
        assert_eq!(plan.packages().len(), packages.len(), "{fallback}");
        assert_eq!(plan.rust_lint_packages.len(), packages.len(), "{fallback}");
        assert_eq!(
            plan.miri_packages,
            BTreeSet::from(["historia-core".to_owned(), "xtask".to_owned()]),
            "{fallback}"
        );
        assert_eq!(
            plan.asan_packages,
            BTreeSet::from([
                "historia-core".to_owned(),
                "historia-luau".to_owned(),
                "historia-workshop".to_owned(),
                "xtask".to_owned(),
            ]),
            "{fallback}"
        );
    }
}

#[test]
fn empty_ci_output_sets_full_scope_and_all_fields() -> Result {
    let root = Path::new("/repo");
    let packages = sample_packages(root);

    let empty_plan = make_plan_with_packages(&[], root, &packages);
    assert_flags(
        "空变更路径列表",
        &[
            ("full", empty_plan.full, true),
            ("full_tests", empty_plan.full_tests, true),
            ("format", empty_plan.format, true),
            ("code", empty_plan.code, true),
        ],
    );
    assert_eq!(empty_plan.packages().len(), packages.len());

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
        "miri_packages=[\"historia-core\",\"xtask\"]",
        "sanitize_asan=true",
        "asan_packages=[\"historia-core\",\"historia-luau\",\"historia-workshop\",\"xtask\"]",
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
            .any(|line| line.starts_with("full_scope=")),
        "本地输出不应包含 full_scope=\n{local_outputs}"
    );
    assert!(
        local_outputs.lines().any(|line| line == "format=false"),
        "本地输出缺少 format=false\n{local_outputs}"
    );
    for expected in ["miri_packages=[]", "asan_packages=[]"] {
        assert!(
            local_outputs.lines().any(|line| line == expected),
            "默认计划应输出空诊断目标 {expected}\n{local_outputs}"
        );
    }
    assert!(
        local_outputs.lines().any(|line| line == "changed_paths=[]"),
        "本地输出缺少 changed_paths=[]\n{local_outputs}"
    );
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
    assert_flags(
        "is_truthy_flag",
        &[
            ("\"true\"", is_truthy_flag("true"), true),
            ("\" TRUE \"", is_truthy_flag(" TRUE "), true),
            ("\"false\"", is_truthy_flag("false"), false),
            ("\"1\"", is_truthy_flag("1"), false),
        ],
    );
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
    assert!(
        forced.lines().any(|line| line == "full_scope=true"),
        "强制全量输出缺少 full_scope=true\n{forced}"
    );
    assert!(
        forced.lines().any(|line| line == "full_tests=true"),
        "强制全量输出缺少 full_tests=true\n{forced}"
    );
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

    let real_luau = "scenarios/verification/scenes/ferry/main.luau".to_owned();
    let deleted_luau = "scenarios/verification/scenes/ferry/deleted.luau".to_owned();
    let neg_luau = "tests/luau/fixtures/negative/toolchain/formatting.luau".to_owned();

    let fmt_plan = changed_format_plan(
        &[real_luau.clone(), deleted_luau.clone(), neg_luau.clone()],
        &project,
    )?;
    assert_eq!(
        fmt_plan.luau_files,
        vec![std::path::PathBuf::from(&real_luau)]
    );
    assert_flags(
        "混合 Luau 格式化计划",
        &[
            ("luau_all", fmt_plan.luau_all, false),
            ("full", fmt_plan.full, false),
        ],
    );
    assert!(
        fmt_plan.rust_packages.is_empty(),
        "纯 Luau 格式化计划不应包含 Rust 包，实际：{:?}",
        fmt_plan.rust_packages
    );

    let deleted_only_fmt = changed_format_plan(std::slice::from_ref(&deleted_luau), &project)?;
    assert!(
        deleted_only_fmt.luau_files.is_empty(),
        "仅已删除 Luau 文件不应产生格式化目标，实际：{:?}",
        deleted_only_fmt.luau_files
    );
    assert_flags(
        "仅已删除 Luau 格式化计划",
        &[("luau_all", deleted_only_fmt.luau_all, false)],
    );

    let neg_only_fmt = changed_format_plan(std::slice::from_ref(&neg_luau), &project)?;
    assert!(
        neg_only_fmt.luau_files.is_empty(),
        "仅负例 Luau 夹具不应产生格式化目标，实际：{:?}",
        neg_only_fmt.luau_files
    );
    assert_flags(
        "仅负例 Luau 格式化计划",
        &[
            ("luau_all", neg_only_fmt.luau_all, false),
            ("full", neg_only_fmt.full, false),
        ],
    );

    let checks_fmt = changed_format_plan(&["crates/xtask/src/checks.rs".to_owned()], &project)?;
    assert_flags(
        "crates/xtask/src/checks.rs 格式化计划",
        &[("luau_all", checks_fmt.luau_all, true)],
    );
    assert_eq!(
        checks_fmt.rust_packages,
        BTreeSet::from(["xtask".to_owned()])
    );
    assert!(
        root.join(&real_luau).is_file(),
        "测试夹具文件应存在：{}",
        root.join(&real_luau).display()
    );
    Ok(())
}

#[cfg(not(miri))]
#[test]
fn changed_lint_plan_filters_deleted_and_negative_luau_and_expands_declarations() -> Result {
    let project = Project::load()?;

    let real_luau = "scenarios/verification/scenes/ferry/main.luau".to_owned();
    let deleted_luau = "scenarios/verification/scenes/ferry/deleted.luau".to_owned();
    let neg_luau = "tests/luau/fixtures/negative/toolchain/formatting.luau".to_owned();

    let lint_plan = changed_lint_plan(
        &[real_luau.clone(), deleted_luau, neg_luau.clone()],
        &project,
    )?;
    assert_flags(
        "混合 Luau 静态检查计划",
        &[
            ("luau", lint_plan.luau, true),
            ("luau_all", lint_plan.luau_all, false),
            ("scenarios", lint_plan.scenarios, true),
            ("negative_luau", lint_plan.negative_luau, true),
            ("full", lint_plan.full, false),
        ],
    );
    assert_eq!(
        lint_plan.luau_files,
        vec![std::path::PathBuf::from(&real_luau)]
    );

    let neg_only_lint = changed_lint_plan(&[neg_luau], &project)?;
    assert_flags(
        "仅负例 Luau 静态检查计划",
        &[
            ("luau", neg_only_lint.luau, false),
            ("luau_all", neg_only_lint.luau_all, false),
            ("negative_luau", neg_only_lint.negative_luau, true),
        ],
    );
    assert!(
        neg_only_lint.luau_files.is_empty(),
        "仅负例 Luau 夹具不应产生增量 Luau 文件列表，实际：{:?}",
        neg_only_lint.luau_files
    );

    let decl_lint = changed_lint_plan(
        &["crates/historia-luau/types/historia.d.luau".to_owned()],
        &project,
    )?;
    assert_flags(
        "historia.d.luau 静态检查计划",
        &[
            ("luau", decl_lint.luau, true),
            ("luau_all", decl_lint.luau_all, true),
            ("scenarios", decl_lint.scenarios, true),
            ("negative_luau", decl_lint.negative_luau, true),
        ],
    );
    assert!(
        decl_lint.luau_files.is_empty(),
        "全量 Luau lint 模式下 luau_files 应为空，实际：{:?}",
        decl_lint.luau_files
    );
    Ok(())
}

#[cfg(not(miri))]
#[test]
fn workspace_metadata_plan_matches_independent_lower_layer_dependencies() -> Result {
    let project = Project::load()?;

    // 真实 workspace cargo metadata 验证：确保与样板一致。
    let core_plan = make_plan(&["crates/historia-core/src/model.rs".to_owned()], &project)?;
    assert_eq!(
        core_plan.packages(),
        BTreeSet::from([
            "historia-core".to_owned(),
            "historia-luau".to_owned(),
            "historia-bevy".to_owned(),
            "historia-workshop".to_owned(),
            "xtask".to_owned(),
        ])
    );
    assert_flags(
        "workspace metadata historia-core 变更",
        &[
            ("full_tests", core_plan.full_tests, true),
            ("full", core_plan.full, false),
        ],
    );
    let workshop_plan = make_plan(
        &["crates/historia-workshop/src/workshop.rs".to_owned()],
        &project,
    )?;
    assert_eq!(
        workshop_plan.packages(),
        BTreeSet::from(["historia-workshop".to_owned(), "historia-bevy".to_owned()])
    );
    Ok(())
}

#[test]
fn changed_paths_action_and_ci_workflow_expose_all_selector_outputs() -> Result {
    let action = include_str!("../../../../.github/actions/changed-paths/action.yml");
    let workflow = aoidos_platform::normalize_line_endings(include_str!(
        "../../../../.github/workflows/ci.yml"
    ));

    let mut buffer = Vec::new();
    write_plan_output(&Plan::default(), &[], true, &mut buffer)?;
    let keys = String::from_utf8(buffer)?
        .lines()
        .filter_map(|line| line.split_once('=').map(|(key, _)| key.to_owned()))
        .collect::<Vec<_>>();
    assert_eq!(keys.len(), 26);

    for key in &keys {
        let output_decl = format!("  {key}:");
        let output_expr = format!("value: ${{{{ steps.filter.outputs.{key} }}}}");
        let job_expr = format!("{key}: ${{{{ steps.filter.outputs.{key} }}}}");
        assert!(
            action.contains(&output_decl),
            "changed-paths/action.yml 缺少输出声明 {key}"
        );
        assert!(
            action.contains(&output_expr),
            "changed-paths/action.yml 缺少输出表达式 {key}"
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
        "if: needs.changes.outputs.rust_lint_packages != '[]'",
        "package: ${{ fromJSON(needs.changes.outputs.rust_lint_packages) }}",
        "cargo lint clippy --package \"$CLIPPY_PACKAGE\" --check",
        "cargo lint luau --changed --check",
        "cargo lint layering --check",
        "cargo lint scenarios --check",
        "cargo lint negative-luau --check",
        "if: needs.changes.outputs.test_packages_l1 != '[]'",
        "package: ${{ fromJSON(needs.changes.outputs.test_packages_l1) }}",
        "&& needs.changes.outputs.test_packages_l2 != '[]'",
        "package: ${{ fromJSON(needs.changes.outputs.test_packages_l2) }}",
        "cargo run --quiet --locked --package xtask -- test-rust \"[\\\"$TEST_PACKAGE\\\"]\"",
        "needs: [changes, test-l1, test-l2]",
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
    assert!(
        condition.contains(concat!(
            "&& (needs.changes.outputs.code == 'true' ",
            "|| needs.changes.outputs.cargo_deps == 'true' ",
            "|| needs.changes.outputs.runner_tests == 'true')",
        )),
        "main-full-tests 条件缺少 code/cargo_deps/runner_tests 门控：{condition}"
    );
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
        let dir = crate::tools::Staging::create(&std::env::temp_dir(), "historia changed paths")?;
        let output_path = dir.path().join("output");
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
        let output = std::process::Command::new("/bin/bash")
            .args(["-c", &format!("{harness}\n{script}")])
            .env_clear()
            .env("PATH", "/nonexistent")
            .env("GITHUB_OUTPUT", &output_path)
            .env("EVENT_NAME", event)
            .env("BASE_REF", "main")
            .env("BEFORE", before)
            .env("DIFF_MODE", diff_mode)
            .output()?;
        if !output.status.success() {
            return Err(format!(
                "changed-paths 脚本执行失败：{}",
                String::from_utf8_lossy(&output.stderr)
            )
            .into());
        }
        Ok(std::fs::read_to_string(output_path)?)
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
            fallback.contains("full_scope=true\n"),
            "{event}/{before}/{mode} 缺少 full_scope=true：{fallback}"
        );
        assert!(
            fallback.contains("changed_paths=[]\n"),
            "{event}/{before}/{mode} 缺少 changed_paths=[]：{fallback}"
        );
    }
    Ok(())
}

#[cfg(not(miri))]
#[test]
fn local_changed_paths_collects_committed_staged_unstaged_and_unicode_untracked_files() -> Result {
    let repo = crate::tools::Staging::create(&std::env::temp_dir(), "historia local changes")?;
    let repo_dir = repo.path();

    let run_git = |args: &[&str]| -> Result {
        let output = std::process::Command::new("git")
            .current_dir(repo_dir)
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

    run_git(&["init", "-b", "main"])?;

    std::fs::write(repo_dir.join("README.md"), "init\n")?;
    run_git(&["add", "README.md"])?;
    run_git(&[
        "-c",
        "user.name=Test User",
        "-c",
        "user.email=test@example.com",
        "-c",
        "commit.gpgsign=false",
        "commit",
        "-m",
        "initial commit",
    ])?;
    run_git(&["checkout", "-b", "feature"])?;

    std::fs::write(repo_dir.join("committed.txt"), "committed\n")?;
    run_git(&["add", "committed.txt"])?;
    run_git(&[
        "-c",
        "user.name=Test User",
        "-c",
        "user.email=test@example.com",
        "-c",
        "commit.gpgsign=false",
        "commit",
        "-m",
        "feature commit",
    ])?;

    std::fs::write(repo_dir.join("staged.txt"), "staged\n")?;
    run_git(&["add", "staged.txt"])?;

    std::fs::write(repo_dir.join("README.md"), "modified\n")?;

    let unicode_dir = repo_dir.join("笔记 目录");
    std::fs::create_dir_all(&unicode_dir)?;
    std::fs::write(unicode_dir.join("测试.md"), "untracked unicode\n")?;

    let collected = local_changed_paths(repo_dir, "main")?;
    assert_eq!(
        collected,
        vec![
            "README.md".to_owned(),
            "committed.txt".to_owned(),
            "staged.txt".to_owned(),
            "笔记 目录/测试.md".to_owned(),
        ]
    );
    assert!(
        local_changed_paths(repo_dir, "missing-branch").is_err(),
        "不存在的基线分支应报错"
    );
    Ok(())
}
