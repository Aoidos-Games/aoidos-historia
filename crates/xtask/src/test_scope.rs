//! PR 与本地共用的受影响路径分类、反向依赖闭包与增量检查规划（纯规划叶模块）。

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::process::Command;

use serde_json::Value;

use crate::Result;
use crate::command;
use crate::paths::{
    self, LUAU_DEFINITIONS, NEGATIVE_FIXTURES, NEGATIVE_PACKAGES_DIR, POSITIVE_PACKAGE_ROOTS,
    Project, SCRIPT_API_FIXTURE, TOOLCHAIN_DEFINITIONS_DIR, TOOLCHAIN_POSITIVE_DIR,
    WORKSHOP_LUAU_DIR, WORKSHOP_TEMPLATE,
};

#[cfg(test)]
mod tests;

const DEFAULT_BASE_REF: &str = "origin/main";

/// 基于变更路径和 Cargo 反向依赖推导出的增量检查与测试计划。
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Plan {
    pub(crate) code: bool,
    pub(crate) format: bool,
    pub(crate) luau_format: bool,
    pub(crate) luau_format_all: bool,
    pub(crate) cargo_deps: bool,
    pub(crate) rust: bool,
    pub(crate) rust_lint_packages: BTreeSet<String>,
    pub(crate) rust_format_packages: BTreeSet<String>,
    pub(crate) luau_lint: bool,
    pub(crate) luau_lint_all: bool,
    pub(crate) layering: bool,
    pub(crate) scenarios: bool,
    pub(crate) negative_luau: bool,
    pub(crate) hooks: bool,
    pub(crate) runner_tests: bool,
    pub(crate) packages_l1: BTreeSet<String>,
    pub(crate) packages_l2: BTreeSet<String>,
    pub(crate) needs_desktop_prereqs: bool,
    pub(crate) miri: bool,
    pub(crate) sanitize_asan: bool,
    pub(crate) full_tests: bool,
    pub(crate) full: bool,
}

/// 增量格式化检查所需执行的包与 Luau 范围。
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct FormatPlan {
    pub(crate) rust_packages: BTreeSet<String>,
    pub(crate) luau_files: Vec<PathBuf>,
    pub(crate) luau_all: bool,
    pub(crate) full: bool,
}

