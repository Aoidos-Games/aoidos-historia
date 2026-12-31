use super::*;

fn test_host(directory: &Path, language: &str) -> Host {
    let mut host = fixture_host(language);
    host.set_save_directory(directory.to_owned());
    host
}

fn play(host: &mut Host) -> Result<(), Box<dyn Error>> {
    open_and_wait(
        host,
        Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../scenarios/verification"
        )),
        "letter",
    )
}

fn inspect(host: &mut Host, slot: Slot) -> Result<(), Box<dyn Error>> {
    host.handle(&Action::InspectSave(slot), Page::InSession);
    wait_for_host(host, Page::InSession)
}

fn confirm(host: &mut Host) -> Result<(), Box<dyn Error>> {
    host.handle(&Action::ConfirmSave, Page::InSession);
    wait_for_host(host, Page::InSession)
}

fn create_old_save(directory: &Path) -> Result<PathBuf, Box<dyn Error>> {
    let mut host = test_host(directory, "en");
    play(&mut host)?;
    inspect(&mut host, Slot::One)?;
    confirm(&mut host)?;
    let path = directory.join("slot-1.sqlite3");
    rusqlite::Connection::open(&path)?.pragma_update(None, "user_version", 1)?;
    Ok(path)
}

#[test]
fn menu_and_both_confirmation_steps_explain_recovery_in_each_language() -> Result<(), Box<dyn Error>>
{
    let sandbox = Staging::create(&std::env::temp_dir(), "historia-recovery-locale")?;
    let directory = sandbox.path();
    let old_path = create_old_save(directory)?;
    let original = fs::read(&old_path)?;
    let damaged = directory.join("slot-2.sqlite3");
    fs::write(&damaged, b"broken save")?;
    for (language, statuses, choices, warning, guidance) in [
        (
            "zh-Hans",
            ["存档版本不受支持", "存档已损坏", "空"],
            ["归档并新建", "直接覆盖", "确认归档并新建", "确认直接覆盖"],
            "原文件将无法保留",
            "归档或覆盖",
        ),
        (
            "zh-Hant",
            ["存檔版本不受支援", "存檔已損毀", "空"],
            ["封存並新建", "直接覆寫", "確認封存並新建", "確認直接覆寫"],
            "原檔案將無法保留",
            "封存或覆寫",
        ),
        (
            "en",
            ["Unsupported save version", "The save is corrupt", "Empty"],
            [
                "Archive and create",
                "Overwrite directly",
                "Confirm archive and create",
                "Confirm direct overwrite",
            ],
            "The original file cannot be preserved.",
            "archive or overwrite",
        ),
    ] {
        let mut host = test_host(directory, language);
        assert_eq!(host.begin(None, None), Some(Page::Loading));
        wait_for_host(&mut host, Page::Menu)?;
        let menu = host.view(Page::Menu);
        for (index, status) in statuses.iter().enumerate() {
            let expected = format!("{} · {status}", index + 1);
            assert!(
                menu.lines.iter().any(|line| line.contains(&expected)),
                "{language} 应标出 {expected}，实际为 {:?}",
                menu.lines
            );
        }
        assert!(
            menu.lines.iter().any(|line| line.contains(match language {
                "zh-Hans" => "SQLite 结构 1",
                "zh-Hant" => "SQLite 結構 1",
                _ => "SQLite schema 1",
            }) && line.contains(&old_path.display().to_string())
                && line.contains(guidance)),
            "{language} 旧档应指出版本、路径和下一步"
        );
        assert!(
            menu.lines.iter().any(
                |line| line.contains(&damaged.display().to_string()) && line.contains(guidance)
            ),
            "{language} 坏档应指出路径和下一步"
        );
        play(&mut host)?;
        inspect(&mut host, Slot::One)?;
        let first = host.view(Page::InSession);
        assert!(
            !first.lines.iter().any(|line| line.contains(guidance)),
            "已进入恢复步骤时不重复菜单引导"
        );
        assert!(
            first
                .actions
                .iter()
                .any(|(label, action)| label == choices[0]
                    && matches!(action, Action::SelectRecovery(RecoveryMode::Archive)))
        );
        assert!(
            first
                .actions
                .iter()
                .any(|(label, action)| label == choices[1]
                    && matches!(action, Action::SelectRecovery(RecoveryMode::Replace)))
        );
        assert!(
            !first
                .actions
                .iter()
                .any(|(_, action)| matches!(action, Action::ConfirmSave))
        );
        let revision = host.revision();
        host.handle(&Action::ConfirmSave, Page::InSession);
        assert_eq!(host.revision(), revision, "过早确认不应刷新界面");
        assert_eq!(
            host.operation
                .confirmation()
                .map(|prompt| (prompt.slot, prompt.mode())),
            Some((Slot::One, None)),
            "过早确认应保留槽位和未选择的恢复方式"
        );
        host.handle(&Action::CancelSave, Page::InSession);
        assert!(host.operation.idle());
        for (slot, mode, label) in [
            (Slot::One, RecoveryMode::Archive, choices[2]),
            (Slot::Two, RecoveryMode::Replace, choices[3]),
        ] {
            inspect(&mut host, slot)?;
            host.handle(&Action::SelectRecovery(mode), Page::InSession);
            host.handle(
                &Action::SelectRecovery(RecoveryMode::Archive),
                Page::InSession,
            );
            assert_eq!(host.handle(&Action::Exit, Page::InSession), None);
            let second = host.view(Page::InSession);
            assert!(
                second
                    .actions
                    .iter()
                    .any(|(text, action)| text == label && matches!(action, Action::ConfirmSave)),
                "{language} 应保持已选方式并等待二次确认"
            );
            assert_eq!(
                second.lines.iter().any(|line| line.contains(warning)),
                mode == RecoveryMode::Replace
            );
            host.handle(&Action::CancelSave, Page::InSession);
            assert!(host.operation.idle());
        }
        assert_eq!(fs::read(&old_path)?, original);
        assert_eq!(fs::read(&damaged)?, b"broken save");
    }
    Ok(())
}

