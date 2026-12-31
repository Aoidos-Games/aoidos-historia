//! 读取受管文本，保证解析、摘要和作者工具使用同一份字节。

use std::collections::{BTreeMap, btree_map::Entry};
use std::fmt::Write as _;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use aoidos_platform::PortablePath;
use serde::de::DeserializeOwned;
use sha2::{Digest, Sha256};

use super::{
    MANIFEST_FILE, MAX_TEXT_BYTES, PackageError, TomlError, contained_path, invalid, io_error,
};

pub(super) fn read_toml<T: DeserializeOwned>(
    root: &Path,
    relative: &Path,
) -> Result<T, PackageError> {
    let text = read_text(root, relative)?;
    parse_toml(root.join(relative), &text)
}

pub(super) fn parse_toml<T: DeserializeOwned>(
    path: PathBuf,
    text: &str,
) -> Result<T, PackageError> {
    toml::from_str(text).map_err(|source| PackageError::Toml {
        path,
        source: TomlError(Box::new(source)),
    })
}

pub(super) struct PackageFiles<'a> {
    pub(super) root: &'a Path,
    contents: BTreeMap<PortablePath, String>,
}

impl<'a> PackageFiles<'a> {
    pub(super) fn new(root: &'a Path) -> Self {
        Self {
            root,
            contents: BTreeMap::new(),
        }
    }

    // 批量加载只共享清单，否则前一场景的文件会混入下一场景的摘要。
    pub(super) fn retain_manifest(&mut self) {
        self.contents
            .retain(|path, _| path.as_str() == MANIFEST_FILE);
    }

    fn normalized_path(&self, relative: &Path) -> Result<PortablePath, PackageError> {
        PortablePath::from_relative_path(relative)
            .map_err(|error| invalid(&self.root.join(relative), error))
    }

    pub(super) fn text(&mut self, relative: &Path) -> Result<&str, PackageError> {
        let name = self.normalized_path(relative)?;
        let text = match self.contents.entry(name) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => entry.insert(read_text(self.root, relative)?),
        };
        Ok(text)
    }

    pub(super) fn toml<T: DeserializeOwned>(&mut self, relative: &Path) -> Result<T, PackageError> {
        let path = self.root.join(relative);
        parse_toml(path, self.text(relative)?)
    }

    pub(super) fn take_text(&mut self, relative: &Path) -> Result<String, PackageError> {
        self.contents
            .remove(&self.normalized_path(relative)?)
            .ok_or_else(|| invalid(&self.root.join(relative), "package file was not loaded"))
    }

    pub(super) fn digest(&self) -> String {
        let mut hasher = Sha256::new();
        hasher.update(b"aoidos-historia-scenario-v1\0");
        for (path, content) in &self.contents {
            let path = path.as_str();
            hasher.update((path.len() as u64).to_le_bytes());
            hasher.update(path.as_bytes());
            hasher.update((content.len() as u64).to_le_bytes());
            hasher.update(content.as_bytes());
        }
        let digest = hasher.finalize();
        let mut hex = String::with_capacity(digest.len() * 2);
        for byte in digest {
            let _ = write!(hex, "{byte:02x}");
        }
        hex
    }
}

pub(super) fn read_text(root: &Path, relative: &Path) -> Result<String, PackageError> {
    let path = root.join(relative);
    let target = contained_path(root, &path)?;
    let metadata = fs::metadata(&target).map_err(|source| io_error(&path, source))?;
    if !metadata.is_file() {
        return Err(invalid(&path, "expected a regular file"));
    }
    let file = fs::File::open(target).map_err(|source| io_error(&path, source))?;
    let mut bytes = Vec::with_capacity(metadata.len().min(MAX_TEXT_BYTES as u64) as usize + 1);
    // 多读一个字节区分恰好达到上限和超限，文件增长时仍受读取上限约束。
    file.take(MAX_TEXT_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|source| io_error(&path, source))?;
    if bytes.len() > MAX_TEXT_BYTES {
        return Err(invalid(
            &path,
            format_args!("file exceeds maximum size of {MAX_TEXT_BYTES} bytes"),
        ));
    }
    String::from_utf8(bytes).map_err(|source| {
        io_error(
            &path,
            io::Error::new(io::ErrorKind::InvalidData, source.utf8_error()),
        )
    })
}
