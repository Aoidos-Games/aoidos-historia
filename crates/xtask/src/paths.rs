//! 工作区路径与项目本地的子进程环境。

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;

pub(crate) use aoidos_platform::remove_file_if_exists;
pub(crate) use yuki_xtask::paths::normalize_path;

use crate::Result;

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

pub(crate) struct Project {
    inner: yuki_xtask::paths::Project,
}

impl Project {
    pub(crate) fn load() -> Result<Self> {
        let inner = yuki_xtask::paths::Project::from_xtask_manifest(env!("CARGO_MANIFEST_DIR"))?
            .require_local_toolchain()?;
        Ok(Self { inner })
    }

    pub(crate) fn kit(&self) -> &yuki_xtask::paths::Project {
        &self.inner
    }

    pub(crate) fn root(&self) -> &Path {
        self.inner.root()
    }

    pub(crate) fn cache(&self) -> &Path {
        self.inner.cache()
    }

    pub(crate) fn command(&self, program: impl AsRef<OsStr>) -> Command {
        self.inner.command(program)
    }

    pub(crate) fn cargo(&self) -> Command {
        self.inner.cargo()
    }

    pub(crate) fn rust_toolchain(&self) -> Result<String> {
        let output =
            crate::command::output(self.command("rustup").args(["show", "active-toolchain"]))?;
        let text = String::from_utf8(output.stdout)?;
        let line = text
            .lines()
            .find(|line| !line.trim().is_empty())
            .ok_or("rustup 未返回活动工具链")?;
        line.split_whitespace()
            .next()
            .map(str::to_owned)
            .ok_or_else(|| "rustup 返回的工具链名称为空".into())
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::is_luau_source_relative;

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
}
