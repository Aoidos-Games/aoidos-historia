//! 工具供给、质量检查和动态诊断的 Cargo 命令入口。

mod checks;
mod command;
mod diagnostics;
mod hooks;
mod layering;
mod luau_coverage;
mod metadata;
mod paths;
mod performance;
mod scenario_run;
mod test_scope;
mod tools;

use std::env;
use std::ffi::OsString;
use std::path::Path;
use std::process::ExitCode;

use paths::Project;
use test_scope::DEFAULT_BASE_REF;
use tools::Tool;

pub(crate) type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

const USAGE: &str = "cargo bootstrap [all|stylua|luau-lsp] | cargo provision [--cache-info] [--quality] [--coverage] [--miri] | cargo format [--check] [--changed] | cargo lint [clippy|luau|layering|scenarios|negative-luau] --check [--changed|--package <crate>] | cargo scenario check <路径> | cargo quality | cargo test-plan [--ci|--base <ref>] | cargo test-scope [l1|l2|all] [--base <ref>] | cargo verify-changed [--base <ref>] | cargo run --locked -p xtask -- test-rust <JSON|--workspace> | cargo ub-check [--quick] [--isolated] | cargo sanitize | cargo coverage | cargo luau-coverage | cargo performance [--samples 1..=1000] | cargo dependency-audit | cargo hooks install";

fn main() -> ExitCode {
    let arguments = env::args_os().skip(1).collect::<Vec<_>>();
    yuki_xtask::report_exit(dispatch(&arguments))
}

fn dispatch(arguments: &[OsString]) -> Result {
    if let [command, action, path] = arguments
        && command == "scenario"
        && action == "check"
    {
        return checks::scenario(Path::new(path));
    }
    if let [command, action, path, args @ ..] = arguments
        && command == "scenario"
        && action == "run"
    {
        return scenario_run::run(Path::new(path), args);
    }
    let Some(args) = arguments
        .iter()
        .map(|arg| arg.to_str())
        .collect::<Option<Vec<_>>>()
    else {
        return Err(format!("命令行参数包含非 UTF-8 内容：{arguments:?}").into());
    };
    if matches!(args.as_slice(), [] | ["--help" | "-h"]) {
        println!("{USAGE}");
        println!("{}", scenario_run::USAGE);
        return Ok(());
    }

    let project = Project::load()?;
    match args.as_slice() {
        [command, rest @ ..] => match *command {
            "bootstrap" => dispatch_bootstrap(&project, rest),
            "provision" => run_provision(&project, rest),
            "format" => dispatch_format(&project, rest),
            "lint" => dispatch_lint(&project, rest),
            "quality" if rest.is_empty() => {
                checks::format_all(&project, true)?;
                checks::lint(&project)?;
                checks::scenarios(&project)?;
                checks::test(&project)
            }
            "ub-check" => {
                let mut mode = yuki_xtask::diagnostics::MiriMode::Full;
                let mut home = yuki_xtask::diagnostics::MiriHome::Shared;
                for flag in rest {
                    match *flag {
                        "--quick" if mode == yuki_xtask::diagnostics::MiriMode::Full => {
                            mode = yuki_xtask::diagnostics::MiriMode::Quick;
                        }
                        "--isolated" if home == yuki_xtask::diagnostics::MiriHome::Shared => {
                            home = yuki_xtask::diagnostics::MiriHome::Isolated;
                        }
                        _ => {
                            return Err(format!("未知或重复 ub-check 参数：{flag}\n{USAGE}").into());
                        }
                    }
                }
                diagnostics::miri(&project, mode, home)
            }
            "sanitize" if rest.is_empty() => diagnostics::sanitize(&project),
            "coverage" if rest.is_empty() => diagnostics::coverage(&project),
            "luau-coverage" if rest.is_empty() => luau_coverage::run(&project),
            "performance" => performance::run(&project, rest),
            "dependency-audit" if rest.is_empty() => diagnostics::dependency_audit(&project),
            "hooks" if rest == ["install"] => hooks::install(&project),
            "test-plan" => test_scope::print_plan(&project, rest),
            "test-rust" => checks::run_rust_packages(&project, rest),
            "test-scope" => checks::run_scope(&project, rest),
            "verify-changed" => checks::verify_changed(&project, rest),
            _ => Err(format!("Unknown command or arguments {arguments:?}\nUsage: {USAGE}").into()),
        },
        [] => Ok(()),
    }
}

#[derive(Debug, PartialEq, Eq)]
enum BootstrapTarget {
    All,
    Tool(Tool),
}

#[derive(Debug, PartialEq, Eq)]
enum LintTarget {
    All { changed: bool },
    Clippy { changed: bool },
    ClippyPackage(String),
    Luau { changed: bool },
    Layering,
    Scenarios,
    NegativeLuau,
}

