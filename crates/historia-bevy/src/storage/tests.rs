#![allow(clippy::expect_used)]

use std::convert::Infallible;
use std::sync::Barrier;
use std::thread;

use historia_core::{
    Command, Context, Event, Fact, Intent, Minute, Moment, Phase, RngCheckpoint, RuleEvaluation,
    Rules, Schedule, Session, TriggerRules, World,
};

use yuki_platform::staging::Staging;

use super::*;

trait StorageExt {
    fn storage(&self) -> Storage;
}

impl StorageExt for Staging {
    fn storage(&self) -> Storage {
        Storage::new(self.path().join("我的存档"))
    }
}

struct TestRules;

impl Rules for TestRules {
    type Error = Infallible;

    fn evaluate(&mut self, event: &Event, _: Context<'_>) -> RuleEvaluation<Self::Error> {
        let commands = match event {
            Event::ScheduledEvent { event, .. } if event.as_str() == "intro" => vec![
                Command::RecordMoment {
                    key: "intro.message".into(),
                },
                Command::OfferChoice { choice: id("road") },
            ],
            Event::ChoiceMade { .. } => vec![Command::RecordMoment {
                key: "choice.message".into(),
            }],
            Event::ScheduledEvent { .. } => vec![
                Command::RecordMoment {
                    key: "ending.message".into(),
                },
                Command::EndSession {
                    key: "ending.message".into(),
                },
            ],
        };
        Ok(commands).into()
    }
}

fn id(value: &str) -> Id {
    Id::new(value).expect("valid test ID")
}

fn world() -> World {
    World {
        protagonist: id("protagonist"),
        people: [id("protagonist")].into(),
        facts: [(id("guide"), Fact::Id(id("protagonist")))].into(),
        relationships: [(id("protagonist"), 5)].into(),
        events: [id("intro"), id("ending")].into(),
        choices: [(id("road"), [id("left"), id("right")].into())].into(),
        messages: [
            "intro.message".into(),
            "choice.message".into(),
            "ending.message".into(),
        ]
        .into(),
        schedule: vec![
            Schedule {
                event: id("intro"),
                minute: Minute(15),
            },
            Schedule {
                event: id("ending"),
                minute: Minute(30),
            },
        ],
    }
}

fn awaiting_choice() -> Session {
    let mut session = Session::new(world()).expect("valid test session");
    session
        .apply(Intent::AdvanceTo(Minute(15)), &mut TestRules)
        .expect("advance to choice");
    session
}

fn finish(session: &mut Session) {
    let Phase::AwaitingChoice { instance, .. } = session.snapshot().phase else {
        panic!("expected a pending choice");
    };
    session
        .apply(
            Intent::Choose {
                instance,
                option: id("right"),
            },
            &mut TestRules,
        )
        .expect("choose right");
    session
        .apply(Intent::AdvanceTo(Minute(30)), &mut TestRules)
        .expect("reach the ending");
}

fn request(checkpoint: SessionCheckpoint) -> SaveRequest {
    SaveRequest {
        slot: Slot::One,
        expected_revision: None,
        session_id: SessionId::new().expect("allocate session ID"),
        identity: SaveIdentity {
            id: id("test-scenario"),
            version: "1.0.0".into(),
            scene: id("main"),
            digest: "a".repeat(64),
        },
        source_hint: None,
        checkpoint,
    }
}

fn update(summary: &SaveSummary, checkpoint: SessionCheckpoint) -> SaveRequest {
    SaveRequest {
        slot: Slot::One,
        expected_revision: Some(summary.revision),
        session_id: summary.session_id.clone(),
        identity: summary.identity.clone(),
        source_hint: summary.source_hint.clone(),
        checkpoint,
    }
}

fn loaded(storage: &Storage) -> LoadedSave {
    storage
        .load(Slot::One)
        .expect("read SQLite save")
        .expect("saved slot")
}

fn edit_sql(storage: &Storage, sql: &str) {
    Connection::open(storage.slot_path(Slot::One))
        .expect("open SQLite fixture")
        .execute_batch(sql)
        .expect("edit SQLite fixture");
}

