//! 拥有槽位文件格式及其兼容性检查。

use std::error::Error;
use std::path::{Path, PathBuf};

use historia_core::{Id, Minute, Moment, SessionCheckpoint};
use rusqlite::{Connection, ErrorCode, OpenFlags, TransactionBehavior, params};

use super::{
    LoadedSave, SaveComponent, SaveIdentity, SaveRequest, SaveRevision, SaveSummary, SessionId,
    Slot, StorageError,
};

const APPLICATION_ID: i64 = 0x414F4849;
const SCHEMA_VERSION: i64 = 2;
const FORMAT_VERSION: i64 = 1;
const RULES_VERSION: i64 = 1;

const SCHEMA: &str = "
    CREATE TABLE save_meta (
        singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
        slot_name TEXT NOT NULL,
        format_version INTEGER NOT NULL,
        rules_version INTEGER NOT NULL,
        scenario_id TEXT NOT NULL,
        scenario_version TEXT NOT NULL CHECK (length(scenario_version) > 0),
        scenario_scene TEXT NOT NULL CHECK (length(scenario_scene) > 0),
        scenario_digest TEXT NOT NULL CHECK (length(scenario_digest) > 0),
        saved_at INTEGER NOT NULL CHECK (saved_at >= 0),
        revision INTEGER NOT NULL CHECK (revision > 0),
        source_hint TEXT
    ) STRICT;
    CREATE TABLE checkpoint (
        singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
        session_id TEXT NOT NULL,
        timeline_end INTEGER NOT NULL CHECK (timeline_end >= 0),
        payload BLOB NOT NULL
    ) STRICT;
    CREATE TABLE timeline_entries (
        sequence INTEGER PRIMARY KEY CHECK (sequence > 0),
        minute INTEGER NOT NULL CHECK (minute BETWEEN 0 AND 4294967295),
        kind TEXT NOT NULL CHECK (kind = 'message'),
        entry_key TEXT NOT NULL
    ) STRICT;
";

const UPDATE_META: &str = "
    INSERT INTO save_meta VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
    ON CONFLICT(singleton) DO UPDATE SET
        scenario_id = excluded.scenario_id,
        scenario_version = excluded.scenario_version,
        scenario_scene = excluded.scenario_scene,
        scenario_digest = excluded.scenario_digest,
        saved_at = excluded.saved_at,
        revision = excluded.revision,
        source_hint = excluded.source_hint
";

const UPDATE_CHECKPOINT: &str = "
    INSERT INTO checkpoint VALUES (1, ?1, ?2, ?3)
    ON CONFLICT(singleton) DO UPDATE SET
        session_id = excluded.session_id,
        timeline_end = excluded.timeline_end,
        payload = excluded.payload
";

pub(super) struct Database<'a> {
    path: &'a Path,
    slot: Slot,
}

struct Head {
    summary: SaveSummary,
    timeline_end: i64,
}

struct SaveMetaRow {
    identity: SaveIdentity,
    source_hint: Option<PathBuf>,
    saved_at: u64,
    revision: SaveRevision,
}

struct SlotRecord<'a> {
    identity: &'a SaveIdentity,
    session_id: &'a SessionId,
    saved_at_sql: i64,
    revision: SaveRevision,
    source_hint: Option<&'a str>,
    payload: &'a [u8],
    timeline: &'a [Moment],
    timeline_end: i64,
    prefix: usize,
}

impl<'a> Database<'a> {
    pub(super) fn new(path: &'a Path, slot: Slot) -> Self {
        Self { path, slot }
    }

    pub(super) fn connect(&self, flags: OpenFlags) -> Result<Connection, StorageError> {
        let flags = flags | OpenFlags::SQLITE_OPEN_NOFOLLOW | OpenFlags::SQLITE_OPEN_NO_MUTEX;
        // 用户目录可以经过平台符号链接，槽位文件必须留在解析后的目录中。
        let directory = self
            .path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let directory = directory
            .canonicalize()
            .map_err(|source| StorageError::Io {
                path: directory.to_path_buf(),
                source,
            })?;
        let path = self.slot.path_in(&directory);
        Connection::open_with_flags(path, flags).map_err(|source| self.sqlite_error(source))
    }

    pub(super) fn summary(
        &self,
        connection: &Connection,
    ) -> Result<Option<SaveSummary>, StorageError> {
        let Some(head) = self.head(connection)? else {
            return Ok(None);
        };
        let checkpoint = self.checkpoint(connection)?;
        self.visit_timeline(connection, head.timeline_end, &checkpoint, |_, _| {})?;
        Ok(Some(head.summary))
    }

