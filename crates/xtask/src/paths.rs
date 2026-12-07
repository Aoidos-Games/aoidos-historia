//! 工作区路径与项目本地的子进程环境。

use std::env;
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

use crate::{Result, command};

pub(crate) const MIRI_PACKAGES: [&str; 2] = ["historia-core", "xtask"];
pub(crate) const ASAN_PACKAGES: [&str; 4] = [
    "historia-core",
    "historia-luau",
    "historia-workshop",
    "xtask",
];
pub(crate) const LUAU_SOURCE_ROOTS: [&str; 3] =
    ["scenarios", "tests/luau/fixtures", WORKSHOP_LUAU_DIR];
pub(crate) const LUAU_DEFINITIONS: &str = "crates/historia-luau/types/historia.d.luau";
pub(crate) const NEGATIVE_FIXTURES: &str = "tests/luau/fixtures/negative";
pub(crate) const NEGATIVE_PACKAGES_DIR: &str = "tests/luau/fixtures/negative/packages/";
pub(crate) const POSITIVE_PACKAGE_ROOTS: [&str; 2] =
    ["scenarios", "tests/luau/fixtures/positive/packages"];
pub(crate) const SCRIPT_API_FIXTURE: &str = "tests/luau/fixtures/positive/script-api.luau";
pub(crate) const TOOLCHAIN_DEFINITIONS_DIR: &str = "tests/luau/definitions/";
pub(crate) const TOOLCHAIN_POSITIVE_DIR: &str = "tests/luau/fixtures/positive/toolchain/";
pub(crate) const WORKSHOP_LUAU_DIR: &str = "crates/historia-workshop/src/workshop";
pub(crate) const WORKSHOP_TEMPLATE: &str = "crates/historia-workshop/src/workshop/template.luau";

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

/// 删除已存在的单个文件；若目标不存在则视为空操作。
pub(crate) fn remove_file_if_exists(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

/// 折叠路径中的 `.` 与 `..` 片段而不访问文件系统。
pub(crate) fn normalize_path(path: &Path) -> PathBuf {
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

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{is_luau_source_relative, normalize_path};

    #[test]
    fn luau_source_relative_accepts_positive_sources_and_excludes_negative_and_declarations() {
        for accepted in [
            "scenarios/verification/scenes/ferry/main.luau",
            "tests/luau/fixtures/positive/script-api.luau",
            "tests/luau/fixtures/positive/packages/rollback/scenes/main/main.luau",
            "crates/historia-workshop/src/workshop/template.luau",
            "crates/historia-workshop/src/workshop/template-legacy-schema-1.luau",
            "crates/historia-workshop/src/workshop/fixtures/schema-1-package/scenes/story/main.luau",
        ] {
            assert!(
                is_luau_source_relative(Path::new(accepted)),
                "{accepted} 应被识别为受检 Luau 源码"
            );
        }

        for rejected in [
            "tests/luau/fixtures/negative/toolchain/formatting.luau",
            "tests/luau/fixtures/negative/packages/incompatible/main.luau",
            "crates/historia-luau/types/historia.d.luau",
            "scenarios/verification/scenes/ferry/types.d.luau",
            "scenarios/verification/scenario.toml",
            "crates/historia-luau/src/lib.rs",
            "other/script.luau",
        ] {
            assert!(
                !is_luau_source_relative(Path::new(rejected)),
                "{rejected} 不应被识别为受检 Luau 源码"
            );
        }
    }

    #[test]
    fn normalize_path_collapses_dot_and_parent_components() {
        assert_eq!(
            normalize_path(Path::new(
                "/repo/crates/xtask/../historia-luau/./Cargo.toml"
            )),
            Path::new("/repo/crates/historia-luau/Cargo.toml")
        );
        assert_eq!(
            normalize_path(Path::new("../crates/./xtask")),
            Path::new("../crates/xtask")
        );
    }
}
