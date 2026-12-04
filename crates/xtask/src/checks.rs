//! 统一执行 Rust 与 Luau 的格式、静态检查、局部范围测试与全量质量校验。

use std::collections::BTreeSet;
use std::fs;
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use crate::Result;
use crate::command::run;
use crate::paths::{
    self, LUAU_DEFINITIONS, LUAU_SOURCE_ROOTS, NEGATIVE_FIXTURES, POSITIVE_PACKAGE_ROOTS, Project,
};
use crate::test_scope::{self, ChangedLintPlan, FormatPlan};
use crate::tools::Tool;

const BAD_FORMAT: &str = "tests/luau/fixtures/negative/toolchain/formatting.luau";
const BAD_TYPE: &str = "tests/luau/fixtures/negative/toolchain/type-mismatch.luau";
const UNUSED_LOCAL: &str = "tests/luau/fixtures/negative/toolchain/unused-local.luau";

pub(super) fn format_all(project: &Project, check: bool) -> Result {
    let mut rustfmt = project.cargo();
    rustfmt.args(["fmt", "--all"]);
    if check {
        rustfmt.args(["--", "--check"]);
    }

    let files = luau_sources(project.root())?;
    if files.is_empty() {
        return run(&mut rustfmt);
    }

    let mut stylua = stylua(project, check)?;
    run(&mut rustfmt)?;
    run(stylua.args(files))
}

pub(super) fn format_changed(project: &Project, check: bool, base: &str) -> Result {
    let Some((paths, plan)) = test_scope::resolve_changed_plan(project, base)? else {
        println!("变更格式检查：没有待检查的文件");
        return Ok(());
    };
    let format_plan = test_scope::format_plan_from(&plan, &paths, project.root());
    execute_format_plan(project, check, &format_plan)
}

fn execute_format_plan(project: &Project, check: bool, plan: &FormatPlan) -> Result {
    if plan.full {
        return format_all(project, check);
    }
    if !plan.rust_packages.is_empty() {
        format_rust_packages(project, &plan.rust_packages, check)?;
    }
    let luau_files = if plan.luau_all {
        luau_sources(project.root())?
    } else {
        plan.luau_files.clone()
    };
    if !luau_files.is_empty() {
        run(stylua(project, check)?.args(luau_files))?;
    }
    Ok(())
}

fn format_rust_packages(project: &Project, packages: &BTreeSet<String>, check: bool) -> Result {
    let mut rustfmt = project.cargo();
    rustfmt.arg("fmt");
    for package in packages {
        rustfmt.args(["--package", package]);
    }
    if check {
        rustfmt.args(["--", "--check"]);
    }
    run(&mut rustfmt)
}

pub(super) fn lint(project: &Project) -> Result {
    crate::layering::check(project)?;
    require_luau_definitions(project)?;
    lint_clippy_workspace(project)?;
    lint_luau_all(project)
}

pub(super) fn lint_changed(project: &Project, base: &str) -> Result {
    let Some((paths, plan)) = test_scope::resolve_changed_plan(project, base)? else {
        println!("变更 lint：没有变更路径");
        return Ok(());
    };
    let lint_plan = test_scope::lint_plan_from(&plan, &paths, project.root());
    execute_lint_plan(project, &lint_plan, true)
}

fn execute_lint_plan(
    project: &Project,
    plan: &ChangedLintPlan,
    include_package_checks: bool,
) -> Result {
    if plan.layering {
        crate::layering::check(project)?;
    }
    if plan.full {
        lint_clippy_workspace(project)?;
    } else if !plan.rust_packages.is_empty() {
        lint_clippy_packages(project, &plan.rust_packages)?;
    }
    if plan.luau {
        require_luau_definitions(project)?;
        let files = if plan.luau_all {
            luau_sources(project.root())?
        } else {
            plan.luau_files.clone()
        };
        if !files.is_empty() {
            run_luau_analyze(project, &files)?;
        }
    }
    if include_package_checks {
        if plan.scenarios {
            scenarios(project)?;
        }
        if plan.negative_luau {
            check_negative_luau_fixtures(project)?;
        }
    }
    Ok(())
}

pub(super) fn lint_clippy(project: &Project, changed: bool, base: &str) -> Result {
    if !changed {
        return lint_clippy_workspace(project);
    }
    let Some((paths, plan)) = test_scope::resolve_changed_plan(project, base)? else {
        println!("Clippy 变更检查：没有受影响的 Rust package");
        return Ok(());
    };
    let lint_plan = test_scope::lint_plan_from(&plan, &paths, project.root());
    if lint_plan.full {
        lint_clippy_workspace(project)
    } else {
        lint_clippy_packages(project, &lint_plan.rust_packages)
    }
}

