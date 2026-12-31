//! 用真实后台会话验证跨帧输入、退出与恢复。

use super::*;

#[cfg(not(miri))]
mod performance;

fn opened(scene: &str) -> Result<Host, Box<dyn Error>> {
    let mut host = fixture_host("en");
    open_and_wait(&mut host, &catalog().join("verification"), scene)?;
    Ok(host)
}

#[test]
fn input_during_a_clock_batch_rechecks_only_the_first_action() -> Result<(), Box<dyn Error>> {
    let mut host = opened("ferry")?;
    host.advance_clock(Duration::from_secs(6));
    host.handle(&Action::Advance(Minute(5)), Page::InSession);
    host.handle(&Action::AdvanceTo("3".to_owned()), Page::InSession);
    // 不轮询时界面只看到上次发布的分钟，即使工作线程已经算完。
    assert_eq!(host.visible_minute(), Some(Minute(0)));
    host.wait_for_simulation()?;
    let snapshot = host.test_checkpoint()?.snapshot;
    assert_eq!(snapshot.minute, Minute(5));
    assert!(matches!(snapshot.phase, Phase::AwaitingChoice { .. }));
    assert!(host.error.is_none());
    Ok(())
}

#[test]
fn clock_rechecks_the_phase_before_accepting_a_delayed_jump() -> Result<(), Box<dyn Error>> {
    let mut host = opened("ferry")?;
    host.advance_clock(Duration::from_secs(30));
    host.handle(&Action::AdvanceTo("12".to_owned()), Page::InSession);
    host.wait_for_simulation()?;
    let checkpoint = host.test_checkpoint()?;
    assert_eq!(checkpoint.snapshot.minute, Minute(5));
    assert!(matches!(
        checkpoint.snapshot.phase,
        Phase::AwaitingChoice { .. }
    ));
    assert!(
        host.error.is_none(),
        "待选时应丢弃旧快进请求 {:?}",
        host.error
    );
    assert!(!host.clock.paused(), "旧快进请求不应改变玩家的暂停设置");

    let mut running = opened("ferry")?;
    running.advance_clock(Duration::from_secs(6));
    running.handle(&Action::AdvanceTo("3".to_owned()), Page::InSession);
    running.wait_for_simulation()?;
    assert_eq!(running.visible_minute(), Some(Minute(3)));
    assert!(running.clock.paused());
    assert!(running.error.is_none());
    Ok(())
}

#[cfg(feature = "workshop")]
#[test]
fn canceling_a_preview_restores_the_editor_without_starting_a_run() -> Result<(), Box<dyn Error>> {
    let mut host = fixture_host("en");
    let scenario = Arc::new(load(&catalog().join("verification"))?);
    let seed = host.seed;
    assert_eq!(
        host.preview_prepared(scenario.clone(), true)?,
        Page::Loading
    );
    assert_eq!(
        host.handle(&Action::Cancel, Page::Loading),
        Some(Page::Workshop)
    );
    assert_eq!(wait_for_operation(&mut host)?, None);
    assert_eq!(host.preview_console_open(), None);
    assert_eq!(host.seed, seed);
    assert!(host.active.is_none());
    assert_eq!(host.preview_prepared(scenario, true)?, Page::Loading);
    wait_for_host(&mut host, Page::InSession)?;
    let trace = host
        .take_preview_trace_update()
        .ok_or("缺少首轮试玩的种子")?;
    assert_eq!(trace, vec![format!("#1 · seed {}", seed.wrapping_add(1))]);
    Ok(())
}