#[test]
fn saves_pending_choice_and_resumes_the_same_path() {
    let scratch =
        Staging::create(&std::env::temp_dir(), "historia-saves").expect("create test directory");
    let storage = scratch.storage();
    for slot in Slot::ALL {
        assert_eq!(storage.summary(slot).expect("read empty slot"), None);
    }
    assert!(!storage.directory.exists());

    let mut original = awaiting_choice();
    let checkpoint = original.checkpoint();
    let summary = storage
        .save(request(checkpoint.clone()))
        .expect("write pending choice");
    drop(storage);

    let reopened = scratch.storage();
    let saved = loaded(&reopened);
    assert_eq!(saved.summary, summary);
    assert_eq!(
        reopened.summary(Slot::One).expect("read saved metadata"),
        Some(summary)
    );
    assert_eq!(saved.checkpoint, checkpoint);
    assert_eq!(reopened.summary(Slot::Two).expect("read empty slot"), None);
    assert_eq!(
        reopened.summary(Slot::Three).expect("read empty slot"),
        None
    );

    let mut restored = Session::restore(world(), TriggerRules::default(), saved.checkpoint)
        .expect("restore committed choice");
    finish(&mut original);
    finish(&mut restored);
    assert_eq!(restored.checkpoint(), original.checkpoint());
    assert!(matches!(restored.snapshot().phase, Phase::Ended { .. }));
}

#[test]
fn rolls_back_all_tables_after_timeline_write_failure_and_allows_retry() {
    let scratch =
        Staging::create(&std::env::temp_dir(), "historia-saves").expect("create test directory");
    let storage = scratch.storage();
    let mut session = awaiting_choice();
    let original_checkpoint = session.checkpoint();
    let first = storage
        .save(request(original_checkpoint.clone()))
        .expect("save initial checkpoint");
    edit_sql(
        &storage,
        "CREATE TRIGGER fail_ending BEFORE INSERT ON timeline_entries
         WHEN NEW.sequence = 3
         BEGIN SELECT RAISE(ABORT, 'injected timeline failure'); END;",
    );

    finish(&mut session);
    let ending = session.checkpoint();
    assert!(matches!(
        storage.save(update(&first, ending.clone())),
        Err(StorageError::Sqlite { .. })
    ));
    let unchanged = loaded(&storage);
    assert_eq!(unchanged.summary, first);
    assert_eq!(unchanged.checkpoint, original_checkpoint);

    edit_sql(&storage, "DROP TRIGGER fail_ending;");
    let retry = storage
        .save(update(&first, ending.clone()))
        .expect("retry save");
    assert_ne!(retry.revision, first.revision);
    assert_eq!(loaded(&storage).checkpoint, ending);

    assert!(matches!(
        storage.save(update(&first, ending.clone())),
        Err(StorageError::Stale { .. })
    ));
    assert_eq!(loaded(&storage).checkpoint, ending);
}

#[test]
fn only_one_writer_can_commit_the_same_slot_revision() {
    let scratch =
        Staging::create(&std::env::temp_dir(), "historia-saves").expect("create test directory");
    let storage = scratch.storage();
    let checkpoint = awaiting_choice().checkpoint();
    let initial = storage
        .save(request(checkpoint.clone()))
        .expect("save checkpoint");
    let start = Barrier::new(2);
    thread::scope(|scope| {
        let save = || {
            start.wait();
            storage.save(update(&initial, checkpoint.clone()))
        };
        let left = scope.spawn(save);
        let right = scope.spawn(save);
        let outcomes = [
            left.join().expect("left writer"),
            right.join().expect("right writer"),
        ];
        assert_eq!(outcomes.iter().filter(|result| result.is_ok()).count(), 1);
        assert_eq!(
            outcomes
                .iter()
                .filter(|result| matches!(result, Err(StorageError::Stale { .. })))
                .count(),
            1
        );
    });
    assert_eq!(loaded(&storage).checkpoint, checkpoint);
}