#[test]
fn ordinary_confirmation_cannot_overwrite_a_recreated_slot_at_the_same_revision()
-> Result<(), Box<dyn Error>> {
    let sandbox = Staging::create(&std::env::temp_dir(), "historia-recreated-slot")?;
    let directory = sandbox.path();
    let mut first = test_host(directory, "en");
    play(&mut first)?;
    inspect(&mut first, Slot::One)?;
    confirm(&mut first)?;
    inspect(&mut first, Slot::One)?;
    let storage = Storage::new(directory.to_owned());
    let old = storage.summary(Slot::One)?.ok_or("缺少初始存档")?;

    let path = directory.join("slot-1.sqlite3");
    fs::write(&path, b"broken save")?;
    let mut second = test_host(directory, "en");
    play(&mut second)?;
    inspect(&mut second, Slot::One)?;
    second.handle(
        &Action::SelectRecovery(RecoveryMode::Replace),
        Page::InSession,
    );
    confirm(&mut second)?;
    let new = storage.summary(Slot::One)?.ok_or("缺少新档")?;
    assert_eq!(new.revision, old.revision);
    assert_ne!(new.session_id, old.session_id);
    let before = fs::read(&path)?;
    first.handle(&Action::ConfirmSave, Page::InSession);
    let message = wait_for_host_error(&mut first, Page::InSession)?;
    assert!(message.contains("slot changed"));
    assert_eq!(fs::read(path)?, before);
    Ok(())
}

#[test]
fn busy_slot_and_sqlite_companion_files_have_distinct_recovery_guidance() {
    let busy = StorageError::Busy {
        path: PathBuf::from("slot-1.lock"),
        source: Box::new(std::io::Error::from(std::io::ErrorKind::TimedOut)),
    };
    let sidecar = StorageError::Sidecar {
        path: PathBuf::from("slot-1.sqlite3-wal"),
    };
    for (locale, retry, preserve) in [
        (UiLocale::SimplifiedChinese, "稍后重试", "勿手动删除文件"),
        (UiLocale::TraditionalChinese, "稍後重試", "勿手動刪除檔案"),
        (
            UiLocale::English,
            "Try again later.",
            "Do not delete the file.",
        ),
    ] {
        let message = locale.storage_message(&busy);
        assert!(
            message.contains(retry) && message.ends_with("slot-1.lock"),
            "锁占用提示不完整 {message}"
        );
        let message = locale.storage_message(&sidecar);
        assert!(
            message.contains(preserve) && message.ends_with("slot-1.sqlite3-wal"),
            "伴随文件提示不完整 {message}"
        );
    }
}

