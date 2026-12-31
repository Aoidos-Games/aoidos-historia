//! 本机桌面包归档创建与回读校验。

use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use super::plain_metadata;

#[cfg(test)]
mod tests;

use crate::tools::{Staging, sha256_file};
use crate::{Result, command};

/// 将暂存目录封装为平台归档，并立即解包校验内容完整性。
pub(super) fn create(package: &Path, archive: &Path) -> Result<BTreeMap<String, String>> {
    let parent = package.parent().ok_or("桌面包暂存目录缺少父目录")?;
    let name = package
        .file_name()
        .and_then(|part| part.to_str())
        .ok_or("桌面包暂存目录名称必须是 UTF-8")?;
    if !safe_top_name(name) {
        return Err(format!("桌面包暂存目录名称不安全 {name:?}").into());
    }
    let archive_parent = archive.parent().ok_or("归档路径缺少父目录")?;
    match fs::symlink_metadata(archive) {
        Ok(_) => {
            return Err(format!("归档目标已存在，拒绝覆盖 {}", archive.display()).into());
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    if !archive_parent.is_dir() {
        return Err(format!("归档父目录不存在 {}", archive_parent.display()).into());
    }
    if !package.is_absolute() || !archive.is_absolute() {
        return Err("桌面包暂存目录与归档路径都必须是绝对路径".into());
    }
    if archive_parent
        .canonicalize()?
        .starts_with(package.canonicalize()?)
    {
        return Err("归档路径不能位于桌面包暂存目录内".into());
    }

    let expected = inventory(package)?;
    let mut tar = tar_command();
    tar.current_dir(parent);
    if cfg!(target_os = "linux") {
        tar.arg("-czf");
    } else {
        tar.arg("-caf");
    }
    tar.arg(archive).arg("--").arg(name);
    command::run(&mut tar)?;
    verify_archive_file(archive)?;

    // 只解开本函数刚创建的归档，且目标限定在自动清理的本机暂存目录。
    let unpacked = Staging::create(&std::env::temp_dir(), "historia archive verify")?;
    let mut extract = tar_command();
    extract
        .arg("-xf")
        .arg(archive)
        .arg("-C")
        .arg(unpacked.path());
    command::run(&mut extract)?;

    verify_unpacked(unpacked.path(), name, &expected, None)?;
    #[cfg(unix)]
    let unpacked_package = unpacked.path().join(name);
    #[cfg(unix)]
    for relative in expected.keys() {
        use std::os::unix::fs::PermissionsExt;
        let before = fs::metadata(package.join(relative))?.permissions().mode();
        let after = fs::metadata(unpacked_package.join(relative))?
            .permissions()
            .mode();
        if (before & 0o111 != 0) != (after & 0o111 != 0) {
            return Err(format!("归档回读时可执行位发生变化 {relative}").into());
        }
    }
    Ok(expected)
}

/// 列出目录中所有普通文件，以 UTF-8 斜杠相对路径映射到小写 SHA-256。
pub(super) fn inventory(root: &Path) -> Result<BTreeMap<String, String>> {
    if !plain_metadata(root)?.is_dir() {
        return Err(format!("清单根路径不是目录 {}", root.display()).into());
    }
    let mut result = BTreeMap::new();
    let mut pending = vec![PathBuf::new()];
    while let Some(relative_dir) = pending.pop() {
        let dir = root.join(&relative_dir);
        let mut entries = fs::read_dir(&dir)?.peekable();
        if !relative_dir.as_os_str().is_empty() && entries.peek().is_none() {
            return Err(format!("清单不包含空目录 {}", relative_dir.display()).into());
        }
        for entry in entries {
            let entry = entry?;
            let path = entry.path();
            let relative = relative_dir.join(entry.file_name());
            let metadata = plain_metadata(&path)?;
            let text = path_text(&relative)?;
            if metadata.is_dir() {
                pending.push(relative);
            } else if metadata.is_file() {
                let digest = sha256_file(&path)?;
                if result.insert(text.clone(), digest).is_some() {
                    return Err(format!("归档清单路径重复 {text}").into());
                }
            } else {
                return Err(format!("目录包含非普通文件或目录 {}", path.display()).into());
            }
        }
    }
    Ok(result)
}

/// 对可信的已解包目录执行离线只读内容核验，不执行其中的程序。
pub(super) fn verify_unpacked(
    parent: &Path,
    stem: &str,
    expected: &BTreeMap<String, String>,
    unix_executable: Option<&str>,
) -> Result<()> {
    if !safe_top_name(stem) {
        return Err(format!("解包目录名称不安全 {stem:?}").into());
    }
    if !plain_metadata(parent)?.is_dir() {
        return Err(format!("解包父路径不是普通目录 {}", parent.display()).into());
    }
    let mut entries = fs::read_dir(parent)?;
    let entry = entries.next().ok_or("解包父目录中缺少目标目录")??;
    if entry.file_name().to_str() != Some(stem)
        || !plain_metadata(&entry.path())?.is_dir()
        || entries.next().is_some()
    {
        return Err("解包父目录必须且只能包含指定的普通目录".into());
    }
    if let Some(executable) = unix_executable {
        let relative = Path::new(executable);
        if path_text(relative)? != executable || !expected.contains_key(executable) {
            return Err(format!("可执行文件相对路径不安全 {executable:?}").into());
        }
    }
    let unpacked = entry.path();
    let actual = inventory(&unpacked)?;
    if actual != *expected {
        return Err(inventory_difference(expected, &actual).into());
    }
    #[cfg(unix)]
    if let Some(executable) = unix_executable {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(unpacked.join(executable))?
            .permissions()
            .mode();
        if mode & 0o111 == 0 {
            return Err(format!("解包程序缺少可执行位 {executable}").into());
        }
    }
    Ok(())
}

fn path_text(path: &Path) -> Result<String> {
    let mut parts = Vec::new();
    for component in path.components() {
        let std::path::Component::Normal(part) = component else {
            return Err(format!("文件路径包含歧义组件 {}", path.display()).into());
        };
        let part = part
            .to_str()
            .ok_or_else(|| format!("文件路径不是 UTF-8 {}", path.display()))?;
        if part.is_empty()
            || part == "."
            || part == ".."
            || part
                .chars()
                .any(|character| character == '/' || character == '\\' || character.is_control())
        {
            return Err(format!("文件路径包含不安全名称 {part:?}").into());
        }
        parts.push(part);
    }
    if parts.is_empty() {
        return Err("文件路径不能为空".into());
    }
    Ok(parts.join("/"))
}

fn safe_top_name(name: &str) -> bool {
    name.as_bytes()
        .first()
        .is_some_and(u8::is_ascii_alphanumeric)
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}

pub(super) fn verify_archive_file(archive: &Path) -> Result<()> {
    let metadata = plain_metadata(archive)?;
    if !metadata.is_file() || metadata.len() == 0 {
        return Err(format!("tar 没有生成非空普通归档 {}", archive.display()).into());
    }
    let mut header = [0; 4];
    fs::File::open(archive)?.read_exact(&mut header)?;
    let valid = match archive.extension().and_then(|ext| ext.to_str()) {
        Some("zip") => header == *b"PK\x03\x04",
        Some("gz") => header.starts_with(&[0x1f, 0x8b, 8]),
        _ => false,
    };
    if !valid {
        return Err(format!("归档文件头与扩展名不符 {}", archive.display()).into());
    }
    Ok(())
}

fn tar_command() -> std::process::Command {
    let mut command = std::process::Command::new(if cfg!(windows) { "tar.exe" } else { "tar" });
    command.env_remove("TAR_OPTIONS");
    #[cfg(target_os = "macos")]
    command.env("COPYFILE_DISABLE", "1");
    command
}

fn inventory_difference(
    expected: &BTreeMap<String, String>,
    actual: &BTreeMap<String, String>,
) -> String {
    let missing: Vec<_> = expected
        .keys()
        .filter(|key| !actual.contains_key(*key))
        .collect();
    let extra: Vec<_> = actual
        .keys()
        .filter(|key| !expected.contains_key(*key))
        .collect();
    let changed: Vec<_> = expected
        .iter()
        .filter_map(|(key, digest)| {
            actual
                .get(key)
                .filter(|other| *other != digest)
                .map(|_| key)
        })
        .collect();
    format!("归档回读内容不匹配（缺失 {missing:?}，多余 {extra:?}，摘要不同 {changed:?}）")
}