#[test]
fn round_trips_and_clears_package_source_hint() {
    let scratch =
        Staging::create(&std::env::temp_dir(), "historia-saves").expect("create test directory");
    let storage = scratch.storage();
    let checkpoint = awaiting_choice().checkpoint();
    let source = scratch.path().join("外部剧本 package");
    let mut initial = request(checkpoint.clone());
    initial.source_hint = Some(source.clone());
    let saved = storage.save(initial).expect("save a package path hint");
    assert_eq!(saved.source_hint, Some(source));
    assert_eq!(loaded(&storage).summary, saved);

    let mut next = update(&saved, checkpoint);
    next.source_hint = None;
    let cleared = storage.save(next).expect("clear the package path hint");
    assert_eq!(cleared.source_hint, None);
    assert_eq!(loaded(&storage).summary, cleared);
}

#[cfg(unix)]
#[test]
fn omits_non_utf8_package_source_hint() {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;

    let scratch =
        Staging::create(&std::env::temp_dir(), "historia-saves").expect("create test directory");
    let storage = scratch.storage();
    let mut pending = request(awaiting_choice().checkpoint());
    pending.source_hint = Some(scratch.path().join(OsString::from_vec(vec![0xff])));
    let saved = storage
        .save(pending)
        .expect("save despite a non-UTF-8 path");
    assert_eq!(saved.source_hint, None);
    assert_eq!(loaded(&storage).summary, saved);
}

#[test]
fn round_trips_save_time_at_sqlite_integer_limit() {
    let scratch =
        Staging::create(&std::env::temp_dir(), "historia-saves").expect("create test directory");
    let storage = scratch.storage();
    fs::create_dir_all(&storage.directory).expect("create save directory");
    let path = storage.slot_path(Slot::One);
    let database = sqlite::Database::new(&path, Slot::One);
    let mut connection = database
        .connect(OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE)
        .expect("open SQLite fixture");
    let checkpoint = awaiting_choice().checkpoint();
    let limit = u64::try_from(i64::MAX).expect("positive signed integer");
    let saved = database
        .save(&mut connection, request(checkpoint.clone()), limit)
        .expect("write the maximum SQLite INTEGER");
    assert_eq!(saved.saved_at, limit);
    assert_eq!(loaded(&storage).summary, saved);

    assert!(matches!(
        database.save(&mut connection, update(&saved, checkpoint), limit + 1),
        Err(StorageError::Sqlite {
            source: rusqlite::Error::ToSqlConversionFailure(_),
            ..
        })
    ));
    assert_eq!(loaded(&storage).summary, saved);

    edit_sql(
        &storage,
        "PRAGMA ignore_check_constraints = ON; UPDATE save_meta SET saved_at = -1;",
    );
    assert!(matches!(
        storage.summary(Slot::One),
        Err(StorageError::Corrupt { detail, .. }) if detail.contains("invalid save timestamp")
    ));
}

#[test]
fn retries_initial_save_after_database_initialization_rolls_back() {
    let scratch =
        Staging::create(&std::env::temp_dir(), "historia-saves").expect("create test directory");
    let storage = scratch.storage();
    let checkpoint = awaiting_choice().checkpoint();
    let mut invalid = request(checkpoint.clone());
    invalid.identity.version.clear();
    assert!(matches!(
        storage.save(invalid),
        Err(StorageError::Sqlite { .. })
    ));
    assert_eq!(storage.summary(Slot::One).expect("read empty slot"), None);
    storage
        .save(request(checkpoint.clone()))
        .expect("retry initial save");
    assert_eq!(loaded(&storage).checkpoint, checkpoint);
}