#[test]
fn confirmed_recovery_updates_menu_and_can_reopen_both_slots() -> Result<(), Box<dyn Error>> {
    let sandbox = Staging::create(&std::env::temp_dir(), "historia-recovery-flow")?;
    let directory = sandbox.path();
    let original = fs::read(create_old_save(directory)?)?;
    fs::write(directory.join("slot-2.sqlite3"), b"broken save")?;
    let mut host = test_host(directory, "en");
    host.begin(None, None);
    wait_for_host(&mut host, Page::Menu)?;
    play(&mut host)?;
    inspect(&mut host, Slot::One)?;
    host.handle(
        &Action::SelectRecovery(RecoveryMode::Archive),
        Page::InSession,
    );
    confirm(&mut host)?;
    let notice = host.save.notice.as_ref().ok_or("未返回保存回执")?;
    assert_eq!(notice.slot, Slot::One);
    let backup = notice.archive.as_ref().ok_or("未返回归档位置")?;
    assert_eq!(fs::read(backup)?, original);
    assert!(
        host.view(Page::InSession)
            .lines
            .iter()
            .any(|line| line.ends_with(&*backup.display().to_string()))
    );
    inspect(&mut host, Slot::Two)?;
    host.handle(
        &Action::SelectRecovery(RecoveryMode::Replace),
        Page::InSession,
    );
    confirm(&mut host)?;
    assert_eq!(
        host.save.notice,
        Some(SaveNotice {
            slot: Slot::Two,
            archive: None
        })
    );
    assert_eq!(
        fs::read_dir(directory)?
            .filter_map(Result::ok)
            .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "bak"))
            .count(),
        1
    );
    for slot in [Slot::One, Slot::Two] {
        assert_eq!(
            host.handle(&Action::Exit, Page::InSession),
            Some(Page::Menu)
        );
        assert_eq!(
            host.view(Page::Menu)
                .lines
                .iter()
                .filter(|line| line.contains("Available · verification / letter"))
                .count(),
            2
        );
        assert_eq!(
            host.handle(&Action::LoadSlot(slot), Page::Menu),
            Some(Page::Loading)
        );
        wait_for_host(&mut host, Page::InSession)?;
        assert_eq!(
            host.active
                .as_ref()
                .ok_or("缺少读回的会话")?
                .scenario
                .scene_id
                .as_str(),
            "letter"
        );
    }
    Ok(())
}

#[test]
fn changed_or_inaccessible_slot_never_replaces_the_running_session() -> Result<(), Box<dyn Error>> {
    let sandbox = Staging::create(&std::env::temp_dir(), "historia-recovery-stale")?;
    let directory = sandbox.path();
    let slot = directory.join("slot-1.sqlite3");
    fs::write(&slot, b"broken one")?;
    let mut host = test_host(directory, "en");
    play(&mut host)?;
    inspect(&mut host, Slot::One)?;
    host.handle(
        &Action::SelectRecovery(RecoveryMode::Replace),
        Page::InSession,
    );
    fs::write(&slot, b"broken two")?;
    host.handle(&Action::ConfirmSave, Page::InSession);
    assert!(wait_for_host_error(&mut host, Page::InSession)?.contains("slot changed"));
    assert_eq!(fs::read(&slot)?, b"broken two");
    fs::create_dir(directory.join("slot-3.sqlite3"))?;
    host.handle(&Action::InspectSave(Slot::Three), Page::InSession);
    assert!(wait_for_host_error(&mut host, Page::InSession)?.contains("Could not access the save"));
    assert!(host.active.is_some());
    let revision = host.revision();
    let old_error = host.error.clone();
    host.handle(&Action::ConfirmSave, Page::InSession);
    host.handle(&Action::CancelSave, Page::InSession);
    assert_eq!(host.revision(), revision, "过期确认和取消不能推进修订");
    assert_eq!(host.error, old_error, "过期动作不能清除已有错误");
    Ok(())
}