pub(super) fn lint_luau(project: &Project, changed: bool, base: &str) -> Result {
    require_luau_definitions(project)?;
    if !changed {
        return lint_luau_all(project);
    }
    let Some((paths, plan)) = test_scope::resolve_changed_plan(project, base)? else {
        println!("Luau 变更检查：没有受影响的 Luau 文件");
        return Ok(());
    };
    let lint_plan = test_scope::lint_plan_from(&plan, &paths, project.root());
    if lint_plan.luau_all {
        return lint_luau_all(project);
    }
    if lint_plan.luau && !lint_plan.luau_files.is_empty() {
        return run_luau_analyze(project, &lint_plan.luau_files);
    }
    println!("Luau 变更检查：没有受影响的 Luau 文件");
    Ok(())
}

/// 运行当前变更对应的受影响包测试，以及受影响的剧本与负向夹具验证。
pub(super) fn run_scope(project: &Project, arguments: &[&str]) -> Result {
    let (scope, base) = test_scope::parse_scope_args(arguments)?;
    let Some((paths, plan)) = test_scope::resolve_changed_plan(project, base)? else {
        println!("本地测试范围：{scope}\n工作树相对 {base} 没有变更，无需运行受影响测试。");
        return Ok(());
    };
    println!("本地测试范围：{scope}\n变更路径：{}", paths.len());
    plan.write_github_outputs(io::stdout().lock())?;

    let selected = test_scope::selected_packages(scope, &plan)?;
    if !selected.is_empty() {
        test_scope::run_rust_packages_set(project, &selected)?;
    }
    // 剧本与负向夹具属于直接/全范围契约验证；l2 仅在全量回退时重复运行。
    if plan.full || scope != "l2" {
        if plan.scenarios {
            scenarios(project)?;
        }
        if plan.negative_luau {
            check_negative_luau_fixtures(project)?;
        }
    }
    Ok(())
}

/// 共享单次规划执行工作树变更对应的增量格式、静态检查、受影响测试及钩子构建验证。
pub(super) fn verify_changed(project: &Project, arguments: &[&str]) -> Result {
    let base = test_scope::parse_base_args(arguments, "cargo verify-changed [--base <ref>]")?;
    let Some((paths, plan)) = test_scope::resolve_changed_plan(project, base)? else {
        println!("本地增量验证：工作树相对 {base} 没有变更。");
        return Ok(());
    };

    let format_plan = test_scope::format_plan_from(&plan, &paths, project.root());
    execute_format_plan(project, true, &format_plan)?;

    let lint_plan = test_scope::lint_plan_from(&plan, &paths, project.root());
    execute_lint_plan(project, &lint_plan, false)?;

    let selected = plan.packages();
    if !selected.is_empty() {
        test_scope::run_rust_packages_set(project, &selected)?;
    }
    if plan.scenarios {
        scenarios(project)?;
    }
    if plan.negative_luau {
        check_negative_luau_fixtures(project)?;
    }
    if plan.hooks {
        crate::hooks::check_build(project)?;
    }
    Ok(())
}

fn lint_clippy_workspace(project: &Project) -> Result {
    run(project.cargo().args([
        "clippy",
        "--locked",
        "--workspace",
        "--all-targets",
        "--",
        "-D",
        "warnings",
    ]))
}

fn lint_clippy_packages(project: &Project, packages: &BTreeSet<String>) -> Result {
    if packages.is_empty() {
        println!("Clippy 变更检查：没有受影响的 Rust package");
        return Ok(());
    }
    let mut command = project.cargo();
    command.args(["clippy", "--locked", "--all-targets"]);
    for package in packages {
        command.args(["--package", package]);
    }
    command.args(["--", "-D", "warnings"]);
    run(&mut command)
}

fn lint_luau_all(project: &Project) -> Result {
    let files = luau_sources(project.root())?;
    run_luau_analyze(project, &files)
}

fn run_luau_analyze(project: &Project, files: &[PathBuf]) -> Result {
    if files.is_empty() {
        return Ok(());
    }
    let output = crate::command::output(luau_analyze(project)?.args(files))?;
    io::stdout().write_all(&output.stdout)?;
    let diagnostics = String::from_utf8_lossy(&output.stderr);
    if luau_diagnostics(&diagnostics).next().is_some() {
        return Err(format!("Luau 检查产生诊断\n{diagnostics}").into());
    }
    io::stderr().write_all(&output.stderr)?;
    Ok(())
}

pub(super) fn test(project: &Project) -> Result {
    run(project.cargo().args(["test", "--locked", "--workspace"]))?;
    check_negative_luau_fixtures(project)
}

pub(super) fn scenario(path: &Path) -> Result {
    let scenario = historia_luau::load(path)?;
    historia_luau::Script::new(&scenario)?;
    println!("已校验剧本 {} {}", scenario.id, scenario.version);
    Ok(())
}

pub(super) fn scenarios(project: &Project) -> Result {
    for root in POSITIVE_PACKAGE_ROOTS {
        for package in historia_luau::discover(&project.root().join(root))? {
            scenario(&package?.root)?;
        }
    }
    Ok(())
}