#[test]
fn manual_story_point_preserves_elapsed_time_while_running() -> Result<(), Box<dyn Error>> {
    let mut host = opened("letter")?;
    host.handle(&Action::Advance(Minute(480)), Page::InSession);
    host.wait_for_simulation()?;
    let Phase::AwaitingChoice { instance, .. } = host.test_checkpoint()?.snapshot.phase else {
        return Err("缺少清晨的选择".into());
    };
    host.handle(
        &Action::Choose(instance, Id::new("deliver")?),
        Page::InSession,
    );
    host.wait_for_simulation()?;
    host.handle(&Action::Advance(Minute(750)), Page::InSession);
    // 手动推进跨过了一个前台时间片，结果仍在运行时应扣减这段时间。
    host.advance_clock(Duration::from_secs(6));
    host.wait_for_simulation()?;
    assert_eq!(host.visible_minute(), Some(Minute(750)));
    host.advance_clock(Duration::ZERO);
    host.wait_for_simulation()?;
    assert_eq!(host.visible_minute(), Some(Minute(751)));
    Ok(())
}

#[test]
fn deferred_save_inspects_the_slot_then_saves_the_committed_minute() -> Result<(), Box<dyn Error>> {
    let directory = Staging::create(&std::env::temp_dir(), "historia-clock-save")?;
    let mut host = opened("ferry")?;
    host.set_save_directory(directory.path().to_path_buf());
    host.advance_clock(Duration::from_secs(6));
    host.handle(&Action::InspectSave(Slot::One), Page::InSession);
    host.handle(&Action::InspectSave(Slot::Two), Page::InSession);
    assert!(host.operation.idle(), "自动推进提交前不应提前检查槽位");
    host.wait_for_simulation()?;
    assert!(
        matches!(host.operation, Operation::Inspecting(_)),
        "提交后才开始检查首个槽位"
    );
    wait_for_host(&mut host, Page::InSession)?;
    assert_eq!(
        host.operation.confirmation().map(|confirm| confirm.slot),
        Some(Slot::One)
    );
    let storage = Storage::new(directory.path().to_path_buf());
    assert!(storage.load(Slot::One)?.is_none());
    host.advance_clock(Duration::from_secs(60));
    host.handle(&Action::ConfirmSave, Page::InSession);
    wait_for_host(&mut host, Page::InSession)?;
    let saved = storage.load(Slot::One)?.ok_or("确认后没有存档")?;
    assert_eq!(saved.checkpoint.snapshot.minute, Minute(1));
    assert_eq!(saved.checkpoint, host.test_checkpoint()?);
    assert!(storage.load(Slot::Two)?.is_none());
    Ok(())
}