/// 增量静态检查所需执行的 Rust、Luau、分层与夹具域。
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct ChangedLintPlan {
    pub(crate) rust_packages: BTreeSet<String>,
    pub(crate) luau: bool,
    pub(crate) luau_files: Vec<PathBuf>,
    pub(crate) luau_all: bool,
    pub(crate) layering: bool,
    pub(crate) scenarios: bool,
    pub(crate) negative_luau: bool,
    pub(crate) full: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct Package {
    manifest: PathBuf,
    targets: Vec<PathBuf>,
    dependencies: Vec<String>,
}

pub(crate) type Packages = BTreeMap<String, Package>;

impl Plan {
    pub(crate) fn packages(&self) -> BTreeSet<String> {
        self.packages_l1.union(&self.packages_l2).cloned().collect()
    }

    pub(crate) fn write_github_outputs(&self, mut output: impl Write) -> Result {
        let packages = json_array(&self.packages())?;
        let packages_l1 = json_array(&self.packages_l1)?;
        let packages_l2 = json_array(&self.packages_l2)?;
        let rust_lint_packages = json_array(&self.rust_lint_packages)?;
        let rust_format_packages = json_array(&self.rust_format_packages)?;
        let full_tests = self.full || self.full_tests;

        writeln!(output, "code={}", self.code)?;
        writeln!(output, "format={}", self.format)?;
        writeln!(output, "luau_format={}", self.luau_format)?;
        writeln!(output, "luau_format_all={}", self.luau_format_all)?;
        writeln!(output, "cargo_deps={}", self.cargo_deps)?;
        writeln!(output, "rust={}", self.rust)?;
        writeln!(output, "rust_lint_packages={rust_lint_packages}")?;
        writeln!(output, "rust_format_packages={rust_format_packages}")?;
        writeln!(output, "luau_lint={}", self.luau_lint)?;
        writeln!(output, "luau_lint_all={}", self.luau_lint_all)?;
        writeln!(output, "layering={}", self.layering)?;
        writeln!(output, "scenarios={}", self.scenarios)?;
        writeln!(output, "negative_luau={}", self.negative_luau)?;
        writeln!(output, "hooks={}", self.hooks)?;
        writeln!(output, "runner_tests={}", self.runner_tests)?;
        writeln!(output, "test_packages={packages}")?;
        writeln!(output, "test_packages_l1={packages_l1}")?;
        writeln!(output, "test_packages_l2={packages_l2}")?;
        writeln!(
            output,
            "needs_desktop_prereqs={}",
            self.needs_desktop_prereqs
        )?;
        writeln!(output, "miri={}", self.miri)?;
        writeln!(output, "sanitize_asan={}", self.sanitize_asan)?;
        writeln!(output, "full_tests={full_tests}")?;
        Ok(())
    }
}

/// 读取变更文件并打印测试与检查范围；`--ci` 从标准输入读取路径并输出 GitHub Actions 变量。
pub(crate) fn print_plan(project: &Project, arguments: &[&str]) -> Result {
    let (ci_input, base) = parse_plan_args(arguments)?;
    let paths = if ci_input {
        let mut input = String::new();
        io::stdin().read_to_string(&mut input)?;
        input
            .lines()
            .filter(|line| !line.is_empty())
            .map(str::to_owned)
            .collect::<Vec<_>>()
    } else {
        changed_paths(project, base)?
    };
    let force_full = force_full_scope();
    let plan = if force_full {
        make_plan(&[], project)?
    } else if paths.is_empty() && !ci_input {
        Plan::default()
    } else {
        make_plan(&paths, project)?
    };
    write_plan_output_with_force(&plan, &paths, ci_input, force_full, io::stdout().lock())?;
    eprintln!(
        "测试选择：L1={}；L2={}；完整回退={}",
        display_set(&plan.packages_l1),
        display_set(&plan.packages_l2),
        plan.full
    );
    Ok(())
}

/// 根据给定的包列表或 `--workspace` 运行 `cargo check --benches` 与 `cargo test`。
pub(crate) fn run_rust_packages(project: &Project, arguments: &[&str]) -> Result {
    let [argument] = arguments else {
        return Err(
            "用法：cargo run --locked --package xtask -- test-rust '<JSON package list>|--workspace'"
                .into(),
        );
    };
    if *argument == "--workspace" {
        return run_workspace_rust_tests(project);
    }
    let packages: Vec<String> = serde_json::from_str(argument)
        .map_err(|error| format!("解析 Rust package 列表失败：{error}"))?;
    if packages.iter().any(String::is_empty) {
        return Err("Rust package 列表包含空名称".into());
    }
    let packages: BTreeSet<String> = packages.into_iter().collect();
    run_rust_packages_set(project, &packages)
}

/// 解析当前变更并返回 `(paths, Plan)`；无变更且未强制全量时返回 `None`。
pub(crate) fn resolve_changed_plan(
    project: &Project,
    base: &str,
) -> Result<Option<(Vec<String>, Plan)>> {
    if force_full_scope() {
        return Ok(Some((Vec::new(), make_plan(&[], project)?)));
    }
    let paths = changed_paths(project, base)?;
    if paths.is_empty() {
        return Ok(None);
    }
    let plan = make_plan(&paths, project)?;
    Ok(Some((paths, plan)))
}

/// 优先读取 CI 注入的 `HISTORIA_CHANGED_PATHS_JSON`，否则与本地 Git 基线比较差异。
pub(crate) fn changed_paths(project: &Project, base: &str) -> Result<Vec<String>> {
    if let Some(paths) = std::env::var_os("HISTORIA_CHANGED_PATHS_JSON") {
        return parse_changed_paths_env(&paths.to_string_lossy());
    }
    local_changed_paths(project.root(), base)
}

fn parse_changed_paths_env(raw: &str) -> Result<Vec<String>> {
    let paths: Vec<String> = serde_json::from_str(raw)?;
    if paths.iter().any(String::is_empty) {
        return Err("变更路径列表包含空路径".into());
    }
    Ok(paths)
}

/// 当 `HISTORIA_FORCE_FULL=true` 时强制将所有增量检查提升为全量范围。
pub(crate) fn force_full_scope() -> bool {
    std::env::var("HISTORIA_FORCE_FULL").is_ok_and(|value| is_truthy_flag(&value))
}

fn is_truthy_flag(raw: &str) -> bool {
    raw.trim().eq_ignore_ascii_case("true")
}

/// 从已计算的 `Plan` 与路径清单派生增量格式化范围。
pub(crate) fn format_plan_from(plan: &Plan, paths: &[String], root: &Path) -> FormatPlan {
    let luau_files = if plan.full || plan.luau_format_all || !plan.luau_format {
        Vec::new()
    } else {
        paths::changed_luau_sources(root, paths)
    };
    FormatPlan {
        rust_packages: plan.rust_format_packages.clone(),
        luau_files,
        luau_all: plan.luau_format_all || plan.full,
        full: plan.full,
    }
}

/// 从已计算的 `Plan` 与路径清单派生增量静态检查范围。
pub(crate) fn lint_plan_from(plan: &Plan, paths: &[String], root: &Path) -> ChangedLintPlan {
    let luau_files = if plan.full || plan.luau_lint_all || !plan.luau_lint {
        Vec::new()
    } else {
        paths::changed_luau_sources(root, paths)
    };
    ChangedLintPlan {
        rust_packages: plan.rust_lint_packages.clone(),
        luau: plan.luau_lint,
        luau_files,
        luau_all: plan.luau_lint_all || plan.full,
        layering: plan.layering,
        scenarios: plan.scenarios,
        negative_luau: plan.negative_luau,
        full: plan.full,
    }
}

pub(crate) fn make_plan(paths: &[String], project: &Project) -> Result<Plan> {
    let packages = cargo_packages(project)?;
    Ok(make_plan_with_packages(paths, project.root(), &packages))
}

fn run_workspace_rust_tests(project: &Project) -> Result {
    command::run(
        project
            .cargo()
            .args(["check", "--locked", "--workspace", "--benches"]),
    )?;
    command::run(project.cargo().args(["test", "--locked", "--workspace"]))
}

pub(crate) fn run_rust_packages_set(project: &Project, packages: &BTreeSet<String>) -> Result {
    println!("Rust 测试 package：{}", display_set(packages));
    if packages.is_empty() {
        return Ok(());
    }
    let mut check = project.cargo();
    check.args(["check", "--locked", "--benches"]);
    let mut test = project.cargo();
    test.args(["test", "--locked"]);
    for package in packages {
        check.args(["-p", package]);
        test.args(["-p", package]);
    }
    command::run(&mut check)?;
    command::run(&mut test)
}

fn parse_plan_args<'a>(arguments: &[&'a str]) -> Result<(bool, &'a str)> {
    match arguments {
        [] => Ok((false, DEFAULT_BASE_REF)),
        ["--ci"] => Ok((true, DEFAULT_BASE_REF)),
        ["--base", reference] => Ok((false, *reference)),
        _ => Err("用法：cargo test-plan [--ci | --base <ref>]".into()),
    }
}

