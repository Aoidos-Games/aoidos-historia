//! 构建和离线复验共用的文件名及交付清单格式。

use std::collections::BTreeMap;

use aoidos_platform::PortablePath;
use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

use super::APP;
use crate::Result;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Target {
    pub(super) triple: &'static str,
    pub(super) executable: &'static str,
    extension: &'static str,
}

impl Target {
    pub(super) const WINDOWS: Self = Self {
        triple: "x86_64-pc-windows-msvc",
        executable: "aoidos-historia.exe",
        extension: "zip",
    };
    pub(super) const LINUX: Self = Self {
        triple: "x86_64-unknown-linux-gnu",
        executable: APP,
        extension: "tar.gz",
    };
    pub(super) const MACOS: Self = Self {
        triple: "aarch64-apple-darwin",
        executable: APP,
        extension: "zip",
    };
    pub(super) const ALL: [Self; 3] = [Self::LINUX, Self::WINDOWS, Self::MACOS];

    pub(super) fn parse(triple: &str) -> Result<Self> {
        Self::ALL
            .into_iter()
            .find(|target| target.triple == triple)
            .ok_or_else(|| format!("未知桌面目标 {triple}").into())
    }

    pub(super) fn native() -> Result<Self> {
        if cfg!(all(
            target_os = "windows",
            target_arch = "x86_64",
            target_env = "msvc"
        )) {
            Ok(Self::WINDOWS)
        } else if cfg!(all(
            target_os = "linux",
            target_arch = "x86_64",
            target_env = "gnu"
        )) {
            Ok(Self::LINUX)
        } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
            Ok(Self::MACOS)
        } else {
            Err("桌面打包只支持 Windows x64 MSVC、Linux x64 GNU 和 macOS ARM64 本机目标".into())
        }
    }

    pub(super) fn stem(self, version: &str) -> String {
        format!("{APP}-{version}-{}", self.triple)
    }

    pub(super) fn archive(self, version: &str) -> String {
        format!("{}.{}", self.stem(version), self.extension)
    }
}

// 保留首版清单的键序。复验时与编码后的原始字节对照，拒绝歧义字段和文件名重复。
#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Manifest {
    pub(super) application: String,
    pub(super) archive: String,
    pub(super) commit: String,
    pub(super) executable: String,
    pub(super) files: BTreeMap<String, String>,
    pub(super) kind: String,
    pub(super) profile: String,
    pub(super) scenarios: Vec<Package>,
    pub(super) schema: u32,
    pub(super) sha256: String,
    pub(super) size: u64,
    pub(super) target: String,
    pub(super) version: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Package {
    pub(super) id: String,
    pub(super) scenes: Vec<Scene>,
    pub(super) version: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Scene {
    pub(super) digest: String,
    pub(super) id: String,
}

/// 索引和交付清单必须使用同一套无歧义的跨平台名称。
fn check_path(raw: &str) -> Result<()> {
    let path =
        PortablePath::parse(raw).map_err(|error| format!("文件路径无效 {raw:?}，{error}"))?;
    if path.as_str() != raw
        || path.has_windows_device_name()
        || raw
            .split('/')
            .any(|part| part.ends_with(['.', ' ']) || part.contains(['<', '>', '"', '|', '?', '*']))
    {
        return Err(format!("文件路径包含不可移植的名称 {raw:?}").into());
    }
    Ok(())
}

/// 同一父目录内的拼写必须一致。目录用数字标识，避免为深路径逐层复制整个前缀。
#[derive(Default)]
pub(super) struct FilePaths<'a> {
    components: BTreeMap<(usize, String), Component<'a>>,
}

struct Component<'a> {
    spelling: &'a str,
    directory: Option<usize>,
}

// 只把规范化结果用作冲突键，归档名和清单保留磁盘上的实际拼写。
// 大小写映射可能重新拆开组合字符，例如希腊字母 ΐ，比较前再次组合。
fn component_key(spelling: &str) -> String {
    if spelling.is_ascii() {
        return spelling.to_ascii_uppercase();
    }
    spelling
        .nfc()
        .flat_map(char::to_lowercase)
        .flat_map(char::to_uppercase)
        .nfc()
        .collect()
}

impl<'a> FilePaths<'a> {
    pub(super) fn insert(&mut self, raw: &'a str) -> Result<()> {
        check_path(raw)?;
        let mut parent = 0;
        let mut parts = raw.split('/').peekable();
        while let Some(spelling) = parts.next() {
            let directory = parts.peek().is_some();
            let next = self.components.len() + 1;
            let item = self
                .components
                .entry((parent, component_key(spelling)))
                .or_insert_with(|| Component {
                    spelling,
                    directory: directory.then_some(next),
                });
            if item.directory.is_some() != directory {
                return Err(format!("文件路径与目录路径冲突 {raw}").into());
            }
            if item.spelling != spelling {
                return Err(format!(
                    "路径发生规范等价或大小写冲突 {raw}，已使用 {}",
                    item.spelling
                )
                .into());
            }
            if let Some(id) = item.directory {
                parent = id;
            }
        }
        Ok(())
    }
}
