//! 只有玩家选定处理方式并再次确认后，才可用新存档替换识别出的旧档或坏档。

use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use aoidos_platform::write_atomic_replace;
use rusqlite::{Connection, MAIN_DB};
use sha2::{Digest, Sha256};

use super::{SaveRequest, SaveSummary, Slot, Storage, StorageError, saved_at, sqlite};

pub(crate) enum SaveTarget {
    Ordinary {
        previous: Option<SaveSummary>,
        file: Option<Fingerprint>,
    },
    Recovery(Box<Recovery>),
}

pub(crate) struct Recovery {
    pub(crate) reason: StorageError,
    slot: Slot,
    fingerprint: Fingerprint,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum RecoveryMode {
    Archive,
    Replace,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Fingerprint {
    length: u64,
    modified: Option<SystemTime>,
    digest: [u8; 32],
}

impl Storage {
    /// 重新建档可能复用原修订号。普通覆盖和显式恢复均须绑定玩家确认前的文件。
    pub(crate) fn inspect(&self, slot: Slot) -> Result<SaveTarget, StorageError> {
        let path = self.slot_path(slot);
        if !Self::slot_exists(&path)? {
            return Ok(SaveTarget::Ordinary {
                previous: None,
                file: None,
            });
        }
        let _lock = self.lock(slot)?;
        let file = fingerprint(&path)?;
        match self.summary(slot) {
            Ok(previous) => Ok(SaveTarget::Ordinary {
                previous,
                file: Some(file),
            }),
            Err(reason @ (StorageError::Unsupported { .. } | StorageError::Corrupt { .. })) => {
                self.reject_sidecars(slot)?;
                Ok(SaveTarget::Recovery(Box::new(Recovery {
                    reason,
                    slot,
                    fingerprint: file,
                })))
            }
            Err(error) => Err(error),
        }
    }

    /// 先构造完整的新数据库。归档成功后才发布新文件，任何失败均不降级为直接覆盖。
    pub(crate) fn recover(
        &self,
        request: SaveRequest,
        recovery: Recovery,
        mode: RecoveryMode,
    ) -> Result<(SaveSummary, Option<PathBuf>), StorageError> {
        let path = self.slot_path(request.slot);
        if request.slot != recovery.slot {
            return Err(StorageError::Stale { path });
        }
        let _lock = self.lock(request.slot)?;
        self.verify_recovery(&path, &recovery)?;

        let mut memory = Connection::open_in_memory().map_err(|source| StorageError::Sqlite {
            path: path.clone(),
            source,
        })?;
        let database = sqlite::Database::new(&path, request.slot);
        let saved_at = saved_at()?;
        let summary = database.save(&mut memory, request, saved_at)?;
        let serialized = memory
            .serialize(MAIN_DB)
            .map_err(|source| database.sqlite_error(source))?;

        self.verify_recovery(&path, &recovery)?;
        let backup = match mode {
            RecoveryMode::Archive => Some(self.archive(recovery.slot, saved_at)?),
            RecoveryMode::Replace => None,
        };
        write_atomic_replace(&path, &*serialized)
            .map_err(|source| Self::io_error(&path, source))?;
        Ok((summary, backup))
    }

    /// 在同目录为旧文件保留独立名称。硬链接不覆盖已有备份，发布时只替换槽位名称。
    pub(super) fn archive(&self, slot: Slot, timestamp: u64) -> Result<PathBuf, StorageError> {
        let original = self.slot_path(slot);
        for serial in 0..10_000 {
            let suffix = if serial == 0 {
                String::new()
            } else {
                format!(".{serial}")
            };
            let backup = self
                .directory
                .join(format!("{}.{timestamp}{suffix}.bak", slot.name()));
            match fs::hard_link(&original, &backup) {
                Ok(()) => return Ok(backup),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(source) => return Err(Self::io_error(&backup, source)),
            }
        }
        Err(Self::io_error(
            &original,
            io::Error::new(io::ErrorKind::AlreadyExists, "backup name space exhausted"),
        ))
    }

    fn verify_recovery(&self, path: &Path, recovery: &Recovery) -> Result<(), StorageError> {
        self.reject_sidecars(recovery.slot)?;
        Self::verify_file(path, recovery.fingerprint)
    }

    pub(super) fn verify_file(path: &Path, expected: Fingerprint) -> Result<(), StorageError> {
        if !Self::slot_exists(path)? || fingerprint(path)? != expected {
            return Err(StorageError::Stale {
                path: path.to_path_buf(),
            });
        }
        Ok(())
    }

    fn reject_sidecars(&self, slot: Slot) -> Result<(), StorageError> {
        let base = self.slot_path(slot);
        for suffix in ["-wal", "-shm", "-journal"] {
            let mut name = base.as_os_str().to_os_string();
            name.push(suffix);
            let path = PathBuf::from(name);
            if Self::slot_exists(&path)? {
                return Err(StorageError::Sidecar { path });
            }
        }
        Ok(())
    }
}

pub(super) fn fingerprint(path: &Path) -> Result<Fingerprint, StorageError> {
    let metadata = fs::symlink_metadata(path).map_err(|source| Storage::io_error(path, source))?;
    if !metadata.is_file() {
        return Err(Storage::io_error(
            path,
            io::Error::new(io::ErrorKind::InvalidInput, "expected a regular save file"),
        ));
    }
    let mut file = fs::File::open(path).map_err(|source| Storage::io_error(path, source))?;
    let mut hasher = Sha256::new();
    let mut buffer = [0_u8; 8192];
    loop {
        let count = file
            .read(&mut buffer)
            .map_err(|source| Storage::io_error(path, source))?;
        if count == 0 {
            break;
        }
        hasher.update(&buffer[..count]);
    }
    Ok(Fingerprint {
        length: metadata.len(),
        modified: metadata.modified().ok(),
        digest: hasher.finalize().into(),
    })
}
