//! 工具供给、质量检查和动态诊断的 Cargo 命令入口。

mod checks;
mod command;
mod diagnostics;
mod hooks;
mod layering;
mod luau_coverage;
mod paths;
mod tools;

use std::env;
use std::ffi::OsString;
use std::path::Path;
use std::process::ExitCode;

use paths::Project;

pub(crate) type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

const USAGE: &str = "cargo bootstrap | cargo format [--check] | cargo lint --check | cargo scenario check <路径> | cargo quality | cargo ub-check | cargo sanitize | cargo coverage | cargo luau-coverage | cargo dependency-audit | cargo hooks install";

fn main() -> ExitCode {
    let arguments = env::args_os().skip(1).collect::<Vec<_>>();
    match dispatch(&arguments) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("xtask: {error}");
            error
                .downcast_ref::<command::Failure>()
                .and_then(|failure| failure.status.code())
                .and_then(|code| u8::try_from(code).ok())
                .map_or(ExitCode::FAILURE, ExitCode::from)
        }
    }
}

fn dispatch(arguments: &[OsString]) -> Result {
    if let [command, action, path] = arguments
        && command == "scenario"
        && action == "check"
    {
        return checks::scenario(Path::new(path));
    }
    let args = arguments.iter().map(|arg| arg.to_str()).collect::<Vec<_>>();
    let operation: fn(&Project) -> Result = match args.as_slice() {
        [] | [Some("--help" | "-h")] => {
            println!("{USAGE}");
            return Ok(());
        }
        [Some("bootstrap")] => tools::bootstrap,
        [Some("format")] => |project| checks::format(project, false),
        [Some("format"), Some("--check")] => |project| checks::format(project, true),
        [Some("lint"), Some("--check")] => checks::lint,
        [Some("quality")] => |project| {
            checks::format(project, true)?;
            checks::lint(project)?;
            checks::scenarios(project)?;
            checks::test(project)
        },
        [Some("ub-check")] => diagnostics::miri,
        [Some("sanitize")] => diagnostics::sanitize,
        [Some("coverage")] => diagnostics::coverage,
        [Some("luau-coverage")] => luau_coverage::run,
        [Some("dependency-audit")] => diagnostics::dependency_audit,
        [Some("hooks"), Some("install")] => hooks::install,
        _ => {
            return Err(
                format!("Unknown command or arguments {arguments:?}\nUsage: {USAGE}").into(),
            );
        }
    };
    operation(&Project::load()?)
}