#[test]
fn replaces_tail_when_overwriting_from_an_earlier_branch() {
    let scratch =
        Staging::create(&std::env::temp_dir(), "historia-saves").expect("create test directory");
    let storage = scratch.storage();
    let mut session = awaiting_choice();
    let mut branch = session.checkpoint();
    finish(&mut session);
    let original = storage
        .save(request(session.checkpoint()))
        .expect("save original branch");
    branch.snapshot.timeline.push(Moment {
        minute: Minute(15),
        key: "branch.message".into(),
    });
    let rewound = storage
        .save(update(&original, branch.clone()))
        .expect("replace divergent timeline");
    assert_eq!(loaded(&storage).checkpoint, branch);

    let mut new_game = request(awaiting_choice().checkpoint());
    new_game.expected_revision = Some(rewound.revision);
    let replaced = storage.save(new_game).expect("replace with new session");
    assert_ne!(replaced.session_id, rewound.session_id);
    assert_eq!(loaded(&storage).checkpoint, awaiting_choice().checkpoint());
}

#[test]
fn accepts_checkpoint_payload_before_random_state_and_preserves_current_rng() {
    let scratch =
        Staging::create(&std::env::temp_dir(), "historia-saves").expect("create test directory");
    let storage = scratch.storage();
    let checkpoint = awaiting_choice().checkpoint();
    let mut with_rng = checkpoint.clone();
    with_rng.triggered.insert(id("trigger"));
    with_rng.rng = Some(RngCheckpoint {
        version: 1,
        state: u64::MAX,
    });
    storage
        .save(request(with_rng.clone()))
        .expect("save random state");
    assert_eq!(loaded(&storage).checkpoint, with_rng);

    let mut legacy = serde_json::to_value(&checkpoint).expect("encode test checkpoint");
    legacy["snapshot"]["timeline"] = serde_json::json!([]);
    let legacy = legacy.as_object_mut().expect("checkpoint object");
    legacy.remove("triggered");
    legacy.remove("rng");
    Connection::open(storage.slot_path(Slot::One))
        .expect("open SQLite fixture")
        .execute(
            "UPDATE checkpoint SET payload = ?1",
            [serde_json::to_vec(legacy).expect("encode legacy checkpoint")],
        )
        .expect("write legacy payload");
    assert_eq!(loaded(&storage).checkpoint, checkpoint);
}

#[test]
fn rejects_bad_and_unsupported_slot_files_without_rewriting_them() {
    let scratch =
        Staging::create(&std::env::temp_dir(), "historia-saves").expect("create test directory");
    let storage = scratch.storage();
    fs::create_dir_all(&storage.directory).expect("create save directory");
    let path = storage.slot_path(Slot::One);
    fs::write(&path, b"not a SQLite save").expect("write corrupt fixture");
    assert!(matches!(
        storage.load(Slot::One),
        Err(StorageError::Corrupt { .. })
    ));
    assert!(matches!(
        storage.save(request(awaiting_choice().checkpoint())),
        Err(StorageError::Corrupt { .. })
    ));
    assert_eq!(
        fs::read(&path).expect("read corrupt fixture"),
        b"not a SQLite save"
    );

    fs::remove_file(&path).expect("remove test fixture");
    let checkpoint = awaiting_choice().checkpoint();
    let initial = storage
        .save(request(checkpoint.clone()))
        .expect("write save");
    for (component, expected_version, set, reset) in [
        (
            "SQLite schema",
            3,
            "PRAGMA user_version = 3;",
            "PRAGMA user_version = 2;",
        ),
        (
            "save format",
            2,
            "UPDATE save_meta SET format_version = 2;",
            "UPDATE save_meta SET format_version = 1;",
        ),
        (
            "rules",
            2,
            "UPDATE save_meta SET rules_version = 2;",
            "UPDATE save_meta SET rules_version = 1;",
        ),
    ] {
        edit_sql(&storage, set);
        let before = fs::read(&path).expect("read future-format fixture");
        for result in [
            storage.load(Slot::One).map(|_| ()),
            storage
                .save(update(&initial, checkpoint.clone()))
                .map(|_| ()),
        ] {
            assert!(matches!(
                result,
                Err(StorageError::Unsupported {
                    component: actual,
                    version,
                    ..
                }) if actual == component && version == expected_version
            ));
        }
        assert_eq!(fs::read(&path).expect("read untouched fixture"), before);
        edit_sql(&storage, reset);
    }

    edit_sql(
        &storage,
        "UPDATE checkpoint SET timeline_end = timeline_end + 1;",
    );
    assert!(matches!(
        storage.load(Slot::One),
        Err(StorageError::Corrupt { .. })
    ));
    edit_sql(
        &storage,
        "UPDATE checkpoint SET timeline_end = timeline_end - 1, payload = X'00';",
    );
    let before = fs::read(&path).expect("read bad checkpoint fixture");
    assert!(matches!(
        storage.load(Slot::One),
        Err(StorageError::Corrupt { .. })
    ));
    assert!(matches!(
        storage.save(update(&initial, checkpoint)),
        Err(StorageError::Corrupt { .. })
    ));
    assert_eq!(fs::read(&path).expect("read untouched checkpoint"), before);
}

