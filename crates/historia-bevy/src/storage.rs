//! 使用独立的 SQLite 文件保存槽位，并按同一提交恢复快照和时间线。

use std::error::Error;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, SystemTimeError, UNIX_EPOCH};

use aoidos_platform::FileLock;
use historia_core::{Id, SessionCheckpoint};
use rusqlite::{Connection, OpenFlags, TransactionBehavior};

pub(crate) use recovery::{RecoveryMode, SaveTarget};
mod recovery;

mod sqlite;
#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Slot {
    One,
    Two,
    Three,
}

impl Slot {
    pub const ALL: [Self; 3] = [Self::One, Self::Two, Self::Three];

    pub fn number(self) -> u8 {
        match self {
            Self::One => 1,
            Self::Two => 2,
            Self::Three => 3,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::One => "slot-1",
            Self::Two => "slot-2",
            Self::Three => "slot-3",
        }
    }

    fn path_in(self, directory: &Path) -> PathBuf {
        directory.join(format!("{}.sqlite3", self.name()))
    }
}

/// 同一经历跨槽位和续玩保留的标识。
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct SessionId(String);

impl SessionId {
    pub fn new() -> Result<Self, StorageError> {
        let connection = Connection::open_in_memory().map_err(StorageError::SessionId)?;
        connection
            .query_row("SELECT lower(hex(randomblob(16)))", [], |row| row.get(0))
            .map(Self)
            .map_err(StorageError::SessionId)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct SaveIdentity {
    pub id: Id,
    pub version: String,
    pub scene: Id,
    pub digest: String,
}

/// 保存请求获准时槽位的已提交版本。
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct SaveRevision(i64);

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct SaveSummary {
    pub identity: SaveIdentity,
    /// 只用于定位剧本候选目录，恢复前由宿主校验身份与摘要。
    pub source_hint: Option<PathBuf>,
    pub session_id: SessionId,
    pub saved_at: u64,
    pub revision: SaveRevision,
}

pub(super) struct LoadedSave {
    pub summary: SaveSummary,
    pub checkpoint: SessionCheckpoint,
}

pub(super) struct SaveRequest {
    pub slot: Slot,
    pub expected_revision: Option<SaveRevision>,
    pub expected_file: Option<recovery::Fingerprint>,
    pub session_id: SessionId,
    pub identity: SaveIdentity,
    pub source_hint: Option<PathBuf>,
    pub checkpoint: SessionCheckpoint,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum SaveComponent {
    Schema,
    Format,
    Rules,
}

impl fmt::Display for SaveComponent {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Schema => "SQLite schema",
            Self::Format => "save format",
            Self::Rules => "rules",
        })
    }
}

#[derive(Debug)]
pub(super) enum StorageError {
    Io {
        path: PathBuf,
        source: io::Error,
    },
    Sqlite {
        path: PathBuf,
        source: rusqlite::Error,
    },
    Corrupt {
        path: PathBuf,
        detail: String,
        source: Option<Box<dyn Error + Send + Sync>>,
    },
    Unsupported {
        path: PathBuf,
        component: SaveComponent,
        version: i64,
    },
    Busy {
        path: PathBuf,
        source: Box<dyn Error + Send + Sync>,
    },
    Sidecar {
        path: PathBuf,
    },
    Stale {
        path: PathBuf,
    },
    Encode {
        path: PathBuf,
        source: serde_json::Error,
    },
    Clock(SystemTimeError),
    SessionId(rusqlite::Error),
}

impl fmt::Display for StorageError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, source } => write!(formatter, "{}: {source}", path.display()),
            Self::Sqlite { path, source } => {
                write!(formatter, "{}: SQLite: {source}", path.display())
            }
            Self::Corrupt { path, detail, .. } => {
                write!(formatter, "{}: invalid save: {detail}", path.display())
            }
            Self::Unsupported {
                path,
                component,
                version,
            } => write!(
                formatter,
                "{}: unsupported {component} version {version}",
                path.display()
            ),
            Self::Busy { path, source } => {
                write!(formatter, "{}: save slot busy: {source}", path.display())
            }
            Self::Sidecar { path } => write!(
                formatter,
                "{}: SQLite sidecar prevents file replacement",
                path.display()
            ),
            Self::Stale { path } => write!(formatter, "{}: save slot changed", path.display()),
            Self::Encode { path, source } => {
                write!(
                    formatter,
                    "{}: cannot encode checkpoint: {source}",
                    path.display()
                )
            }
            Self::Clock(source) => write!(formatter, "cannot determine save time: {source}"),
            Self::SessionId(source) => write!(formatter, "cannot allocate session ID: {source}"),
        }
    }
}