#[test]
fn save_write_owns_the_operation_until_one_commit_and_blocks_session_input()
-> Result<(), Box<dyn Error>> {
    let directory = Staging::create(&std::env::temp_dir(), "historia-save-operation")?;
    let mut host = opened("ferry")?;
    host.set_save_directory(directory.path().to_path_buf());

    host.handle(&Action::InspectSave(Slot::One), Page::InSession);
    assert!(matches!(host.operation, Operation::Inspecting(_)));
    let revision = host.revision();
    host.handle(&Action::Cancel, Page::Loading);
    host.handle(&Action::CancelSave, Page::InSession);
    host.handle(&Action::ConfirmSave, Page::InSession);
    host.handle(&Action::InspectSave(Slot::Two), Page::InSession);
    assert_eq!(host.handle(&Action::Exit, Page::InSession), None);
    host.advance_clock(Duration::from_secs(60));
    assert_eq!(host.revision(), revision);
    assert!(matches!(host.operation, Operation::Inspecting(_)));
    assert_eq!(host.visible_minute(), Some(Minute(0)));
    wait_for_host(&mut host, Page::InSession)?;
    assert_eq!(
        host.operation.confirmation().map(|save| save.slot),
        Some(Slot::One)
    );

    // 等待确认时不允许用另一目录替换已经检查过的槽位。
    let other = directory.path().join("other");
    host.set_save_directory(other.clone());
    let checkpoint = host.test_checkpoint()?;
    host.handle(&Action::ConfirmSave, Page::InSession);
    assert!(matches!(host.operation, Operation::Writing(_)));
    assert_eq!(host.handle(&Action::Cancel, Page::Loading), None);
    let revision = host.revision();
    let visible = host.visible_minute();

    host.handle(&Action::CancelSave, Page::InSession);
    host.handle(&Action::ConfirmSave, Page::InSession);
    assert_eq!(host.handle(&Action::Exit, Page::InSession), None);
    host.advance_clock(Duration::from_secs(60));
    assert!(
        matches!(host.operation, Operation::Writing(_)),
        "无效输入不能替换正在运行的写入"
    );
    assert_eq!(
        host.revision(),
        revision,
        "忙碌操作期间输入不能推进会话修订"
    );
    assert_eq!(host.visible_minute(), visible, "忙碌操作期间时间不能推进");
    assert!(host.active.is_some(), "忙碌操作期间退出不能丢弃会话");

    wait_for_host(&mut host, Page::InSession)?;
    assert!(host.operation.idle());
    let storage = Storage::new(directory.path().to_path_buf());
    let saved = storage.load(Slot::One)?.ok_or("确认后没有存档")?;
    assert_eq!(saved.checkpoint, checkpoint);
    assert_eq!(
        host.save.notice,
        Some(SaveNotice {
            slot: Slot::One,
            archive: None
        })
    );
    let db = rusqlite::Connection::open_with_flags(
        directory.path().join("slot-1.sqlite3"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )?;
    let revision: i64 = db.query_row("SELECT revision FROM save_meta", [], |row| row.get(0))?;
    assert_eq!(revision, 1, "重复的确认动作只能提交一个修订");
    assert!(!other.exists());
    assert!(storage.load(Slot::Two)?.is_none());
    Ok(())
}

fn restore(
    scenario: Arc<Scenario>,
    checkpoint: historia_core::SessionCheckpoint,
) -> Result<Launch, Box<dyn Error>> {
    Ok(Launch::Restored {
        scenario,
        checkpoint: Box::new(checkpoint),
        session_id: SessionId::new()?,
        source_hint: catalog().join("verification"),
    })
}

#[test]
fn invalid_restore_does_not_publish_a_partial_session() -> Result<(), Box<dyn Error>> {
    let mut host = fixture_host("en");
    let scenario = Arc::new(load(&catalog().join("verification"))?);
    let mut checkpoint = scenario.new_session(7)?.checkpoint();
    checkpoint.next_sequence = 0;
    let launch = restore(scenario, checkpoint)?;
    host.start_session(move || Ok(launch))?;
    assert_eq!(wait_for_operation(&mut host)?, Some(Page::Menu));
    assert!(host.active.is_none());
    assert!(
        host.error
            .as_deref()
            .is_some_and(|error| error.contains("checkpoint"))
    );
    open_and_wait(&mut host, &catalog().join("verification"), "ferry")?;
    assert_eq!(host.visible_minute(), Some(Minute(0)));
    assert!(host.error.is_none());
    Ok(())
}

#[test]
fn history_pages_are_bounded_and_do_not_change_the_restored_session() -> Result<(), Box<dyn Error>>
{
    let mut host = fixture_host("en");
    let scenario = Arc::new(load(&catalog().join("verification"))?);
    let mut checkpoint = scenario.new_session(7)?.checkpoint();
    let key = scenario
        .world
        .messages
        .first()
        .ok_or("场景缺少词条")?
        .clone();
    checkpoint.pending.clear();
    checkpoint.snapshot.minute = Minute(51);
    checkpoint.snapshot.phase = Phase::Ended { key: key.clone() };
    checkpoint.snapshot.timeline = (1..=51)
        .map(|minute| historia_core::Moment {
            minute: Minute(minute),
            key: key.clone(),
        })
        .collect();
    let launch = restore(scenario, checkpoint.clone())?;
    host.start_session(move || Ok(launch))?;
    wait_for_host(&mut host, Page::InSession)?;
    assert!(host.clock.paused());
    let check_page =
        |host: &Host, expected: std::ops::RangeInclusive<u32>| -> Result<(), Box<dyn Error>> {
            let view = host
                .active
                .as_ref()
                .ok_or("缺少读回的会话")?
                .simulation
                .view();
            assert_eq!(view.total, 51);
            assert_eq!(
                view.timeline
                    .iter()
                    .map(|moment| moment.minute.0)
                    .collect::<Vec<_>>(),
                expected.collect::<Vec<_>>()
            );
            Ok(())
        };
    check_page(&host, 28..=51)?;
    host.handle(&Action::OlderHistory, Page::InSession);
    host.handle(&Action::OlderHistory, Page::InSession);
    host.wait_for_simulation()?;
    check_page(&host, 4..=27)?;
    host.handle(&Action::OlderHistory, Page::InSession);
    host.wait_for_simulation()?;
    check_page(&host, 1..=3)?;
    assert!(
        !host
            .view(Page::InSession)
            .controls
            .iter()
            .any(|(_, action)| matches!(action, Action::OlderHistory))
    );
    host.handle(&Action::NewerHistory, Page::InSession);
    host.wait_for_simulation()?;
    check_page(&host, 4..=27)?;
    assert_eq!(host.test_checkpoint()?, checkpoint);
    Ok(())
}

#[test]
fn exiting_drops_a_pending_result_before_opening_another_scene() -> Result<(), Box<dyn Error>> {
    let mut host = opened("ferry")?;
    host.handle(&Action::Advance(Minute(5)), Page::InSession);
    assert_eq!(
        host.handle(&Action::Exit, Page::InSession),
        Some(Page::Loading)
    );
    wait_for_host(&mut host, Page::Menu)?;
    open_and_wait(&mut host, &catalog().join("verification"), "letter")?;
    host.poll_simulation();
    assert_eq!(host.visible_minute(), Some(Minute(0)));
    assert!(
        host.view(Page::InSession)
            .actions
            .iter()
            .any(|(_, action)| matches!(action, Action::Advance(Minute(480))))
    );
    assert!(host.error.is_none());
    Ok(())
}

#[test]
fn clock_debt_survives_pause_but_choice_discards_the_rest() -> Result<(), Box<dyn Error>> {
    let mut host = opened("ferry")?;
    host.advance_clock(Duration::from_secs(6));
    host.advance_clock(Duration::from_secs(120));
    host.handle(&Action::TogglePause, Page::InSession);
    host.wait_for_simulation()?;
    assert!(host.clock.paused());
    assert_eq!(host.visible_minute(), Some(Minute(1)));
    host.advance_clock(Duration::from_secs(60));
    host.handle(&Action::TogglePause, Page::InSession);
    host.advance_clock(Duration::ZERO);
    host.wait_for_simulation()?;
    assert_eq!(host.visible_minute(), Some(Minute(5)));
    assert_eq!(host.clock.accumulate(Duration::ZERO), 0);
    let action = host
        .view(Page::InSession)
        .actions
        .into_iter()
        .map(|(_, action)| action)
        .find(|action| matches!(action, Action::Choose(..)))
        .ok_or("没有出现抉择")?;
    host.handle(&action, Page::InSession);
    host.handle(&action, Page::InSession);
    host.wait_for_simulation()?;
    let committed = host.test_checkpoint()?;
    host.handle(&action, Page::InSession);
    host.advance_clock(Duration::ZERO);
    host.wait_for_simulation()?;
    assert_eq!(host.test_checkpoint()?, committed);
    assert!(host.error.is_none());
    Ok(())
}

#[test]
fn canceling_a_real_start_preserves_the_seed_and_allows_a_new_generation()
-> Result<(), Box<dyn Error>> {
    let mut host = fixture_host("en");
    let seed = host.seed;
    let path = catalog().join("verification");
    let (tx, rx) = mpsc::sync_channel(1);
    let (release, gate) = mpsc::sync_channel(1);
    let caller = std::thread::current().id();
    assert_eq!(
        host.start_session(move || {
            tx.send(std::thread::current().id())
                .map_err(|e| e.to_string())?;
            gate.recv_timeout(Duration::from_secs(10))
                .map_err(|e| e.to_string())?;
            let scenario = load(&path).map_err(|e| e.to_string())?;
            Ok(Launch::Scenario {
                source_hint: None,
                path,
                candidate: Ok(Arc::new(scenario)),
                previous: None,
            })
        })?,
        Page::Loading
    );
    let loading = rx.recv_timeout(Duration::from_secs(10))?;
    assert_ne!(loading, caller);
    let refused = host.start_session(|| Err("不应进入重复启动".to_owned()));
    assert_eq!(refused, Err(host.ui_locale().busy_loading_error()));
    assert_eq!(
        host.simulation_thread
            .as_ref()
            .map(|worker| worker.thread().id()),
        Some(loading),
        "启动失败后必须保留原工作线程的句柄"
    );
    assert_eq!(
        host.handle(&Action::Cancel, Page::Loading),
        Some(Page::Menu)
    );
    assert!(host.operation.waiting());
    release.send(())?;
    assert_eq!(wait_for_operation(&mut host)?, None);
    assert!(host.active.is_none());
    assert_eq!(host.seed, seed);
    open_and_wait(&mut host, &catalog().join("verification"), "letter")?;
    assert_eq!(host.seed, seed.wrapping_add(1));
    Ok(())
}

#[test]
fn failing_clock_batch_keeps_completed_minutes_and_renders_current_locale()
-> Result<(), Box<dyn Error>> {
    let path = PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/luau/fixtures/positive/packages/rollback"
    ));
    let mut host = fixture_host("zh-Hant");
    #[cfg(feature = "workshop")]
    host.preview_prepared(Arc::new(load(&path)?), true)?;
    #[cfg(not(feature = "workshop"))]
    assert_eq!(host.begin(Some(path), None), Some(Page::Loading));
    wait_for_host(&mut host, Page::InSession)?;
    host.advance_clock(Duration::from_secs(36));
    host.handle(&Action::Language("en"), Page::InSession);
    host.wait_for_simulation()?;
    let checkpoint = host.test_checkpoint()?;
    assert_eq!(checkpoint.snapshot.minute, Minute(3));
    assert_eq!(
        checkpoint.snapshot.facts.get(&Id::new("arrived")?),
        Some(&historia_core::Fact::Bool(true))
    );
    assert_eq!(checkpoint.snapshot.timeline.len(), 1);
    assert_eq!(
        checkpoint.pending.first().map(|event| event.minute),
        Some(Minute(4))
    );
    assert!(host.clock.paused());
    assert!(host.error.as_deref().is_some_and(
        |error| error.contains("Invalid event command") && error.contains("undeclared")
    ));
    #[cfg(feature = "workshop")]
    {
        let trace = host
            .take_preview_trace_update()
            .ok_or("缺少跨分钟试玩轨迹")?;
        assert!(
            trace
                .iter()
                .any(|line| line == "3 · arrive ← – · Committed")
        );
        assert!(
            trace
                .iter()
                .any(|line| line == "4 · invalid ← – · Rolled back")
        );
    }
    host.handle(&Action::AdvanceTo("4".to_owned()), Page::InSession);
    host.wait_for_simulation()?;
    assert_eq!(host.test_checkpoint()?, checkpoint);
    Ok(())
}

#[test]
fn smoke_reports_only_the_first_committed_story_point() -> Result<(), Box<dyn Error>> {
    let mut host = Host::new(LocalScenarios::new(Some(catalog())), "en".to_owned(), true);
    assert_eq!(
        host.begin(
            Some(catalog().join("verification")),
            Some(Id::new("ferry")?)
        ),
        Some(Page::Loading)
    );
    assert!(host.smoke_status().is_none());
    wait_for_host(&mut host, Page::InSession)?;
    let status = host.smoke_status().ok_or("没有冒烟结果")??;
    assert_eq!(status.minute, Minute(5));
    assert_eq!(
        status.moments,
        host.test_checkpoint()?.snapshot.timeline.len()
    );
    assert!(status.moments > 0);
    Ok(())
}
