//! 固定三平台顺序重新生成汇总清单。复验时与可信清单逐字节比较。

use std::path::Path;

use serde::Serialize;

use super::super::{APP, Manifest, Package, Target};
use super::{Release, encode, exact_directory};
use crate::Result;

#[derive(Serialize)]
struct Delivery<'a> {
    schema: u32,
    application: &'static str,
    commit: &'a str,
    version: &'a str,
    tag: String,
    scenarios: &'a [Package],
    targets: Vec<Entry>,
}

#[derive(Serialize)]
struct Entry {
    target: String,
    manifest: String,
    manifest_sha256: String,
    archive: String,
    size: u64,
    sha256: String,
}

impl Release<'_> {
    pub(super) fn collect(&self, dir: &Path) -> Result<Vec<u8>> {
        exact_directory(dir, Target::ALL.map(|target| target.triple))?;
        let mut first: Option<Manifest> = None;
        let mut targets = Vec::with_capacity(Target::ALL.len());
        for target in Target::ALL {
            let bundle = self.verify(&dir.join(target.triple), target, None)?;
            let manifest = bundle.manifest;
            if let Some(reference) = &first
                && (manifest.scenarios != reference.scenarios
                    || !official_files(&manifest).eq(official_files(reference)))
            {
                return Err(format!(
                    "{} 与 {} 的官方剧本声明或文件摘要不一致",
                    reference.target, target.triple
                )
                .into());
            }
            targets.push(Entry {
                target: manifest.target.clone(),
                manifest: format!("{}.json", target.stem(self.version)),
                manifest_sha256: bundle.digest,
                archive: manifest.archive.clone(),
                size: manifest.size,
                sha256: manifest.sha256.clone(),
            });
            if first.is_none() {
                first = Some(manifest);
            }
        }
        encode(&Delivery {
            schema: 1,
            application: APP,
            commit: self.source,
            version: self.version,
            tag: format!("v{}", self.version),
            scenarios: &first.ok_or("桌面目标集合为空")?.scenarios,
            targets,
        })
    }
}

fn official_files(manifest: &Manifest) -> impl Iterator<Item = (&String, &String)> {
    manifest
        .files
        .iter()
        .filter(|(path, _)| path.starts_with("scenarios/"))
}