impl Error for StorageError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::Sqlite { source, .. } | Self::SessionId(source) => Some(source),
            Self::Corrupt { source, .. } => source.as_deref().map(|source| source as &dyn Error),
            Self::Encode { source, .. } => Some(source),
            Self::Clock(source) => Some(source),
            Self::Busy { source, .. } => Some(source.as_ref()),
            Self::Sidecar { .. } | Self::Unsupported { .. } | Self::Stale { .. } => None,
        }
    }
}

#[derive(Clone)]
pub(super) struct Storage {
    directory: PathBuf,
}

impl Storage {
    pub fn new(directory: PathBuf) -> Self {
        Self { directory }
    }

    /// 校验槽位并读取摘要，供菜单选择槽位与定位剧本包使用。
    pub fn summary(&self, slot: Slot) -> Result<Option<SaveSummary>, StorageError> {
        self.read(slot, |database, connection| database.summary(connection))
    }

    /// 在同一读事务内加载身份与状态，供宿主校验剧本后恢复。
    pub fn load(&self, slot: Slot) -> Result<Option<LoadedSave>, StorageError> {
        self.read(slot, |database, connection| database.load(connection))
    }

    fn read<T>(
        &self,
        slot: Slot,
        read: impl FnOnce(&sqlite::Database<'_>, &Connection) -> Result<Option<T>, StorageError>,
    ) -> Result<Option<T>, StorageError> {
        let path = self.slot_path(slot);
        if !Self::slot_exists(&path)? {
            return Ok(None);
        }
        let database = sqlite::Database::new(&path, slot);
        let mut connection = database.connect(OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        let transaction = connection
            .transaction_with_behavior(TransactionBehavior::Deferred)
            .map_err(|source| database.sqlite_error(source))?;
        read(&database, &transaction)
    }

    /// 只有槽位仍处于请求获准时的版本才执行整笔写入。
    pub fn save(&self, request: SaveRequest) -> Result<SaveSummary, StorageError> {
        let _lock = self.lock(request.slot)?;
        let path = self.slot_path(request.slot);
        if let Some(file) = request.expected_file {
            Self::verify_file(&path, file)?;
        } else if Self::slot_exists(&path)? {
            return Err(StorageError::Stale { path });
        }
        let database = sqlite::Database::new(&path, request.slot);
        let mut connection =
            database.connect(OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE)?;
        database.save(&mut connection, request, saved_at()?)
    }

    fn lock(&self, slot: Slot) -> Result<FileLock, StorageError> {
        fs::create_dir_all(&self.directory)
            .map_err(|source| Self::io_error(&self.directory, source))?;
        let path = self.directory.join(format!("{}.lock", slot.name()));
        FileLock::acquire(&path, Duration::from_secs(3)).map_err(|source| {
            if source.kind() == io::ErrorKind::TimedOut {
                StorageError::Busy {
                    path,
                    source: Box::new(source),
                }
            } else {
                Self::io_error(&path, source)
            }
        })
    }

    fn slot_path(&self, slot: Slot) -> PathBuf {
        slot.path_in(&self.directory)
    }

    fn slot_exists(path: &Path) -> Result<bool, StorageError> {
        match fs::symlink_metadata(path) {
            Ok(metadata) if metadata.is_file() => Ok(true),
            Ok(_) => Err(Self::io_error(
                path,
                io::Error::new(io::ErrorKind::InvalidInput, "expected a regular save file"),
            )),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(source) => Err(Self::io_error(path, source)),
        }
    }

    fn io_error(path: &Path, source: io::Error) -> StorageError {
        StorageError::Io {
            path: path.to_path_buf(),
            source,
        }
    }
}

fn saved_at() -> Result<u64, StorageError> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .map_err(StorageError::Clock)
}
