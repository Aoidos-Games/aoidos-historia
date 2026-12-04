//! 工作区路径与项目本地的子进程环境。

use std::env;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::{Result, command};

pub(crate) const LUAU_SOURCE_ROOTS: [&str; 3] = [
    "scenarios",
    "tests/luau/fixtures",
    "crates/historia-luau/src/workshop",
];
pub(crate) const LUAU_DEFINITIONS: &str = "crates/historia-luau/types/historia.d.luau";
pub(crate) const NEGATIVE_FIXTURES: &str = "tests/luau/fixtures/negative";
pub(crate) const NEGATIVE_PACKAGES_DIR: &str = "tests/luau/fixtures/negative/packages/";
pub(crate) const POSITIVE_PACKAGE_ROOTS: [&str; 2] =
    ["scenarios", "tests/luau/fixtures/positive/packages"];
pub(crate) const SCRIPT_API_FIXTURE: &str = "tests/luau/fixtures/positive/script-api.luau";
pub(crate) const TOOLCHAIN_DEFINITIONS_DIR: &str = "tests/luau/definitions/";
pub(crate) const TOOLCHAIN_POSITIVE_DIR: &str = "tests/luau/fixtures/positive/toolchain/";
pub(crate) const WORKSHOP_LUAU_DIR: &str = "crates/historia-luau/src/workshop/";
pub(crate) const WORKSHOP_TEMPLATE: &str = "crates/historia-luau/src/workshop/template.luau";

/// 判断相对路径是否属于受检的正向 `.luau` 源码（排除负向夹具和 `.d.luau` 声明）。
pub(crate) fn is_luau_source_relative(relative: &Path) -> bool {
    LUAU_SOURCE_ROOTS
        .iter()
        .any(|root| relative.starts_with(root))
        && !relative.starts_with(NEGATIVE_FIXTURES)
        && relative
            .extension()
            .is_some_and(|extension| extension == "luau")
        && !relative
            .as_os_str()
            .as_encoded_bytes()
            .ends_with(b".d.luau")
}

/// 筛选变更列表中存在且受 Luau 检查与格式化覆盖的 `.luau` 相对路径。
pub(crate) fn changed_luau_sources(root: &Path, paths: &[String]) -> Vec<PathBuf> {
    let mut files = paths
        .iter()
        .map(Path::new)
        .filter(|relative| is_luau_source_relative(relative) && root.join(relative).is_file())
        .map(Path::to_path_buf)
        .collect::<Vec<_>>();
    files.sort();
    files.dedup();
    files
}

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
