#![allow(clippy::expect_used)]

use std::convert::Infallible;
use std::env;
use std::sync::Barrier;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use historia_core::{
    Command, Context, Event, Fact, Intent, Minute, Moment, Phase, RngCheckpoint, Rules, Schedule,
    Session, TriggerRules, World,
};

use super::*;

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        loop {
            let nonce = NEXT.fetch_add(1, Ordering::Relaxed);
            let path =
                env::temp_dir().join(format!("historia saves {} {nonce}", std::process::id()));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("cannot create test directory: {error}"),
            }
        }
    }

    fn storage(&self) -> Storage {
        Storage::new(self.0.join("我的存档"))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct TestRules;

impl Rules for TestRules {
    type Error = Infallible;

    fn evaluate(&mut self, event: &Event, _: Context<'_>) -> Result<Vec<Command>, Self::Error> {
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
        Ok(commands)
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
    let scratch = Scratch::new();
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
    let scratch = Scratch::new();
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
    let scratch = Scratch::new();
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
    let scratch = Scratch::new();
    let storage = scratch.storage();
    let checkpoint = awaiting_choice().checkpoint();
    let source = scratch.0.join("外部剧本 package");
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

    let scratch = Scratch::new();
    let storage = scratch.storage();
    let mut pending = request(awaiting_choice().checkpoint());
    pending.source_hint = Some(scratch.0.join(OsString::from_vec(vec![0xff])));
    let saved = storage
        .save(pending)
        .expect("save despite a non-UTF-8 path");
    assert_eq!(saved.source_hint, None);
    assert_eq!(loaded(&storage).summary, saved);
}

#[test]
fn round_trips_save_time_at_sqlite_integer_limit() {
    let scratch = Scratch::new();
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
    let scratch = Scratch::new();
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
    let scratch = Scratch::new();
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
    let scratch = Scratch::new();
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
    let scratch = Scratch::new();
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
    for (component, set, reset) in [
        (
            "SQLite schema",
            "PRAGMA user_version = 2;",
            "PRAGMA user_version = 1;",
        ),
        (
            "save format",
            "UPDATE save_meta SET format_version = 2;",
            "UPDATE save_meta SET format_version = 1;",
        ),
        (
            "rules",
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
                    version: 2,
                    ..
                }) if actual == component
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
