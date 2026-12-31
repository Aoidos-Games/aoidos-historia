//! 随包保留实际构建组件的许可和声明。相同字节在包中只存一份。

use std::collections::BTreeSet;
use std::fmt::Write;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::Value;

use super::plain_metadata;
use crate::Result;
use crate::paths::Project;
use crate::tools::{download_and_verify, sha256_file, verify_sha256};

const SUPPLEMENTS: &str = include_str!("licenses.json");

pub(super) fn stage(project: &Project, package: &Path, dependencies: &[Value]) -> Result {
    let licenses = package.join("licenses");
    fs::create_dir(&licenses)?;
    copy_document(&project.root().join("LICENSE"), &package.join("LICENSE"))?;
    for file in ["OFL-NotoSansSC.txt", "OFL-NotoSansTC.txt"] {
        copy_document(
            &project.root().join("assets/fonts").join(file),
            &licenses.join(file),
        )?;
    }

    let mut text = String::from(
        "本机 release 构建用到的第三方组件，包括构建脚本和过程宏。\n\
         以下按 Cargo 包名和版本列出许可声明。原文按 SHA-256 归集在 licenses 目录。\n\
         中文字体见 OFL-NotoSansSC.txt 与 OFL-NotoSansTC.txt。Fira Mono 字体见 bevy_text 附项。\n",
    );
    let supplements: Vec<Value> = serde_json::from_str(SUPPLEMENTS)?;
    for dependency in dependencies {
        let name = field(dependency, "name")?;
        let key = format!("{name}-{}", field(dependency, "version")?);
        let manifest = Path::new(field(dependency, "manifest_path")?);
        let root = manifest.parent().ok_or("依赖清单缺少父目录")?;
        let license = dependency["license"].as_str().unwrap_or("见随包许可文件");
        writeln!(text, "\n{key} · {license}")?;
        if let Some(repo) = dependency["repository"].as_str() {
            writeln!(text, "{repo}")?;
        }
        let mut documents = BTreeSet::new();
        for file in local_files(root, dependency)? {
            let title = file
                .file_name()
                .and_then(|s| s.to_str())
                .ok_or("许可文件名无效")?;
            documents.insert(format!("{title} · {}", include_document(&licenses, &file)?));
        }
        // 两个上游发布的 crate 与对应提交都没有独立许可文件。标出参考文本的性质。
        match key.as_str() {
            "constgebra-0.1.4" => {
                documents.insert("Apache-2.0 标准文本见包根 LICENSE".to_owned());
            }
            "dispatch-0.2.0" => writeln!(
                text,
                "Cargo 声明作者 Steven Sheldon，附 SPDX 的 MIT 参考文本。"
            )?,
            _ => {}
        }
        for item in supplements.iter().filter(|item| applies(item, &key)) {
            let (url, digest) = pinned_document(item)?;
            let path = project.cache().join("archives/notices").join(digest);
            if std::env::var("CARGO_NET_OFFLINE").is_ok_and(|flag| flag == "true") {
                verify_sha256(&path, digest).map_err(|error| {
                    format!("{key} 许可缓存不可用，请联网执行一次打包或补充缓存 {url}，{error}")
                })?;
            } else {
                download_and_verify(project.kit(), &url, &path, digest, Duration::from_secs(60))?;
            }
            documents.insert(format!("{url} · {}", include_document(&licenses, &path)?));
        }
        if documents.is_empty() {
            return Err(format!("缺少 {key} 的许可材料，请核实锁定版本并补充来源").into());
        }
        for line in documents {
            writeln!(text, "  {line}")?;
        }
    }
    fs::write(package.join("THIRD-PARTY-NOTICES.txt"), text)?;
    Ok(())
}

fn field<'a>(value: &'a Value, key: &str) -> Result<&'a str> {
    value[key]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("缺少打包元数据字段 {key}").into())
}

fn applies(item: &Value, key: &str) -> bool {
    item["packages"]
        .as_array()
        .is_some_and(|items| items.iter().any(|package| package == key))
}