pub(crate) fn parse_base_args<'a>(arguments: &[&'a str], usage: &str) -> Result<&'a str> {
    match arguments {
        [] => Ok(DEFAULT_BASE_REF),
        ["--base", reference] => Ok(*reference),
        _ => Err(format!("用法：{usage}").into()),
    }
}

pub(crate) fn parse_scope_args<'a>(arguments: &[&'a str]) -> Result<(&'a str, &'a str)> {
    let mut scope = None;
    let mut base = DEFAULT_BASE_REF;
    let mut index = 0;
    while index < arguments.len() {
        let argument = arguments[index];
        if argument == "--base" {
            index += 1;
            let Some(reference) = arguments.get(index) else {
                return Err("--base 后缺少 Git ref".into());
            };
            base = *reference;
        } else if matches!(argument, "l1" | "l2" | "all") && scope.is_none() {
            scope = Some(argument);
        } else {
            return Err(format!(
                "未知 test-scope 参数：{argument}\n用法：cargo test-scope [l1|l2|all] [--base <ref>]"
            )
            .into());
        }
        index += 1;
    }
    Ok((scope.unwrap_or("all"), base))
}

pub(crate) fn selected_packages(scope: &str, plan: &Plan) -> Result<BTreeSet<String>> {
    if plan.full {
        return Ok(plan.packages());
    }
    match scope {
        "l1" => Ok(plan.packages_l1.clone()),
        "l2" => Ok(plan.packages_l2.clone()),
        "all" => Ok(plan.packages()),
        _ => Err("范围须为 l1、l2 或 all".into()),
    }
}