    pub(super) fn load(&self, connection: &Connection) -> Result<Option<LoadedSave>, StorageError> {
        let Some(head) = self.head(connection)? else {
            return Ok(None);
        };
        let mut checkpoint = self.checkpoint(connection)?;
        let mut timeline = Vec::new();
        self.visit_timeline(connection, head.timeline_end, &checkpoint, |minute, key| {
            timeline.push(Moment {
                minute,
                key: key.to_owned(),
            });
        })?;
        checkpoint.snapshot.timeline = timeline;
        Ok(Some(LoadedSave {
            summary: head.summary,
            checkpoint,
        }))
    }

    fn checkpoint(&self, connection: &Connection) -> Result<SessionCheckpoint, StorageError> {
        let payload: Vec<u8> = connection
            .query_row(
                "SELECT payload FROM checkpoint WHERE singleton = 1",
                [],
                |row| row.get(0),
            )
            .map_err(|source| self.read_error(source))?;
        let checkpoint: SessionCheckpoint = serde_json::from_slice(&payload)
            .map_err(|source| self.corrupt_from("cannot decode checkpoint", source))?;
        if !checkpoint.snapshot.timeline.is_empty() {
            return Err(self.corrupt("checkpoint contains a separate timeline"));
        }
        Ok(checkpoint)
    }

    pub(super) fn save(
        &self,
        connection: &mut Connection,
        mut request: SaveRequest,
        saved_at: u64,
    ) -> Result<SaveSummary, StorageError> {
        let saved_at_sql = i64::try_from(saved_at).map_err(|source| {
            self.sqlite_error(rusqlite::Error::ToSqlConversionFailure(Box::new(source)))
        })?;
        let source_hint = request
            .source_hint
            .and_then(|path| path.into_os_string().into_string().ok());
        let timeline = std::mem::take(&mut request.checkpoint.snapshot.timeline);
        let payload =
            serde_json::to_vec(&request.checkpoint).map_err(|source| StorageError::Encode {
                path: self.path.to_path_buf(),
                source,
            })?;
        let timeline_end = i64::try_from(timeline.len())
            .map_err(|_| self.corrupt("timeline exceeds SQLite range"))?;
        let transaction = connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|source| self.sqlite_error(source))?;
        let previous = self.head(&transaction)?;
        let previous_revision = previous.as_ref().map(|head| head.summary.revision);
        if previous_revision != request.expected_revision {
            return Err(StorageError::Stale {
                path: self.path.to_path_buf(),
            });
        }

