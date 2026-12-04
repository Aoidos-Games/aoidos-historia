//! 为当前 Git 仓库安装本机 Rust hooks。

use std::env::consts::EXE_SUFFIX;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::{Result, command, paths::Project, tools};

const DIRECTORY: &str = ".githooks";
const BINARY: &str = "historia-git-hook";

pub(crate) fn install(project: &Project) -> Result {
    let _lock = tools::install_lock(project, "git-hooks")?;
    let directory = project.root().join(DIRECTORY);
    let current = project
        .command("git")
        .args(["config", "--type=path", "--get", "core.hooksPath"])
        .output()?;
    match current.status.code() {
        Some(0) => {
            let value = std::str::from_utf8(&current.stdout)?.trim_end_matches(['\n', '\r']);
            if Path::new(value) != Path::new(DIRECTORY) && Path::new(value) != directory {
                return Err(format!("已配置其他 Git hooksPath（{value}）").into());
            }
        }
        Some(1) if current.stderr.is_empty() => {}
        _ => {
            return Err(format!(
                "读取 Git hooksPath 失败：{}",
                String::from_utf8_lossy(&current.stderr)
            )
            .into());
        }
    }

    let executable = build_hook(project)?;
    let staging = tools::Staging::create(&directory, "hook")?;
    for hook in ["pre-commit", "pre-push"] {
        let name = format!("{hook}{EXE_SUFFIX}");
        let pending = staging.path().join(&name);
        fs::copy(&executable, &pending)?;
        fs::rename(pending, directory.join(name))?;
    }
    command::run(
        project
            .command("git")
            .args(["config", "--local", "core.hooksPath", DIRECTORY]),
    )?;
    println!("已安装 Git hooks：pre-commit、pre-push");
    Ok(())
}

/// 仅编译 Git hook 可执行文件，供本地增量验证复核构建边界。
pub(crate) fn check_build(project: &Project) -> Result {
    build_hook(project).map(|_| ())
}

fn build_hook(project: &Project) -> Result<PathBuf> {
    let output = command::output(project.cargo().args([
        "build",
        "--locked",
        "--package",
        "xtask",
        "--bin",
        BINARY,
        "--message-format=json-render-diagnostics",
    ]))?;
    for line in std::str::from_utf8(&output.stdout)?.lines() {
        let message: Value = serde_json::from_str(line)?;
        if message["reason"] == "compiler-artifact"
            && message["target"]["name"] == BINARY
            && let Some(path) = message["executable"].as_str()
        {
            return Ok(PathBuf::from(path));
        }
    }
    Err("Cargo 未返回 Git hook 可执行文件".into())
}