fn run_provision(project: &Project, args: &[&str]) -> Result {
    use yuki_xtask::diagnostics::MiriHome;
    use yuki_xtask::provision::{Provision, Tool as ProvisionTool};
    use yuki_xtask::tools::CARGO_DENY;

    let mut plan = Provision::new(project.kit());
    let mut cache_info = false;
    for flag in args {
        let tool = match *flag {
            "--cache-info" => {
                if cache_info {
                    return Err(format!("重复的 provision 参数：{flag}").into());
                }
                cache_info = true;
                continue;
            }
            "--quality" => ProvisionTool::Cargo(CARGO_DENY),
            "--coverage" => ProvisionTool::Coverage,
            "--miri" => ProvisionTool::Miri(MiriHome::Isolated),
            _ => return Err(format!("未知或重复 provision 参数：{flag}\n{USAGE}").into()),
        };
        if plan.tools().contains(&tool) {
            return Err(format!("重复的 provision 参数：{flag}").into());
        }
        plan = plan.require(tool);
    }
    if cache_info {
        let [tool] = plan.tools() else {
            return Err("--cache-info 需要且仅接受一个工具".into());
        };
        let cache = tool.cache(project.kit())?.ok_or("没有独立缓存")?;
        let path = cache.directory.strip_prefix(project.root())?;
        println!("key={}\npath={}", cache.key, path.display());
        return Ok(());
    }
    plan.run_each(|item| {
        eprintln!(
            "{:?}，本地命中={}，准备耗时={:?}",
            item.tool,
            item.cached
                .map_or("由工具链管理", |hit| if hit { "是" } else { "否" }),
            item.elapsed
        );
        Ok(())
    })
}

fn parse_bootstrap_args(rest: &[&str]) -> Result<BootstrapTarget> {
    match rest {
        [] | ["all"] => Ok(BootstrapTarget::All),
        ["stylua"] => Ok(BootstrapTarget::Tool(Tool::StyLua)),
        ["luau-lsp"] => Ok(BootstrapTarget::Tool(Tool::LuauLsp)),
        _ => Err(format!("用法：cargo bootstrap [all|stylua|luau-lsp]，收到：{rest:?}").into()),
    }
}

fn parse_format_args(rest: &[&str]) -> Result<(bool, bool)> {
    let mut remaining = rest.to_vec();
    let check = take_flag(&mut remaining, "--check");
    let changed = take_flag(&mut remaining, "--changed");
    if let Some(unexpected) = remaining.first() {
        return Err(format!(
            "format 不接受参数 '{unexpected}'；用法：cargo format [--check] [--changed]"
        )
        .into());
    }
    Ok((check, changed))
}

fn parse_lint_args(rest: &[&str]) -> Result<LintTarget> {
    let mut remaining = rest.to_vec();
    let check = take_flag(&mut remaining, "--check");
    let changed = take_flag(&mut remaining, "--changed");
    if !check {
        return Err("lint 必须传入 --check（只读检查）；用法：cargo lint [clippy|luau|layering|scenarios|negative-luau] --check [--changed|--package <crate>]".into());
    }
    match remaining.as_slice() {
        [] => Ok(LintTarget::All { changed }),
        ["clippy"] => Ok(LintTarget::Clippy { changed }),
        ["clippy", "--package", package]
            if !changed && !package.is_empty() && !package.starts_with('-') =>
        {
            Ok(LintTarget::ClippyPackage((*package).to_owned()))
        }
        ["clippy", "--package", ..] if changed => {
            Err("--package 与 --changed 不能同时用于 lint clippy".into())
        }
        ["clippy", "--package", ..] => {
            Err("lint clippy --package 需要传入有效的 crate 名称".into())
        }
        ["luau"] => Ok(LintTarget::Luau { changed }),
        ["layering"] if !changed => Ok(LintTarget::Layering),
        ["scenarios"] if !changed => Ok(LintTarget::Scenarios),
        ["negative-luau"] if !changed => Ok(LintTarget::NegativeLuau),
        ["layering" | "scenarios" | "negative-luau"] => {
            Err("--changed 仅用于 lint、lint clippy 或 lint luau".into())
        }
        _ => Err(format!(
            "未知 lint 参数：{remaining:?}；可用工具：clippy、luau、layering、scenarios、negative-luau"
        )
        .into()),
    }
}

fn dispatch_bootstrap(project: &Project, rest: &[&str]) -> Result {
    match parse_bootstrap_args(rest)? {
        BootstrapTarget::All => tools::bootstrap(project),
        BootstrapTarget::Tool(tool) => tools::bootstrap_tool(project, tool),
    }
}

fn dispatch_format(project: &Project, rest: &[&str]) -> Result {
    let (check, changed) = parse_format_args(rest)?;
    if changed {
        checks::format_changed(project, check, DEFAULT_BASE_REF)
    } else {
        checks::format_all(project, check)
    }
}

fn dispatch_lint(project: &Project, rest: &[&str]) -> Result {
    match parse_lint_args(rest)? {
        LintTarget::All { changed: true } => checks::lint_changed(project, DEFAULT_BASE_REF),
        LintTarget::All { changed: false } => checks::lint(project),
        LintTarget::Clippy { changed } => checks::lint_clippy(project, changed, DEFAULT_BASE_REF),
        LintTarget::ClippyPackage(package) => checks::lint_clippy_package(project, &package),
        LintTarget::Luau { changed } => checks::lint_luau(project, changed, DEFAULT_BASE_REF),
        LintTarget::Layering => layering::check(project),
        LintTarget::Scenarios => checks::scenarios(project),
        LintTarget::NegativeLuau => checks::check_negative_luau_fixtures(project),
    }
}