fn write_plan_output_with_force(
    plan: &Plan,
    paths: &[String],
    ci_input: bool,
    force_full: bool,
    mut output: impl Write,
) -> Result {
    plan.write_github_outputs(&mut output)?;
    if ci_input {
        writeln!(output, "full_scope={}", paths.is_empty() || force_full)?;
    }
    writeln!(output, "changed_paths={}", serde_json::to_string(paths)?)?;
    Ok(())
}

fn local_changed_paths(root: &Path, base: &str) -> Result<Vec<String>> {
    let merge_base = git_output(root, ["merge-base", base, "HEAD"])?;
    let mut paths = BTreeSet::new();
    for args in [
        vec![
            "-c",
            "core.quotePath=false",
            "diff",
            "--no-renames",
            "--name-only",
            merge_base.trim(),
            "HEAD",
        ],
        vec![
            "-c",
            "core.quotePath=false",
            "diff",
            "--no-renames",
            "--name-only",
            "HEAD",
        ],
        vec![
            "-c",
            "core.quotePath=false",
            "diff",
            "--cached",
            "--no-renames",
            "--name-only",
        ],
        vec![
            "-c",
            "core.quotePath=false",
            "ls-files",
            "--others",
            "--exclude-standard",
        ],
    ] {
        let output = git_output(root, args)?;
        paths.extend(
            output
                .lines()
                .filter(|path| !path.is_empty())
                .map(str::to_owned),
        );
    }
    Ok(paths.into_iter().collect())
}

fn git_output<I, S>(root: &Path, arguments: I) -> Result<String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<std::ffi::OsStr>,
{
    let output = command::output(Command::new("git").current_dir(root).args(arguments))?;
    Ok(String::from_utf8(output.stdout)?)
}

/// 路径分类过程中的只读工作区上下文与可变影响累加器。
struct ScopeCollector<'a> {
    root: &'a Path,
    packages: &'a Packages,
    plan: Plan,
    changed_packages: BTreeSet<String>,
    rust_source_packages: BTreeSet<String>,
}

impl<'a> ScopeCollector<'a> {
    fn new(root: &'a Path, packages: &'a Packages) -> Self {
        Self {
            root,
            packages,
            plan: Plan::default(),
            changed_packages: BTreeSet::new(),
            rust_source_packages: BTreeSet::new(),
        }
    }

    fn mark_changed(&mut self, package: &str) {
        self.changed_packages.insert(package.to_owned());
    }

    fn mark_rust_source(&mut self, package: impl Into<String>) {
        let package = package.into();
        self.changed_packages.insert(package.clone());
        self.rust_source_packages.insert(package);
    }