        let revision = previous_revision.map_or(0, |revision| revision.0);
        let revision = SaveRevision(
            revision
                .checked_add(1)
                .ok_or_else(|| self.corrupt("save revision is exhausted"))?,
        );
        let prefix = self.sync_timeline_prefix(
            &transaction,
            previous,
            &request.session_id,
            &request.identity,
            &timeline,
        )?;
        self.write_slot_records(
            &transaction,
            &SlotRecord {
                identity: &request.identity,
                session_id: &request.session_id,
                saved_at_sql,
                revision,
                source_hint: source_hint.as_deref(),
                payload: &payload,
                timeline: &timeline,
                timeline_end,
                prefix,
            },
        )?;
        transaction
            .commit()
            .map_err(|source| self.sqlite_error(source))?;
        Ok(SaveSummary {
            identity: request.identity,
            source_hint: source_hint.map(PathBuf::from),
            session_id: request.session_id,
            saved_at,
            revision,
        })
    }

    fn sync_timeline_prefix(
        &self,
        transaction: &Connection,
        previous: Option<Head>,
        session_id: &SessionId,
        identity: &SaveIdentity,
        timeline: &[Moment],
    ) -> Result<usize, StorageError> {
        let Some(head) = previous else {
            self.initialize(transaction)?;
            return Ok(0);
        };
        let checkpoint = self.checkpoint(transaction)?;
        // 分支从首个分歧处开始重写，仍须校验旧时间线余下的所有行。
        let mut matching =
            head.summary.session_id == *session_id && head.summary.identity == *identity;
        let mut prefix = 0;
        self.visit_timeline(
            transaction,
            head.timeline_end,
            &checkpoint,
            |minute, key| {
                matching = matching
                    && timeline
                        .get(prefix)
                        .is_some_and(|new| new.minute == minute && new.key == key);
                if matching {
                    prefix += 1;
                }
            },
        )?;
        let prefix_end =
            i64::try_from(prefix).map_err(|_| self.corrupt("timeline exceeds SQLite range"))?;
        if prefix_end < head.timeline_end {
            transaction
                .execute(
                    "DELETE FROM timeline_entries WHERE sequence > ?1",
                    [prefix_end],
                )
                .map_err(|source| self.sqlite_error(source))?;
        }
        Ok(prefix)
    }

    fn write_slot_records(
        &self,
        transaction: &Connection,
        record: &SlotRecord<'_>,
    ) -> Result<(), StorageError> {
        transaction
            .execute(
                UPDATE_META,
                params![
                    self.slot.name(),
                    FORMAT_VERSION,
                    RULES_VERSION,
                    record.identity.id.as_str(),
                    record.identity.version,
                    record.identity.scene.as_str(),
                    record.identity.digest,
                    record.saved_at_sql,
                    record.revision.0,
                    record.source_hint,
                ],
            )
            .map_err(|source| self.sqlite_error(source))?;
        transaction
            .execute(
                UPDATE_CHECKPOINT,
                params![record.session_id.0, record.timeline_end, record.payload],
            )
            .map_err(|source| self.sqlite_error(source))?;
        let mut insert = transaction
            .prepare(
                "INSERT INTO timeline_entries (sequence, minute, kind, entry_key)
                 VALUES (?1, ?2, 'message', ?3)",
            )
            .map_err(|source| self.sqlite_error(source))?;
        for (position, moment) in record.timeline.iter().enumerate().skip(record.prefix) {
            let sequence = i64::try_from(position + 1)
                .map_err(|_| self.corrupt("timeline exceeds SQLite range"))?;
            insert
                .execute(params![sequence, moment.minute.0, moment.key])
                .map_err(|source| self.sqlite_error(source))?;
        }
        Ok(())
    }

    fn initialize(&self, connection: &Connection) -> Result<(), StorageError> {
        connection
            .execute_batch(SCHEMA)
            .and_then(|()| connection.pragma_update(None, "application_id", APPLICATION_ID))
            .and_then(|()| connection.pragma_update(None, "user_version", SCHEMA_VERSION))
            .map_err(|source| self.sqlite_error(source))
    }

    fn head(&self, connection: &Connection) -> Result<Option<Head>, StorageError> {
        let application_id: i64 = connection
            .pragma_query_value(None, "application_id", |row| row.get(0))
            .map_err(|source| self.read_error(source))?;
        let schema_version: i64 = connection
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .map_err(|source| self.read_error(source))?;
        if application_id == 0 && schema_version == 0 {
            // 初次写入回滚后可能留下空文件。只有完全未初始化的数据库可重试。
            let empty: bool = connection
                .query_row(
                    "SELECT NOT EXISTS(SELECT 1 FROM sqlite_schema)",
                    [],
                    |row| row.get(0),
                )
                .map_err(|source| self.read_error(source))?;
            if empty {
                return Ok(None);
            }
        }
        if application_id != APPLICATION_ID {
            return Err(self.corrupt("wrong SQLite application ID"));
        }
        self.check_version(SaveComponent::Schema, schema_version, SCHEMA_VERSION)?;

        let meta = self.read_save_meta(connection)?;
        let (session_id, timeline_end) = self.read_checkpoint_meta(connection)?;
        Ok(Some(Head {
            summary: SaveSummary {
                identity: meta.identity,
                source_hint: meta.source_hint,
                session_id,
                saved_at: meta.saved_at,
                revision: meta.revision,
            },
            timeline_end,
        }))
    }

    fn read_save_meta(&self, connection: &Connection) -> Result<SaveMetaRow, StorageError> {
        let (slot, format, rules, id, version, scene, digest, saved_at, revision, source_hint) =
            connection
                .query_row(
                    "SELECT slot_name, format_version, rules_version, scenario_id, scenario_version,
                            scenario_scene, scenario_digest, saved_at, revision, source_hint
                     FROM save_meta WHERE singleton = 1",
                    [],
                    |row| {
                        Ok((
                            row.get::<_, String>(0)?,
                            row.get(1)?,
                            row.get(2)?,
                            row.get::<_, String>(3)?,
                            row.get::<_, String>(4)?,
                            row.get::<_, String>(5)?,
                            row.get::<_, String>(6)?,
                            row.get::<_, i64>(7)?,
                            row.get::<_, i64>(8)?,
                            row.get::<_, Option<String>>(9)?,
                        ))
                    },
                )
                .map_err(|source| self.read_error(source))?;
        self.check_version(SaveComponent::Format, format, FORMAT_VERSION)?;
        self.check_version(SaveComponent::Rules, rules, RULES_VERSION)?;
        let saved_at = u64::try_from(saved_at)
            .map_err(|source| self.corrupt_from("invalid save timestamp", source))?;
        if slot != self.slot.name()
            || version.is_empty()
            || scene.is_empty()
            || digest.is_empty()
            || revision <= 0
        {
            return Err(self.corrupt("invalid slot metadata"));
        }
        Ok(SaveMetaRow {
            identity: SaveIdentity {
                id: Id::new(id)
                    .map_err(|source| self.corrupt_from("invalid scenario ID", source))?,
                version,
                scene: Id::new(scene)
                    .map_err(|source| self.corrupt_from("invalid scenario scene", source))?,
                digest,
            },
            source_hint: source_hint.map(PathBuf::from),
            saved_at,
            revision: SaveRevision(revision),
        })
    }

    fn read_checkpoint_meta(
        &self,
        connection: &Connection,
    ) -> Result<(SessionId, i64), StorageError> {
        let (session_id, timeline_end) = connection
            .query_row(
                "SELECT session_id, timeline_end FROM checkpoint WHERE singleton = 1",
                [],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?)),
            )
            .map_err(|source| self.read_error(source))?;
        if timeline_end < 0 || !is_valid_session_id(&session_id) {
            return Err(self.corrupt("invalid checkpoint metadata"));
        }
        Ok((SessionId(session_id), timeline_end))
    }

    /// 菜单扫描、保存和读档共用逐行校验。只有读档需要保留每条记录。
    fn visit_timeline(
        &self,
        connection: &Connection,
        boundary: i64,
        checkpoint: &SessionCheckpoint,
        mut visit: impl FnMut(Minute, &str),
    ) -> Result<(), StorageError> {
        let mut statement = connection
            .prepare(
                "SELECT sequence, minute, kind, entry_key FROM timeline_entries ORDER BY sequence",
            )
            .map_err(|source| self.read_error(source))?;
        let mut rows = statement
            .query([])
            .map_err(|source| self.read_error(source))?;
        let mut last_sequence: i64 = 0;
        let mut previous = Minute(0);
        while let Some(row) = rows.next().map_err(|source| self.read_error(source))? {
            let sequence: i64 = row.get(0).map_err(|source| self.read_error(source))?;
            let minute: u32 = row.get(1).map_err(|source| self.read_error(source))?;
            let text = |column: usize| {
                row.get_ref(column)
                    .map_err(|source| self.read_error(source))?
                    .as_str()
                    .map_err(|source| self.corrupt_from("invalid timeline text", source))
            };
            let kind = text(2)?;
            let key = text(3)?;
            if last_sequence.checked_add(1) != Some(sequence)
                || sequence > boundary
                || kind != "message"
            {
                return Err(self.corrupt("invalid timeline sequence or record type"));
            }
            let minute = Minute(minute);
            checkpoint
                .validate_timeline_minute(previous, minute)
                .map_err(|source| self.corrupt_from("invalid timeline minute", source))?;
            previous = minute;
            visit(minute, key);
            last_sequence = sequence;
        }
        if last_sequence != boundary {
            return Err(self.corrupt("missing timeline entries"));
        }
        Ok(())
    }

    fn check_version(
        &self,
        component: SaveComponent,
        version: i64,
        supported: i64,
    ) -> Result<(), StorageError> {
        if version == supported {
            return Ok(());
        }
        Err(StorageError::Unsupported {
            path: self.path.to_path_buf(),
            component,
            version,
        })
    }

    pub(super) fn sqlite_error(&self, source: rusqlite::Error) -> StorageError {
        if matches!(
            source.sqlite_error_code(),
            Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase),
        ) {
            return self.corrupt_from("invalid SQLite database", source);
        }
        if matches!(
            source.sqlite_error_code(),
            Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked)
        ) {
            return StorageError::Busy {
                path: self.path.to_path_buf(),
                source: Box::new(source),
            };
        }
        StorageError::Sqlite {
            path: self.path.to_path_buf(),
            source,
        }
    }

    fn read_error(&self, source: rusqlite::Error) -> StorageError {
        if matches!(
            source,
            rusqlite::Error::QueryReturnedNoRows
                | rusqlite::Error::InvalidColumnType(..)
                | rusqlite::Error::IntegralValueOutOfRange(..)
                | rusqlite::Error::FromSqlConversionFailure(..)
                | rusqlite::Error::Utf8Error(..)
        ) || source.sqlite_error_code() == Some(ErrorCode::Unknown)
        {
            return self.corrupt_from("invalid save data or schema", source);
        }
        self.sqlite_error(source)
    }

    fn corrupt(&self, detail: &str) -> StorageError {
        StorageError::Corrupt {
            path: self.path.to_path_buf(),
            detail: detail.to_owned(),
            source: None,
        }
    }

    fn corrupt_from(
        &self,
        detail: &str,
        source: impl Error + Send + Sync + 'static,
    ) -> StorageError {
        StorageError::Corrupt {
            path: self.path.to_path_buf(),
            detail: format!("{detail}: {source}"),
            source: Some(Box::new(source)),
        }
    }
}

fn is_valid_session_id(session_id: &str) -> bool {
    session_id.len() == 32
        && session_id
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}