fn stylua(project: &Project, check: bool) -> Result<Command> {
    let mut command = project.command(Tool::StyLua.resolve(project)?);
    command.args(["--syntax", "luau", "--no-editorconfig"]);
    if check {
        command.arg("--check");
    }
    Ok(command)
}

fn luau_analyze(project: &Project) -> Result<Command> {
    let mut command = project.command(Tool::LuauLsp.resolve(project)?);
    require_luau_definitions(project)?;
    command.args([
        "analyze",
        "--platform=standard",
        "--flag:LuauSolverV2=true",
        "--definitions",
        &format!("@historia={LUAU_DEFINITIONS}"),
    ]);
    Ok(command)
}

fn require_luau_definitions(project: &Project) -> Result {
    if !project.root().join(LUAU_DEFINITIONS).is_file() {
        return Err(format!("缺少 Luau 声明文件 {LUAU_DEFINITIONS}").into());
    }
    Ok(())
}

fn luau_sources(root: &Path) -> Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    for relative in LUAU_SOURCE_ROOTS.map(Path::new) {
        let directory = root.join(relative);
        match directory.symlink_metadata() {
            Ok(metadata) if metadata.is_dir() => collect_luau(root, relative, &mut files)?,
            Ok(_) => return Err(format!("Luau 源码根应为目录（{}）", directory.display()).into()),
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(format!("读取 {} 失败：{error}", directory.display()).into()),
        }
    }
    files.sort();
    Ok(files)
}

fn collect_luau(root: &Path, relative: &Path, files: &mut Vec<PathBuf>) -> Result {
    let directory = root.join(relative);
    for entry in fs::read_dir(&directory)
        .map_err(|error| format!("读取 {} 失败：{error}", directory.display()))?
    {
        let entry = entry?;
        let path = relative.join(entry.file_name());
        if path == Path::new(NEGATIVE_FIXTURES) {
            continue;
        }
        // 声明文件由 Luau LSP 通过 --definitions 读取。
        let kind = entry.file_type()?;
        if kind.is_dir() {
            collect_luau(root, &path, files)?;
        } else if kind.is_file() && paths::is_luau_source_relative(&path) {
            files.push(path);
        }
    }
    Ok(())
}

pub(super) fn check_negative_luau_fixtures(project: &Project) -> Result {
    expect_fixture_failure(
        project,
        stylua(project, true)?.arg("--color=never"),
        BAD_FORMAT,
        "StyLua 格式差异",
        |output| {
            let stdout = String::from_utf8_lossy(&output.stdout).replace('\\', "/");
            output.stderr.is_empty()
                && stdout.lines().any(|line| {
                    line.strip_prefix("Diff in ")
                        .and_then(|path| path.strip_suffix(':'))
                        .is_some_and(|path| path.ends_with(BAD_FORMAT))
                })
        },
    )?;
    expect_fixture_failure(
        project,
        &mut luau_analyze(project)?,
        BAD_TYPE,
        "Luau string 到 number 的类型错误",
        |output| only_luau_diagnostic(output, BAD_TYPE, "TypeError", &["'string'", "'number'"]),
    )?;
    expect_fixture_failure(
        project,
        &mut luau_analyze(project)?,
        UNUSED_LOCAL,
        "Luau LocalUnused 错误",
        |output| only_luau_diagnostic(output, UNUSED_LOCAL, "LocalUnused", &["'ignored'"]),
    )
}

fn only_luau_diagnostic(output: &Output, fixture: &str, code: &str, fragments: &[&str]) -> bool {
    let stderr = String::from_utf8_lossy(&output.stderr).replace('\\', "/");
    let mut lines = luau_diagnostics(&stderr);
    lines.next().is_some_and(|line| {
        line.starts_with(&format!("{fixture}("))
            && line.contains(&format!("): {code}: "))
            && fragments.iter().all(|fragment| line.contains(fragment))
    }) && lines.next().is_none()
}

fn luau_diagnostics(stderr: &str) -> impl Iterator<Item = &str> {
    // CLI 将配置日志和源码诊断写到同一输出流。
    stderr
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with("[INFO] "))
}

fn expect_fixture_failure(
    project: &Project,
    command: &mut Command,
    fixture: &str,
    expected: &str,
    diagnostic_matches: impl FnOnce(&Output) -> bool,
) -> Result {
    let path = project.root().join(fixture);
    let original =
        fs::read(&path).map_err(|error| format!("读取夹具 {} 失败：{error}", path.display()))?;
    command.arg(fixture);
    let output = command
        .output()
        .map_err(|error| format!("启动 {command:?} 失败：{error}"))?;
    if fs::read(&path)? != original {
        return Err(format!("检查模式修改了夹具 {fixture}").into());
    }
    if output.status.code() != Some(1) || !diagnostic_matches(&output) {
        return Err(format!(
            "夹具 {fixture} 应产生{expected}，实际退出状态为 {}\n{}{}",
            output.status,
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    Ok(())
}
