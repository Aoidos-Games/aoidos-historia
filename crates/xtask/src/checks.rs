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

pub(super) fn lint_clippy_package(project: &Project, package: &str) -> Result {
    lint_clippy_packages(project, &BTreeSet::from([package.to_owned()]))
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
        run_rust_packages_set(project, &selected)?;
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
        run_rust_packages_set(project, &selected)?;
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
    let mut command = project.cargo();
    command.args(["clippy", "--locked", "--workspace", "--all-targets"]);
    run(command.args(["--", "-D", "warnings"]))?;
    lint_clippy_desktop_features(project)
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
    run(command.args(["--", "-D", "warnings"]))?;
    if packages.contains("historia-bevy") {
        lint_clippy_desktop_features(project)?;
    }
    Ok(())
}

fn lint_clippy_desktop_features(project: &Project) -> Result {
    run(project.cargo().args([
        "clippy",
        "--locked",
        "--package",
        "historia-bevy",
        "--all-features",
        "--all-targets",
        "--",
        "-D",
        "warnings",
    ]))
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
    test_workspace(project)?;
    check_negative_luau_fixtures(project)
}

/// 根据给定的包列表或 `--workspace` 运行 `cargo check --benches` 与 `cargo test`。
pub(super) fn run_rust_packages(project: &Project, arguments: &[&str]) -> Result {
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

fn run_workspace_rust_tests(project: &Project) -> Result {
    run(project
        .cargo()
        .args(["check", "--locked", "--workspace", "--benches"]))?;
    test_workspace(project)
}

fn run_rust_packages_set(project: &Project, packages: &BTreeSet<String>) -> Result {
    println!("Rust 测试 package：{}", test_scope::display_set(packages));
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
    run(&mut check)?;
    run(&mut test)?;
    if packages.contains("historia-bevy") {
        test_desktop_features(project)?;
    }
    Ok(())
}

fn test_workspace(project: &Project) -> Result {
    run(project.cargo().args(["test", "--locked", "--workspace"]))?;
    test_desktop_features(project)
}

fn test_desktop_features(project: &Project) -> Result {
    run(project.cargo().args([
        "test",
        "--locked",
        "--package",
        "historia-bevy",
        "--all-features",
    ]))
}

pub(super) fn scenario(path: &Path) -> Result {
    let loaded = historia_luau::load_all(path)?;
    if loaded.is_empty() {
        return Err("没有可校验的场景".into());
    }
    for scenario in loaded {
        historia_luau::Script::new(&scenario)?;
        println!(
            "已校验剧本 {} 场景 {} {}",
            scenario.id, scenario.scene_id, scenario.version
        );
    }
    Ok(())
}

pub(super) fn scenarios(project: &Project) -> Result {
    for root in POSITIVE_PACKAGE_ROOTS {
        let mut seen = BTreeSet::new();
        for package in historia_luau::discover(&project.root().join(root))? {
            let summary = package?;
            if seen.insert(summary.root.clone()) {
                scenario(&summary.root)?;
            }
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

#[cfg(test)]
mod tests {
    use std::process::{ExitStatus, Output};

    #[cfg(not(miri))]
    use super::run_rust_packages;
    use super::{luau_diagnostics, only_luau_diagnostic};
    #[cfg(not(miri))]
    use crate::{Result, paths::Project};

    fn fake_output(stderr: &str) -> Output {
        Output {
            status: ExitStatus::default(),
            stdout: Vec::new(),
            stderr: stderr.as_bytes().to_vec(),
        }
    }

    #[test]
    fn luau_diagnostics_skips_blank_and_info_lines() {
        let stderr = "\n[INFO] loading definitions\n\nfoo.luau(1,2): TypeError: mismatch\n[INFO] done\nbar.luau(3,4): LocalUnused: x\n";
        let lines: Vec<_> = luau_diagnostics(stderr).collect();
        assert_eq!(
            lines,
            vec![
                "foo.luau(1,2): TypeError: mismatch",
                "bar.luau(3,4): LocalUnused: x",
            ]
        );
    }

    #[test]
    fn only_luau_diagnostic_matches_single_normalized_entry_and_rejects_mismatches() {
        let fixture = "tests/luau/fixtures/negative/toolchain/type-mismatch.luau";
        let windows_stderr = "[INFO] start\ntests\\luau\\fixtures\\negative\\toolchain\\type-mismatch.luau(3,1-5): TypeError: Type 'string' could not be converted into 'number'\n";
        assert!(
            only_luau_diagnostic(
                &fake_output(windows_stderr),
                fixture,
                "TypeError",
                &["'string'", "'number'"],
            ),
            "应接受带反斜杠路径且匹配唯一诊断的 stderr"
        );

        let multiple = format!(
            "{fixture}(3,1): TypeError: 'string' 'number'\n{fixture}(4,1): LocalUnused: 'x'\n"
        );
        assert!(
            !only_luau_diagnostic(
                &fake_output(&multiple),
                fixture,
                "TypeError",
                &["'string'", "'number'"],
            ),
            "存在多条诊断时应返回 false"
        );

        let wrong_code = format!("{fixture}(3,1): LocalUnused: 'string' 'number'\n");
        assert!(
            !only_luau_diagnostic(
                &fake_output(&wrong_code),
                fixture,
                "TypeError",
                &["'string'", "'number'"],
            ),
            "诊断码不匹配时应返回 false"
        );

        let missing_fragment = format!("{fixture}(3,1): TypeError: 'string'\n");
        assert!(
            !only_luau_diagnostic(
                &fake_output(&missing_fragment),
                fixture,
                "TypeError",
                &["'string'", "'number'"],
            ),
            "缺少预期片段时应返回 false"
        );
    }

    #[cfg(not(miri))]
    #[test]
    fn run_rust_packages_validates_json_package_list_arguments() -> Result {
        let project = Project::load()?;

        assert!(
            run_rust_packages(&project, &["[]"]).is_ok(),
            "空 JSON 包列表应被接受"
        );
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
}
