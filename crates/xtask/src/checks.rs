//! 统一执行 Rust 与 Luau 的格式、静态检查和测试。

use std::fs;
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use crate::Result;
use crate::command::run;
use crate::paths::Project;
use crate::tools::Tool;

const LUAU_SOURCE_ROOTS: [&str; 3] = [
    "scenarios",
    "tests/luau/fixtures",
    "crates/historia-luau/src/workshop",
];
const LUAU_DEFINITIONS: &str = "crates/historia-luau/types/historia.d.luau";
const TOOLCHAIN_DEFINITIONS: &str = "tests/luau/definitions/toolchain.d.luau";
const NEGATIVE_FIXTURES: &str = "tests/luau/fixtures/negative";
const BAD_FORMAT: &str = "tests/luau/fixtures/negative/toolchain/formatting.luau";
const BAD_TYPE: &str = "tests/luau/fixtures/negative/toolchain/type-mismatch.luau";
const UNUSED_LOCAL: &str = "tests/luau/fixtures/negative/toolchain/unused-local.luau";

pub(super) fn format(project: &Project, check: bool) -> Result {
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

pub(super) fn lint(project: &Project) -> Result {
    crate::layering::check(project)?;
    run(project.cargo().args([
        "clippy",
        "--locked",
        "--workspace",
        "--all-targets",
        "--",
        "-D",
        "warnings",
    ]))?;
    let files = luau_sources(project.root())?;
    if !files.is_empty() {
        let output = crate::command::output(luau_analyze(project)?.args(files))?;
        io::stdout().write_all(&output.stdout)?;
        let diagnostics = String::from_utf8_lossy(&output.stderr);
        if luau_diagnostics(&diagnostics).next().is_some() {
            return Err(format!("Luau 检查产生诊断\n{diagnostics}").into());
        }
        io::stderr().write_all(&output.stderr)?;
    }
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
    for root in ["scenarios", "tests/luau/fixtures/positive/packages"] {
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
    let definitions = if project.root().join(LUAU_DEFINITIONS).try_exists()? {
        LUAU_DEFINITIONS
    } else {
        TOOLCHAIN_DEFINITIONS
    };
    if !project.root().join(definitions).is_file() {
        return Err(format!("缺少 Luau 声明文件 {definitions}").into());
    }
    command.args([
        "analyze",
        "--platform=standard",
        "--flag:LuauSolverV2=true",
        "--definitions",
        &format!("@historia={definitions}"),
    ]);
    Ok(command)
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
        } else if kind.is_file()
            && path
                .extension()
                .is_some_and(|extension| extension == "luau")
            && !path.as_os_str().as_encoded_bytes().ends_with(b".d.luau")
        {
            files.push(path);
        }
    }
    Ok(())
}

fn check_negative_luau_fixtures(project: &Project) -> Result {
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