    fn classify_path(&mut self, path: &str) {
        if is_document_path(path) {
            return;
        }
        if is_root_config(path) {
            self.plan.full = true;
            return;
        }
        if self.classify_ci_and_tooling(path)
            || self.classify_luau_assets(path)
            || self.classify_crate_path(path)
            || self.classify_scenario_and_fixtures(path)
        {
            return;
        }
        // 未登记路径保守回退全量，避免选择器滞后时漏检。
        self.plan.full = true;
    }

    /// 分类 CI 配置、依赖策略、Git hooks 与桌面资源路径。
    fn classify_ci_and_tooling(&mut self, path: &str) -> bool {
        if path == "deny.toml" {
            self.plan.cargo_deps = true;
            return true;
        }
        if matches!(
            path,
            ".github/dependabot.yml"
                | ".github/workflows/ci.yml"
                | ".github/workflows/nightly.yml"
                | ".github/workflows/cold-start.yml"
        ) || path.starts_with(".github/actions/changed-paths/")
        {
            self.plan.runner_tests = true;
            return true;
        }
        if path.starts_with(".github/actions/linux-apt-install/")
            || path.starts_with(".github/actions/linux-desktop-prereqs/")
        {
            self.plan.needs_desktop_prereqs = true;
            self.plan.rust = true;
            self.mark_changed("historia-bevy");
            return true;
        }
        if path.starts_with(".github/actions/project-toolchain/")
            || path.starts_with(".github/actions/cargo-tool-cache/")
            || path.starts_with(".github/actions/rust-deps-cache/")
        {
            self.plan.runner_tests = true;
            self.plan.cargo_deps = true;
            self.plan.luau_format = true;
            self.plan.luau_format_all = true;
            self.plan.luau_lint = true;
            self.plan.luau_lint_all = true;
            self.plan.rust = true;
            self.mark_rust_source("xtask");
            return true;
        }
        if path.starts_with(".githooks/") {
            self.plan.rust = true;
            self.plan.hooks = true;
            self.mark_rust_source("xtask");
            return true;
        }
        if path.starts_with("assets/") {
            self.plan.rust = true;
            self.mark_rust_source("historia-bevy");
            return true;
        }
        false
    }

    /// 分类位于工作区或 `historia-luau` 内部的 Luau 声明、模板与编辑器配置。
    fn classify_luau_assets(&mut self, path: &str) -> bool {
        if path == ".vscode/settings.json" {
            self.plan.luau_lint = true;
            self.plan.luau_lint_all = true;
            return true;
        }
        if path == LUAU_DEFINITIONS {
            self.plan.luau_lint = true;
            self.plan.luau_lint_all = true;
            self.plan.scenarios = true;
            self.plan.negative_luau = true;
            self.plan.rust = true;
            self.mark_changed("historia-luau");
            return true;
        }
        if path == WORKSHOP_TEMPLATE {
            self.plan.luau_format = true;
            self.plan.luau_lint = true;
            self.plan.scenarios = true;
            self.plan.rust = true;
            self.mark_changed("historia-luau");
            return true;
        }
        if path.starts_with(WORKSHOP_LUAU_DIR) && path.ends_with(".luau") {
            self.plan.luau_format = true;
            self.plan.luau_lint = true;
            self.plan.rust = true;
            self.mark_changed("historia-luau");
            return true;
        }
        false
    }

    /// 分类 crate 清单、`xtask` 与其他 Rust 源码及集成测试路径。
    fn classify_crate_path(&mut self, path: &str) -> bool {
        if is_crate_manifest(path) {
            self.plan.cargo_deps = true;
            self.plan.layering = true;
            self.plan.rust = true;
            if let Some(package) = package_for_path(path, self.packages, self.root) {
                if package == "xtask" {
                    self.plan.runner_tests = true;
                }
                self.mark_rust_source(package);
            } else {
                self.plan.full = true;
            }
            return true;
        }
        if self.classify_xtask_path(path) {
            return true;
        }
        if path.starts_with("crates/") || path.starts_with("tests/rust/") {
            self.plan.rust = true;
            if let Some(package) = package_for_path(path, self.packages, self.root) {
                self.mark_rust_source(package);
            } else {
                self.plan.full = true;
            }
            return true;
        }
        false
    }

