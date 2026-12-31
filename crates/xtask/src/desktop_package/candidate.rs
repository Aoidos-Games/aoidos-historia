//! 用外部提供的提交、标签和清单摘要复核下载。验证阶段只读取文件。

use std::collections::BTreeSet;
use std::fs;
use std::io::Read;
use std::path::Path;

use yuki_platform::file_publication::{PublishMode, StagedFile};
use yuki_xtask::tools::sha256_bytes;

use super::{APP, Manifest, Target, archive, plain_metadata, require_new};
use crate::Result;
use crate::tools::sha256_file;

mod content;
mod input;
mod set;
#[cfg(test)]
mod tests;

use input::Action;

/// 限制外来 JSON 的读取量。构建和复验共用此上限，归档本体以流式摘要检查。
const MAX_MANIFEST: usize = 16 * 1024 * 1024;

fn is_digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|ch| ch.is_ascii_digit() || (b'a'..=b'f').contains(&ch))
}

pub(super) fn validate_contents(manifest: &Manifest) -> Result {
    content::validate(&manifest.scenarios, &manifest.files, &manifest.executable)
}

pub(super) fn encode(manifest: &impl serde::Serialize) -> Result<Vec<u8>> {
    let bytes = serde_json::to_vec_pretty(manifest)?;
    if bytes.len() > MAX_MANIFEST {
        return Err("交付清单超过 16 MiB".into());
    }
    Ok(bytes)
}

pub(super) fn run(root: &Path, args: &[&str]) -> Result {
    let request = input::parse(args)?;
    let dir = root.join(request.dir);
    let release = Release {
        source: request.source,
        version: request.version,
    };
    match request.action {
        Action::Verify {
            target,
            sha256,
            unpacked,
        } => {
            let bundle = release.verify(&dir, target, Some(sha256))?;
            if let Some(parent) = unpacked {
                let program = (target != Target::WINDOWS).then_some(target.executable);
                archive::verify_unpacked(
                    &root.join(parent),
                    &target.stem(release.version),
                    &bundle.manifest.files,
                    program,
                )?;
                println!("已复核解包目录中的 {} 个文件", bundle.manifest.files.len());
                if cfg!(windows) && program.is_some() {
                    println!("当前系统不能验证 Unix 可执行位，请在目标系统补验");
                }
            }
            println!(
                "清单与归档复核通过 {} SHA-256 {}",
                bundle.manifest.archive, bundle.manifest.sha256
            );
        }
        Action::Collect { out } => {
            let out = root.join(out);
            require_new(&out)?;
            let parent = out.parent().ok_or("汇总路径需要文件名")?;
            if parent.canonicalize()?.starts_with(dir.canonicalize()?) {
                return Err("汇总清单须写到三平台输入目录之外".into());
            }
            let bytes = release.collect(&dir)?;
            let staged = StagedFile::prepare(&out, |writer| writer.write_all(&bytes))?;
            staged.commit(PublishMode::NoReplace)?;
            println!(
                "汇总清单 {}\nSHA-256 {}",
                out.display(),
                sha256_bytes(&bytes)
            );
        }
        Action::VerifySet { manifest, sha256 } => {
            let approved = read_manifest(&root.join(manifest), Some(sha256))?;
            if approved.bytes != release.collect(&dir)? {
                return Err("三平台交付与指定的汇总清单不一致".into());
            }
            println!(
                "三平台候选和汇总清单复核通过 {} SHA-256 {sha256}",
                release.source
            );
        }
    }
    Ok(())
}

struct Release<'a> {
    source: &'a str,
    version: &'a str,
}

struct Bundle {
    manifest: Manifest,
    digest: String,
}

struct Document {
    bytes: Vec<u8>,
    digest: String,
}

fn read_manifest(path: &Path, trusted: Option<&str>) -> Result<Document> {
    let metadata = plain_metadata(path)?;
    if !metadata.is_file() || metadata.len() > MAX_MANIFEST as u64 {
        return Err(format!("清单必须是 16 MiB 以内的普通文件 {}", path.display()).into());
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    fs::File::open(path)?
        .take(MAX_MANIFEST as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 != metadata.len() {
        return Err(format!("清单长度在读取期间变化 {}", path.display()).into());
    }
    let digest = sha256_bytes(&bytes);
    if trusted.is_some_and(|value| value != digest) {
        return Err(format!("清单 SHA-256 不匹配 {}", path.display()).into());
    }
    Ok(Document { bytes, digest })
}

// 比较实际目录项，避免只打开预期文件而遗漏额外资产、重名副本与大小写错误。
fn exact_directory<'a>(path: &Path, expected: impl IntoIterator<Item = &'a str>) -> Result {
    if !plain_metadata(path)?.is_dir() {
        return Err(format!("交付路径不是普通目录 {}", path.display()).into());
    }
    let mut missing = expected.into_iter().collect::<BTreeSet<_>>();
    for entry in fs::read_dir(path)? {
        let name = entry?.file_name();
        if !name.to_str().is_some_and(|key| missing.remove(key)) {
            return Err(format!(
                "交付目录 {} 含有额外项 {name:?}，请核对目标、标签和目录布局",
                path.display()
            )
            .into());
        }
    }
    if !missing.is_empty() {
        return Err(format!("交付目录 {} 缺少 {missing:?}", path.display()).into());
    }
    Ok(())
}

impl Release<'_> {
    fn verify(&self, dir: &Path, target: Target, trusted: Option<&str>) -> Result<Bundle> {
        // 只用显式校验过的版本与目标派生路径，清单中的路径不参与磁盘寻址。
        let filename = format!("{}.json", target.stem(self.version));
        let name = target.archive(self.version);
        exact_directory(dir, [filename.as_str(), name.as_str()])?;
        let document = read_manifest(&dir.join(&filename), trusted)?;
        let manifest = self.decode(&document.bytes, target)?;
        let path = dir.join(name);
        archive::verify_archive_file(&path)?;
        if fs::metadata(&path)?.len() != manifest.size {
            return Err(format!("归档大小不符 {}", path.display()).into());
        }
        if sha256_file(&path)? != manifest.sha256 {
            return Err(format!("归档 SHA-256 不符 {}", path.display()).into());
        }
        Ok(Bundle {
            manifest,
            digest: document.digest,
        })
    }

    fn decode(&self, bytes: &[u8], target: Target) -> Result<Manifest> {
        let manifest: Manifest = serde_json::from_slice(bytes)
            .map_err(|err| format!("无法解析 {} 交付清单，{err}", target.triple))?;
        if manifest.schema != 1
            || manifest.application != APP
            || manifest.kind != "candidate"
            || manifest.profile != "release"
        {
            return Err("仅接受格式 1 的 release 主分支候选清单".into());
        }
        if manifest.commit != self.source || manifest.version != self.version {
            return Err(format!("候选提交或版本与指定的提交、标签不一致 {}", target.triple).into());
        }
        if manifest.target != target.triple
            || manifest.executable != target.executable
            || manifest.archive != target.archive(self.version)
        {
            return Err(format!("候选目标或文件名不匹配 {}", target.triple).into());
        }
        if manifest.size == 0 || !is_digest(&manifest.sha256) {
            return Err("归档大小或摘要无效".into());
        }
        if encode(&manifest)? != bytes {
            return Err("候选清单不符合标准编码，需检查是否有重复路径或被重新写入".into());
        }
        validate_contents(&manifest)?;
        Ok(manifest)
    }
}
