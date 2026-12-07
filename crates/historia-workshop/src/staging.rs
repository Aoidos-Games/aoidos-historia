//! 工作坊发布锁、暂存目录分配与遗留暂存回收。

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use historia_luau::{STAGING_DIR, load_with_sources};

use super::{WorkshopError, invalid, io_error};

pub(super) const STAGE_MARKER: &str = ".aoidos-workshop-stage";

/// 退出作用域时自动删除的暂存目录守卫。
pub(super) struct StageCleanup(pub(super) PathBuf);

impl Drop for StageCleanup {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// 发布期间持有的文件锁，同时在加锁后安全回收已废弃的暂存目录。
pub(super) struct PublishLock {
    _file: fs::File,
}

impl PublishLock {
    pub(super) fn acquire(staging: &Path) -> Result<Self, WorkshopError> {
        let path = staging.join("publish.lock");
        let file = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)
            .map_err(|source| io_error(&path, source))?;
        match file.try_lock() {
            Ok(()) => {
                cleanup_abandoned_stages(staging)?;
                Ok(Self { _file: file })
            }
            Err(fs::TryLockError::WouldBlock) => {
                Err(invalid(&path, "another editor publish is in progress"))
            }
            Err(source) => Err(io_error(&path, source.into())),
        }
    }
}

/// 确保并返回本地发布目录下的暂存根目录。
pub(super) fn staging_directory(catalog: &Path) -> Result<PathBuf, WorkshopError> {
    let path = catalog.join(STAGING_DIR);
    match fs::create_dir(&path) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(source) => return Err(io_error(&path, source)),
    }
    let metadata = fs::symlink_metadata(&path).map_err(|source| io_error(&path, source))?;
    if !metadata.is_dir() {
        return Err(invalid(
            &path,
            "expected a local workshop staging directory",
        ));
    }
    Ok(path)
}

/// 在暂存根目录下保留一个带标记文件的独占暂存目录。
pub(super) fn unique_stage(staging: &Path) -> Result<StageCleanup, WorkshopError> {
    reserve_stage(staging, "")
}

/// 在指定目录下按前缀分配独占暂存目录，写入归属标记并创建 `package` 子目录。
pub(super) fn reserve_stage(staging: &Path, prefix: &str) -> Result<StageCleanup, WorkshopError> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    for _ in 0..100 {
        let nonce = NEXT.fetch_add(1, Ordering::Relaxed);
        let stage = staging.join(format!("{prefix}{}-{nonce}", std::process::id()));
        match fs::create_dir(&stage) {
            Ok(()) => {
                let cleanup = StageCleanup(stage);
                let marker = cleanup.0.join(STAGE_MARKER);
                fs::File::create_new(&marker).map_err(|source| io_error(&marker, source))?;
                let package = cleanup.0.join("package");
                fs::create_dir(&package).map_err(|source| io_error(&package, source))?;
                return Ok(cleanup);
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(source) => return Err(io_error(&stage, source)),
        }
    }
    Err(invalid(staging, "unable to reserve staging path"))
}

fn cleanup_abandoned_stages(staging: &Path) -> Result<(), WorkshopError> {
    for entry in fs::read_dir(staging).map_err(|source| io_error(staging, source))? {
        let entry = entry.map_err(|source| io_error(staging, source))?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let Some((pid, nonce)) = name.split_once('-') else {
            continue;
        };
        if pid.is_empty()
            || nonce.is_empty()
            || !pid.bytes().all(|byte| byte.is_ascii_digit())
            || !nonce.bytes().all(|byte| byte.is_ascii_digit())
        {
            continue;
        }
        let path = entry.path();
        let kind = entry
            .file_type()
            .map_err(|source| io_error(&path, source))?;
        if kind.is_dir() && is_abandoned_stage(&path)? {
            fs::remove_dir_all(&path).map_err(|source| io_error(&path, source))?;
        }
    }
    Ok(())
}

fn is_abandoned_stage(path: &Path) -> Result<bool, WorkshopError> {
    let marker = path.join(STAGE_MARKER);
    match fs::symlink_metadata(&marker) {
        Ok(metadata) => return Ok(metadata.is_file() && metadata.len() == 0),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(source) => return Err(io_error(&marker, source)),
    }
    // 旧版直接在数字目录里写包。回收能验证的旧包及尚未写入内容的目录。
    let mut entries = fs::read_dir(path).map_err(|source| io_error(path, source))?;
    if entries
        .next()
        .transpose()
        .map_err(|source| io_error(path, source))?
        .is_none()
    {
        return Ok(true);
    }
    let Ok((scenario, sources)) = load_with_sources(path, None) else {
        return Ok(false);
    };
    // API v3 引入时，工坊写入暂存目录已要求所有权标记。
    if scenario.api_version > 2 {
        return Ok(false);
    }
    let expected = sources
        .paths()
        .iter()
        .map(|relative| path.join(relative))
        .collect::<BTreeSet<_>>();
    let mut directories = vec![path.to_path_buf()];
    while let Some(directory) = directories.pop() {
        for entry in fs::read_dir(&directory).map_err(|source| io_error(&directory, source))? {
            let entry = entry.map_err(|source| io_error(&directory, source))?;
            let child = entry.path();
            let kind = entry
                .file_type()
                .map_err(|source| io_error(&child, source))?;
            if kind.is_file() && expected.contains(&child) {
                continue;
            }
            if kind.is_dir()
                && expected
                    .iter()
                    .any(|file| file != &child && file.starts_with(&child))
            {
                directories.push(child);
            } else {
                return Ok(false);
            }
        }
    }
    Ok(true)
}