fn pinned_document(item: &Value) -> Result<(String, &str)> {
    let raw = field(item, "source")?;
    let digest = field(item, "sha256")?;
    let parts = raw.split('/').collect::<Vec<_>>();
    if parts.len() < 4
        || parts[2].len() != 40
        || !parts[2].bytes().all(|ch| ch.is_ascii_hexdigit())
        || parts
            .iter()
            .any(|part| part.is_empty() || matches!(*part, "." | ".."))
        || !raw
            .bytes()
            .all(|ch| ch.is_ascii_alphanumeric() || b"-_./".contains(&ch))
        || digest.len() != 64
        || !digest.bytes().all(|ch| ch.is_ascii_hexdigit())
    {
        return Err(format!("补充许可必须绑定完整上游提交与 SHA-256，实际来源 {raw}").into());
    }
    Ok((format!("https://raw.githubusercontent.com/{raw}"), digest))
}

fn is_document(name: &str) -> bool {
    let name = name.to_ascii_uppercase();
    !name.ends_with(".RS")
        && matches!(
            name.split(['.', '-', '_', ' ']).next(),
            Some("LICENSE" | "LICENCE" | "COPYING" | "COPYRIGHT" | "NOTICE" | "UNLICENSE" | "OFL")
        )
}

fn local_files(root: &Path, dependency: &Value) -> Result<BTreeSet<PathBuf>> {
    let mut files = BTreeSet::new();
    if let Some(relative) = dependency["license_file"].as_str() {
        files.insert(root.join(relative));
    }
    let mut directories = vec![root];
    // 共享工作区的根许可由 Git 一起检出，子 crate 不另存副本。
    if matches!(
        dependency["name"].as_str(),
        Some("yuki-platform" | "aoidos-platform")
    ) {
        directories.push(root.ancestors().nth(2).ok_or("缺少共享库工作区根目录")?);
    }
    for directory in directories {
        for entry in fs::read_dir(directory)? {
            let entry = entry?;
            if entry.file_type()?.is_file() && entry.file_name().to_str().is_some_and(is_document) {
                files.insert(entry.path());
            }
        }
    }
    Ok(files)
}

fn copy_document(path: &Path, target: &Path) -> Result {
    check_document(path)?;
    fs::copy(path, target)?;
    Ok(())
}

fn check_document(path: &Path) -> Result {
    let metadata = plain_metadata(path)?;
    if !metadata.is_file() || metadata.len() == 0 {
        return Err(format!("许可文件缺失或为空 {}", path.display()).into());
    }
    Ok(())
}

fn include_document(directory: &Path, path: &Path) -> Result<String> {
    check_document(path)?;
    let filename = format!("{}.txt", sha256_file(path)?);
    let target = directory.join(&filename);
    if !target.try_exists()? {
        fs::copy(path, &target)?;
    }
    Ok(format!("licenses/{filename}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn supplement_sources_are_pinned_and_match_exact_versions() -> Result {
        let items: Vec<Value> = serde_json::from_str(SUPPLEMENTS)?;
        for item in &items {
            pinned_document(item)?;
            assert!(
                item["packages"]
                    .as_array()
                    .is_some_and(|keys| !keys.is_empty()),
                "{item}"
            );
        }
        assert!(items.iter().any(|item| applies(item, "bevy_text-0.20.1")));
        assert!(!items.iter().any(|item| applies(item, "bevy_text-0.20.2")));
        let moving = json!({"source":"org/repo/main/LICENSE","sha256":"0".repeat(64)});
        let error = pinned_document(&moving).err().ok_or("不应接受分支名")?;
        assert!(error.to_string().contains("上游提交"), "{error}");
        Ok(())
    }

    #[test]
    #[cfg(not(miri))]
    fn required_license_cannot_be_empty_or_missing() -> Result {
        let root = crate::tools::Staging::create(&std::env::temp_dir(), "historia license")?;
        let file = root.path().join("LICENSE");
        let target = root.path().join("copy");
        let missing = copy_document(&file, &target)
            .err()
            .ok_or("未发现缺失许可")?;
        assert!(missing.to_string().contains("LICENSE"), "{missing}");
        fs::write(&file, b"")?;
        let empty = copy_document(&file, &target).err().ok_or("未发现空许可")?;
        assert!(empty.to_string().contains("为空"), "{empty}");
        assert!(!target.try_exists()?);
        Ok(())
    }

    #[test]
    fn recognizes_license_variants_without_including_unrelated_sources() {
        for name in [
            "LICENSE",
            "License.rst",
            "Unlicense",
            "OFL.txt",
            "COPYING-MIT",
            "NOTICE.md",
        ] {
            assert!(is_document(name), "{name}");
        }
        for name in [
            "Cargo.toml",
            "README.md",
            "licensed.rs",
            "COPYING.rs",
            "src",
        ] {
            assert!(!is_document(name), "{name}");
        }
    }
}