    /// 分类 `crates/xtask/` 下各子模块对应的检查域。
    fn classify_xtask_path(&mut self, path: &str) -> bool {
        if !path.starts_with("crates/xtask/") {
            return false;
        }
        self.plan.rust = true;
        self.plan.runner_tests = true;
        self.mark_rust_source("xtask");
        if is_xtask_submodule(path, "layering") {
            self.plan.layering = true;
        } else if is_xtask_submodule(path, "checks") {
            self.plan.luau_lint = true;
            self.plan.luau_lint_all = true;
            self.plan.luau_format = true;
            self.plan.luau_format_all = true;
            self.plan.scenarios = true;
            self.plan.negative_luau = true;
        } else if is_xtask_submodule(path, "diagnostics") {
            self.plan.cargo_deps = true;
            self.plan.miri = true;
            self.plan.sanitize_asan = true;
        } else if is_xtask_submodule(path, "tools") {
            self.plan.cargo_deps = true;
            self.plan.luau_lint = true;
            self.plan.luau_lint_all = true;
            self.plan.luau_format = true;
            self.plan.luau_format_all = true;
            self.plan.negative_luau = true;
            self.plan.hooks = true;
        } else if is_xtask_submodule(path, "hooks") {
            self.plan.hooks = true;
        } else if !is_xtask_submodule(path, "test_scope")
            && !is_xtask_submodule(path, "luau_coverage")
        {
            // main.rs、command.rs、paths.rs 等公共调度边界改动需复验全部检查域。
            enable_all_check_domains(&mut self.plan);
        }
        true
    }

    /// 分类剧本包、正反例夹具与工具链定义路径。
    fn classify_scenario_and_fixtures(&mut self, path: &str) -> bool {
        if path.starts_with(concat!("scenarios", "/")) {
            self.plan.scenarios = true;
            self.plan.luau_lint |= path.ends_with(".luau");
            self.plan.luau_format |= path.ends_with(".luau");
            self.plan.rust = true;
            self.mark_changed("historia-luau");
            self.mark_changed("historia-bevy");
            return true;
        }
        if path.starts_with(&format!("{NEGATIVE_FIXTURES}/")) {
            self.plan.negative_luau = true;
            if path.starts_with(NEGATIVE_PACKAGES_DIR) {
                self.plan.rust = true;
                self.mark_changed("historia-luau");
            }
            return true;
        }
        if path.starts_with(&format!("{}/", POSITIVE_PACKAGE_ROOTS[1])) {
            self.plan.scenarios = true;
            self.plan.luau_lint |= path.ends_with(".luau");
            self.plan.luau_format |= path.ends_with(".luau");
            self.plan.rust = true;
            self.mark_changed("historia-luau");
            return true;
        }
        if path == SCRIPT_API_FIXTURE {
            self.plan.luau_lint = true;
            self.plan.luau_format = true;
            self.plan.rust = true;
            self.mark_changed("historia-luau");
            return true;
        }
        if path.starts_with(TOOLCHAIN_DEFINITIONS_DIR) || path.starts_with(TOOLCHAIN_POSITIVE_DIR) {
            self.plan.luau_lint = true;
            self.plan.luau_lint_all = true;
            self.plan.luau_format |= path.ends_with(".luau") && !path.ends_with(".d.luau");
            self.plan.negative_luau = true;
            return true;
        }
        false
    }
}

fn make_plan_with_packages(paths: &[String], root: &Path, packages: &Packages) -> Plan {
    if !paths.is_empty() && paths.iter().all(|path| is_document_path(path)) {
        return Plan::default();
    }

    let all_packages = packages.keys().cloned().collect::<BTreeSet<_>>();
    let reverse = reverse_dependencies(packages);
    let mut collector = ScopeCollector::new(root, packages);

    if paths.is_empty() {
        collector.plan.full = true;
    } else {
        for path in paths {
            collector.classify_path(path);
        }
    }

    let ScopeCollector {
        mut plan,
        changed_packages,
        rust_source_packages,
        ..
    } = collector;

    expand_dependency_impacts(&mut plan, &changed_packages, &all_packages, &reverse);
    derive_ci_flags(&mut plan, all_packages, rust_source_packages);
    plan
}