#[test]
fn rejects_v1_schema_without_scenario_scene_as_unsupported() {
    let scratch =
        Staging::create(&std::env::temp_dir(), "historia-saves").expect("create test directory");
    let storage = scratch.storage();
    fs::create_dir_all(&storage.directory).expect("create save directory");
    let path = storage.slot_path(Slot::One);

    let mut checkpoint = awaiting_choice().checkpoint();
    let timeline = std::mem::take(&mut checkpoint.snapshot.timeline);
    let payload = serde_json::to_vec(&checkpoint).expect("encode v1 checkpoint");
    let session_id = SessionId::new().expect("allocate session ID");

    // 构造 PR #40 之前的 v1 结构存档：save_meta 不含 scenario_scene 列。
    let connection = Connection::open(&path).expect("create v1 SQLite fixture");
    connection
        .execute_batch(
            "CREATE TABLE save_meta (
                singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
                slot_name TEXT NOT NULL,
                format_version INTEGER NOT NULL,
                rules_version INTEGER NOT NULL,
                scenario_id TEXT NOT NULL,
                scenario_version TEXT NOT NULL CHECK (length(scenario_version) > 0),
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
            ) STRICT;",
        )
        .expect("create v1 tables");
    connection
        .pragma_update(None, "application_id", 0x414F_4849_i64)
        .expect("set application_id");
    connection
        .pragma_update(None, "user_version", 1_i64)
        .expect("set v1 user_version");
    connection
        .execute(
            "INSERT INTO save_meta VALUES (1, ?1, 1, 1, 'test-scenario', '1.0.0', ?2, 1, 1, NULL)",
            rusqlite::params![Slot::One.name(), "a".repeat(64)],
        )
        .expect("insert v1 save_meta");
    connection
        .execute(
            "INSERT INTO checkpoint VALUES (1, ?1, ?2, ?3)",
            rusqlite::params![
                session_id.0,
                i64::try_from(timeline.len()).expect("timeline length"),
                payload
            ],
        )
        .expect("insert v1 checkpoint");
    for (index, moment) in timeline.iter().enumerate() {
        connection
            .execute(
                "INSERT INTO timeline_entries (sequence, minute, kind, entry_key)
                 VALUES (?1, ?2, 'message', ?3)",
                rusqlite::params![
                    i64::try_from(index + 1).expect("timeline sequence"),
                    moment.minute.0,
                    moment.key
                ],
            )
            .expect("insert v1 timeline entry");
    }
    drop(connection);

    let before = fs::read(&path).expect("read v1 fixture");
    assert!(matches!(
        storage.summary(Slot::One),
        Err(StorageError::Unsupported {
            component: "SQLite schema",
            version: 1,
            ..
        })
    ));
    assert!(matches!(
        storage.load(Slot::One),
        Err(StorageError::Unsupported {
            component: "SQLite schema",
            version: 1,
            ..
        })
    ));
    assert!(matches!(
        storage.save(request(awaiting_choice().checkpoint())),
        Err(StorageError::Unsupported {
            component: "SQLite schema",
            version: 1,
            ..
        })
    ));
    assert_eq!(fs::read(&path).expect("read untouched v1 fixture"), before);
}