fn take_flag(arguments: &mut Vec<&str>, flag: &str) -> bool {
    let present = arguments.contains(&flag);
    arguments.retain(|argument| *argument != flag);
    present
}

#[cfg(test)]
mod tests {
    use super::{
        BootstrapTarget, LintTarget, parse_bootstrap_args, parse_format_args, parse_lint_args,
        take_flag,
    };
    use crate::Result;
    use crate::tools::Tool;

    #[test]
    fn flag_removal_preserves_positional_arguments() {
        let mut arguments = vec!["--changed", "clippy", "--check", "--changed"];
        assert!(take_flag(&mut arguments, "--check"));
        assert!(take_flag(&mut arguments, "--changed"));
        assert_eq!(arguments, ["clippy"]);
        assert!(!take_flag(&mut arguments, "--check"));
    }

    #[test]
    fn parse_bootstrap_args_accepts_valid_targets_and_rejects_unknown() -> Result {
        assert_eq!(parse_bootstrap_args(&[])?, BootstrapTarget::All);
        assert_eq!(parse_bootstrap_args(&["all"])?, BootstrapTarget::All);
        assert_eq!(
            parse_bootstrap_args(&["stylua"])?,
            BootstrapTarget::Tool(Tool::StyLua)
        );
        assert_eq!(
            parse_bootstrap_args(&["luau-lsp"])?,
            BootstrapTarget::Tool(Tool::LuauLsp)
        );
        let error = parse_bootstrap_args(&["cargo-deny"])
            .err()
            .ok_or("未知 bootstrap 目标应报错")?
            .to_string();
        assert!(error.contains("cargo bootstrap"), "实际错误：{error}");
        Ok(())
    }

    #[test]
    fn parse_format_args_accepts_valid_flags_and_rejects_unexpected_args() -> Result {
        assert_eq!(parse_format_args(&[])?, (false, false));
        assert_eq!(parse_format_args(&["--changed", "--check"])?, (true, true));
        let error = parse_format_args(&["clippy"])
            .err()
            .ok_or("format 遇到未知位置参数应报错")?
            .to_string();
        assert!(error.contains("clippy"), "实际错误：{error}");
        Ok(())
    }

    #[test]
    fn parse_lint_args_accepts_valid_targets_and_rejects_invalid_combinations() -> Result {
        assert_eq!(
            parse_lint_args(&["--check"])?,
            LintTarget::All { changed: false }
        );
        assert_eq!(
            parse_lint_args(&["--changed", "--check"])?,
            LintTarget::All { changed: true }
        );
        assert_eq!(
            parse_lint_args(&["--changed", "clippy", "--check"])?,
            LintTarget::Clippy { changed: true }
        );
        assert_eq!(
            parse_lint_args(&["clippy", "--package", "historia-core", "--check"])?,
            LintTarget::ClippyPackage("historia-core".to_owned())
        );
        let conflict = parse_lint_args(&[
            "clippy",
            "--package",
            "historia-core",
            "--changed",
            "--check",
        ])
        .err()
        .ok_or("--package 与 --changed 组合应报错")?
        .to_string();
        assert!(conflict.contains("--changed"), "实际错误：{conflict}");
        for invalid in [
            &["clippy", "--package", "--check"][..],
            &["clippy", "--package", "", "--check"][..],
            &["clippy", "--package", "-bad", "--check"][..],
        ] {
            let error = parse_lint_args(invalid)
                .err()
                .ok_or_else(|| format!("无效 --package 参数应报错：{invalid:?}"))?
                .to_string();
            assert!(
                error.contains("有效的 crate 名称"),
                "参数 {invalid:?} 实际错误：{error}"
            );
        }
        assert_eq!(
            parse_lint_args(&["luau", "--check", "--changed"])?,
            LintTarget::Luau { changed: true }
        );
        assert_eq!(
            parse_lint_args(&["layering", "--check"])?,
            LintTarget::Layering
        );
        assert_eq!(
            parse_lint_args(&["scenarios", "--check"])?,
            LintTarget::Scenarios
        );
        assert_eq!(
            parse_lint_args(&["negative-luau", "--check"])?,
            LintTarget::NegativeLuau
        );
        assert!(parse_lint_args(&["clippy"]).is_err(), "缺少 --check 应报错");
        assert!(
            parse_lint_args(&["layering", "--check", "--changed"]).is_err(),
            "layering 不应接受 --changed"
        );
        assert!(
            parse_lint_args(&["scenarios", "--check", "--changed"]).is_err(),
            "scenarios 不应接受 --changed"
        );
        assert!(
            parse_lint_args(&["negative-luau", "--check", "--changed"]).is_err(),
            "negative-luau 不应接受 --changed"
        );
        assert!(
            parse_lint_args(&["unknown", "--check"]).is_err(),
            "未知 lint 工具名应报错"
        );
        Ok(())
    }
}