fn enable_all_check_domains(plan: &mut Plan) {
    plan.cargo_deps = true;
    plan.rust = true;
    plan.luau_format = true;
    plan.luau_format_all = true;
    plan.luau_lint = true;
    plan.luau_lint_all = true;
    plan.layering = true;
    plan.scenarios = true;
    plan.negative_luau = true;
    plan.hooks = true;
    plan.runner_tests = true;
}

fn expand_dependency_impacts(
    plan: &mut Plan,
    changed_packages: &BTreeSet<String>,
    all_packages: &BTreeSet<String>,
    reverse: &BTreeMap<String, BTreeSet<String>>,
) {
    if plan.full {
        plan.packages_l1.clear();
        plan.packages_l2 = all_packages.clone();
    } else {
        plan.packages_l1 = changed_packages.clone();
        let affected = dependency_closure(changed_packages.clone(), reverse);
        if !affected.is_empty() {
            plan.rust = true;
        }
        plan.packages_l2 = affected.difference(&plan.packages_l1).cloned().collect();
    }
}

fn derive_ci_flags(
    plan: &mut Plan,
    all_packages: BTreeSet<String>,
    mut rust_source_packages: BTreeSet<String>,
) {
    if plan.full {
        enable_all_check_domains(plan);
        rust_source_packages.extend(all_packages.iter().cloned());
    }

    plan.rust_lint_packages = rust_source_packages.clone();
    plan.rust_format_packages = rust_source_packages;

    let test_packages = plan.packages();
    plan.needs_desktop_prereqs = plan.full
        || plan.needs_desktop_prereqs
        || test_packages.contains("historia-bevy")
        || plan.rust_lint_packages.contains("historia-bevy");
    plan.miri = plan.full
        || plan.miri
        || plan.rust_lint_packages.contains("historia-core")
        || plan.rust_lint_packages.contains("xtask");
    plan.sanitize_asan = plan.full
        || plan.sanitize_asan
        || test_packages.contains("historia-core")
        || test_packages.contains("historia-luau")
        || test_packages.contains("xtask");
    plan.full_tests = plan.full || (!all_packages.is_empty() && test_packages == all_packages);
    plan.format = !plan.rust_format_packages.is_empty()
        || plan.luau_format
        || plan.luau_format_all
        || plan.full;
    plan.code = plan.rust
        || plan.scenarios
        || plan.negative_luau
        || plan.luau_lint
        || plan.luau_format
        || plan.layering
        || plan.full;
}

fn is_root_config(path: &str) -> bool {
    matches!(
        path,
        "Cargo.toml"
            | "Cargo.lock"
            | "rust-toolchain.toml"
            | "rustfmt.toml"
            | ".rustfmt.toml"
            | ".luaurc"
            | "stylua.toml"
            | ".stylua.toml"
    ) || path.starts_with(".cargo/")
}

fn is_crate_manifest(path: &str) -> bool {
    path.strip_prefix("crates/")
        .and_then(|rest| rest.strip_suffix("/Cargo.toml"))
        .is_some_and(|crate_dir| !crate_dir.is_empty() && !crate_dir.contains('/'))
}

fn is_xtask_submodule(path: &str, module: &str) -> bool {
    let Some(rest) = path.strip_prefix("crates/xtask/src/") else {
        return false;
    };
    rest == format!("{module}.rs")
        || rest
            .strip_prefix(module)
            .is_some_and(|suffix| suffix.starts_with('/'))
}

fn is_document_path(path: &str) -> bool {
    path.ends_with(".md") || matches!(path, "LICENSE" | ".gitignore" | ".brooks-lint-history.json")
}

