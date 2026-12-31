//! 只复制索引中的官方剧本，按装载器返回的身份生成清单。

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use historia_luau::{Script, load_all};

use super::{Package, Scene, plain_metadata};
use crate::Result;

#[cfg(all(test, not(miri)))]
mod tests;

/// 输入来自已检查过的 Git 索引，目标是当前进程独占的空剧本目录。
pub(super) fn stage(root: &Path, package: &Path, files: &[PathBuf]) -> Result<Vec<Package>> {
    let catalog = package.join("scenarios");
    fs::create_dir(&catalog)?;
    for relative in files {
        let target = package.join(relative);
        fs::create_dir_all(target.parent().ok_or("剧本目标缺少父目录")?)?;
        let mut source = fs::File::open(root.join(relative))?;
        let mut output = fs::File::create_new(&target)?;
        std::io::copy(&mut source, &mut output)?;
    }
    inventory(&catalog)
}

/// 一份官方包可以有多个场景。目录名决定默认冒烟入口，清单身份决定存档能否匹配。
pub(super) fn inventory(catalog: &Path) -> Result<Vec<Package>> {
    let mut packages = BTreeMap::new();
    let mut smoke = false;
    for entry in fs::read_dir(catalog)? {
        let root = entry?.path();
        if !plain_metadata(&root)?.is_dir() {
            return Err(format!("未识别的官方剧本目录项 {}", root.display()).into());
        }
        let mut scenes = load_all(&root)
            .map_err(|error| format!("官方剧本包 {} 无效，{error}", root.display()))?;
        scenes.sort_by(|a, b| a.scene_id.cmp(&b.scene_id));
        let first = scenes.first().ok_or("官方剧本包需要至少一个场景")?;
        let mut entries = Vec::with_capacity(scenes.len());
        for scene in &scenes {
            Script::new(scene)?;
            smoke |= root.ends_with("verification")
                && scene.id.as_str() == "verification"
                && scene.scene_id.as_str() == "letter";
            entries.push(Scene {
                id: scene.scene_id.as_str().to_owned(),
                digest: scene.content_digest().to_owned(),
            });
        }
        let key = (first.id.clone(), first.version.clone());
        if packages.insert(key, entries).is_some() {
            return Err(format!("重复的官方剧本 {} {}", first.id, first.version).into());
        }
    }
    if !smoke {
        return Err("官方剧本缺少 verification/letter 冒烟场景".into());
    }
    Ok(packages
        .into_iter()
        .map(|((id, version), scenes)| Package {
            id: id.as_str().to_owned(),
            version,
            scenes,
        })
        .collect())
}
