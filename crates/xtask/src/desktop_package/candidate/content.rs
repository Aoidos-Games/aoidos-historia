//! 校验候选清单声明的剧本身份与便携包文件结构。

use std::collections::{BTreeMap, BTreeSet};

use historia_core::Id;

use super::super::{Package, Scene, manifest::FilePaths};
use super::is_digest;
use crate::Result;

#[cfg(test)]
mod tests;

pub(super) fn validate(
    scenarios: &[Package],
    files: &BTreeMap<String, String>,
    executable: &str,
) -> Result<()> {
    validate_scenarios(scenarios)?;
    if executable.is_empty() || executable.contains('/') || executable.contains('\\') {
        return Err("可执行文件名必须是单个便携路径段".into());
    }

    let mut paths = FilePaths::default();
    let mut package_dirs = BTreeSet::new();
    let mut manifests = BTreeSet::new();
    let mut has_notice_digest = false;
    for (raw, digest) in files {
        if !is_digest(digest) {
            return Err(format!("文件摘要不是小写 SHA-256：{raw}").into());
        }
        paths.insert(raw)?;
        if let Some(rest) = raw.strip_prefix("scenarios/") {
            let (directory, file) = rest.split_once('/').ok_or("剧本文件必须属于一个包目录")?;
            package_dirs.insert(directory);
            if file == "scenario.toml" {
                manifests.insert(directory);
            }
        } else if let Some(name) = raw.strip_prefix("licenses/") {
            if matches!(name, "OFL-NotoSansSC.txt" | "OFL-NotoSansTC.txt") {
                continue;
            }
            if name.strip_suffix(".txt") != Some(digest.as_str()) {
                return Err(format!("许可文件必须使用匹配内容摘要的名称 {raw}").into());
            }
            has_notice_digest = true;
        } else if !matches!(
            raw.as_str(),
            "README.txt" | "LICENSE" | "THIRD-PARTY-NOTICES.txt"
        ) && raw != executable
        {
            return Err(format!("包内文件不在允许的顶层或 scenarios 目录 {raw}").into());
        }
    }

    for required in [
        executable,
        "README.txt",
        "LICENSE",
        "THIRD-PARTY-NOTICES.txt",
        "licenses/OFL-NotoSansSC.txt",
        "licenses/OFL-NotoSansTC.txt",
    ] {
        if !files.contains_key(required) {
            return Err(format!("便携包缺少必需文件 {required}").into());
        }
    }
    if !has_notice_digest {
        return Err("licenses 中缺少文件摘要与文件名相同的 SHA-256 文本".into());
    }
    if package_dirs.len() != scenarios.len() || manifests.len() != scenarios.len() {
        return Err(format!(
            "官方剧本目录与 scenario.toml 数量必须匹配清单：包 {}、目录 {}、清单 {}",
            scenarios.len(),
            package_dirs.len(),
            manifests.len()
        )
        .into());
    }
    if !files.contains_key("scenarios/verification/scenario.toml") {
        return Err("官方剧本缺少 verification/scenario.toml".into());
    }
    Ok(())
}

fn validate_scenarios(scenarios: &[Package]) -> Result<()> {
    let mut previous: Option<(&str, &str)> = None;
    for package in scenarios {
        validate_id(&package.id, "剧本包")?;
        if package.version.is_empty()
            || package.version.trim() != package.version
            || package.version.chars().any(char::is_control)
        {
            return Err(format!("剧本包版本为空或含首尾空格、控制字符：{}", package.id).into());
        }
        let key = (package.id.as_str(), package.version.as_str());
        if previous.is_some_and(|last| last >= key) {
            return Err("剧本包必须按 (id, version) 严格排序且不得重复".into());
        }
        previous = Some(key);
        let mut previous_scene: Option<&str> = None;
        for scene in &package.scenes {
            validate_scene(scene)?;
            if previous_scene.is_some_and(|last| last >= scene.id.as_str()) {
                return Err(format!("剧本场景必须按 id 严格排序且不得重复：{}", package.id).into());
            }
            previous_scene = Some(scene.id.as_str());
        }
        if package.scenes.is_empty() {
            return Err(format!("剧本包没有场景：{}", package.id).into());
        }
    }
    if !scenarios.iter().any(|package| {
        package.id == "verification" && package.scenes.iter().any(|scene| scene.id == "letter")
    }) {
        return Err("官方剧本清单缺少 verification/letter".into());
    }
    Ok(())
}

fn validate_scene(scene: &Scene) -> Result<()> {
    validate_id(&scene.id, "场景")?;
    if !is_digest(&scene.digest) {
        return Err(format!("场景内容摘要不是小写 SHA-256：{}", scene.id).into());
    }
    Ok(())
}

fn validate_id(value: &str, kind: &str) -> Result<()> {
    if Id::new(value).is_err() {
        return Err(format!("{kind} ID 无效：{value:?}").into());
    }
    Ok(())
}