fn cargo_packages(project: &Project) -> Result<Packages> {
    let output = command::output(project.cargo().args([
        "metadata",
        "--locked",
        "--no-deps",
        "--format-version",
        "1",
    ]))?;
    let metadata: Value = serde_json::from_slice(&output.stdout)
        .map_err(|error| format!("无法读取 Cargo 元数据：{error}"))?;
    let members = metadata["workspace_members"]
        .as_array()
        .ok_or("Cargo metadata 缺少 workspace_members")?
        .iter()
        .map(|id| id.as_str().ok_or("workspace member id 不是字符串"))
        .collect::<std::result::Result<BTreeSet<_>, _>>()?;
    let mut packages = Packages::new();
    for package in metadata["packages"]
        .as_array()
        .ok_or("Cargo metadata 缺少 packages")?
    {
        let id = package["id"].as_str().ok_or("Cargo package 缺少 id")?;
        if !members.contains(id) {
            continue;
        }
        let name = package["name"]
            .as_str()
            .ok_or("Cargo package 缺少 name")?
            .to_owned();
        let manifest = PathBuf::from(
            package["manifest_path"]
                .as_str()
                .ok_or("Cargo package 缺少 manifest_path")?,
        );
        let targets = package["targets"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|target| target["src_path"].as_str().map(PathBuf::from))
            .collect();
        let dependencies = package["dependencies"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|dependency| dependency["name"].as_str().map(str::to_owned))
            .collect();
        packages.insert(
            name,
            Package {
                manifest,
                targets,
                dependencies,
            },
        );
    }
    Ok(packages)
}

fn reverse_dependencies(packages: &Packages) -> BTreeMap<String, BTreeSet<String>> {
    let mut reverse = BTreeMap::<String, BTreeSet<String>>::new();
    for (consumer, package) in packages {
        for dependency in &package.dependencies {
            if packages.contains_key(dependency) {
                reverse
                    .entry(dependency.clone())
                    .or_default()
                    .insert(consumer.clone());
            }
        }
    }
    reverse
}

fn dependency_closure(
    changed: BTreeSet<String>,
    reverse: &BTreeMap<String, BTreeSet<String>>,
) -> BTreeSet<String> {
    let mut result = changed.clone();
    let mut queue = VecDeque::from_iter(changed);
    while let Some(package) = queue.pop_front() {
        if let Some(consumers) = reverse.get(&package) {
            for consumer in consumers {
                if result.insert(consumer.clone()) {
                    queue.push_back(consumer.clone());
                }
            }
        }
    }
    result
}

fn package_for_path(path: &str, packages: &Packages, root: &Path) -> Option<String> {
    let resolved = normalize_path(&root.join(path));
    packages
        .iter()
        .filter_map(|(name, package)| {
            let manifest = normalize_path(&package.manifest);
            let package_root = normalize_path(package.manifest.parent()?);
            let manifest_match = resolved == manifest || resolved.starts_with(&package_root);
            let target_depth = package
                .targets
                .iter()
                .filter(|source| resolved == normalize_path(source))
                .map(|source| normalize_path(source).components().count())
                .max()
                .unwrap_or(0);
            let root_depth = if manifest_match {
                package_root.components().count()
            } else {
                0
            };
            let depth = root_depth.max(target_depth);
            (depth > 0).then_some((depth, name.clone()))
        })
        .max_by(|left, right| left.0.cmp(&right.0).then(left.1.cmp(&right.1)))
        .map(|(_, name)| name)
}

fn normalize_path(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if !normalized.pop() && !path.is_absolute() {
                    normalized.push(component.as_os_str());
                }
            }
            component => normalized.push(component.as_os_str()),
        }
    }
    normalized
}

fn json_array(values: &BTreeSet<String>) -> std::result::Result<String, serde_json::Error> {
    serde_json::to_string(&values.iter().collect::<Vec<_>>())
}

fn display_set(values: &BTreeSet<String>) -> String {
    if values.is_empty() {
        "无".into()
    } else {
        values.iter().cloned().collect::<Vec<_>>().join(",")
    }
}
