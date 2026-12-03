//! 工作区路径与项目本地的子进程环境。

use std::env;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::{Result, command};

pub(crate) struct Project {
    root: PathBuf,
    cache: PathBuf,
}

impl Project {
    pub(crate) fn load() -> Result<Self> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(2)
            .ok_or("xtask must be located at crates/xtask under the workspace")?
            .to_path_buf();
        let cache = root.join(".toolchain");
        for (variable, path) in [("CARGO_HOME", "cargo"), ("RUSTUP_HOME", "rustup")] {
            let expected = cache.join(path);
            let configured = env::var_os(variable).map(PathBuf::from);
            if !configured.is_some_and(|value| same_absolute_path(&value, &expected)) {
                return Err(format!(
                    "Set {variable}={} before starting Cargo. See ai-docs/standards/dependencies.md.",
                    expected.display()
                )
                .into());
            }
        }
        Ok(Self { root, cache })
    }

    pub(crate) fn root(&self) -> &Path {
        &self.root
    }

    pub(crate) fn cache(&self) -> &Path {
        &self.cache
    }

    pub(crate) fn command(&self, program: impl AsRef<OsStr>) -> Command {
        let mut command = Command::new(program);
        command
            .current_dir(&self.root)
            .env("CARGO_HOME", self.cache.join("cargo"))
            .env("RUSTUP_HOME", self.cache.join("rustup"));
        command
    }

    pub(crate) fn cargo(&self) -> Command {
        self.command("cargo")
    }

    pub(crate) fn rust_toolchain(&self) -> Result<String> {
        let output = command::output(
            self.command("rustup")
                .env_remove("RUSTUP_TOOLCHAIN")
                .args(["show", "active-toolchain"]),
        )?;
        String::from_utf8(output.stdout)?
            .split_whitespace()
            .next()
            .map(str::to_owned)
            .ok_or_else(|| "找不到当前工作区的 Rust 工具链".into())
    }
}

fn same_absolute_path(configured: &Path, expected: &Path) -> bool {
    configured.is_absolute()
        && (configured == expected
            || matches!((configured.canonicalize(), expected.canonicalize()),
                (Ok(configured), Ok(expected)) if configured == expected))
}
