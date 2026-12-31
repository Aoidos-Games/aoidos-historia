//! 用受控结果通道覆盖输入与后台结果在同一帧抵达的情况。

use super::*;

#[test]
fn cancel_beats_an_already_queued_result_and_drains_before_retry() -> Result<(), Box<dyn Error>> {
    let mut host = fixture_host("en");
    let (sender, receiver) = mpsc::sync_channel(1);
    host.operation = Operation::Loading(receiver);
    let loaded = Loaded::Catalog {
        entries: Vec::new(),
        slots: vec![(Slot::One, Ok(None))],
        diagnostics: Vec::new(),
        refreshed: false,
        conflicts: BTreeSet::new(),
        retained: BTreeSet::new(),
    };
    sender.send(Ok(loaded))?;
    assert!(matches!(
        host.view(Page::Loading).actions.as_slice(),
        [(_, Action::Cancel)]
    ));
    assert_eq!(
        host.handle(&Action::Cancel, Page::Loading),
        Some(Page::Menu)
    );
    let revision = host.revision();
    assert!(matches!(host.operation, Operation::Discarding(_)));
    let menu = host.view(Page::Menu);
    assert_eq!(menu.lines, [host.ui_locale().busy_loading_error()]);
    assert!(menu.actions.is_empty());
    assert!(host.view(Page::Loading).actions.is_empty());
    assert_eq!(host.handle(&Action::Cancel, Page::Loading), None);
    assert_eq!(host.handle(&Action::Rescan, Page::Menu), None);
    assert_eq!(host.revision(), revision);

    assert_eq!(host.finish_pending(), None);
    assert!(host.operation.idle());
    assert!(host.save.slots.is_empty(), "不能发布被取消的目录结果");
    assert_ne!(host.revision(), revision, "下一帧必须恢复菜单按钮");
    assert!(
        host.view(Page::Menu)
            .actions
            .iter()
            .any(|(_, a)| matches!(a, Action::Rescan))
    );
    assert_eq!(
        host.handle(&Action::Rescan, Page::Menu),
        Some(Page::Loading)
    );
    wait_for_host(&mut host, Page::Menu)
}

#[test]
fn abandoned_receiver_never_clears_a_later_diagnostic() {
    let mut host = fixture_host("en");
    let (sender, receiver) = mpsc::sync_channel(1);
    host.operation = Operation::Loading(receiver);
    assert_eq!(
        host.handle(&Action::Cancel, Page::Loading),
        Some(Page::Menu)
    );
    host.error = Some("later error".to_owned());
    drop(sender);
    assert_eq!(host.finish_pending(), None);
    assert!(host.operation.idle());
    let revision = host.revision();
    assert_eq!(host.handle(&Action::Cancel, Page::Loading), None);
    assert_eq!(host.revision(), revision);
    assert_eq!(host.view(Page::Menu).error.as_deref(), Some("later error"));
}

fn disconnected<T>() -> mpsc::Receiver<T> {
    let (sender, receiver) = mpsc::sync_channel(1);
    drop(sender);
    receiver
}

#[test]
fn disconnected_load_returns_to_menu_without_publishing() {
    let mut host = fixture_host("en");
    host.operation = Operation::Loading(disconnected());
    assert_eq!(host.finish_pending(), Some(Page::Menu));
    assert!(host.operation.idle());
    assert!(host.active.is_none());
    assert_eq!(
        host.error.as_deref(),
        Some("The scenario loader stopped unexpectedly.")
    );
}

#[test]
fn disconnected_storage_tasks_report_the_operation_in_the_session_language()
-> Result<(), Box<dyn Error>> {
    let mut host = fixture_host("en");
    open_and_wait(&mut host, &catalog().join("verification"), "ferry")?;
    let checkpoint = host.test_checkpoint()?;
    for (language, inspecting, writing) in [
        (
            "zh-Hans",
            ("正在检查存档…", "存档检查任务意外退出"),
            ("正在写入存档…", "存档写入任务意外退出，请重新检查槽位"),
        ),
        (
            "zh-Hant",
            ("正在檢查存檔…", "存檔檢查工作意外結束"),
            ("正在寫入存檔…", "存檔寫入工作意外結束，請重新檢查欄位"),
        ),
        (
            "en",
            (
                "Inspecting save slot…",
                "The save inspection stopped unexpectedly.",
            ),
            (
                "Writing save…",
                "The save task stopped unexpectedly. Check the slot again.",
            ),
        ),
    ] {
        host.handle(&Action::Language(language), Page::InSession);
        for (operation, (progress, message)) in [
            (Operation::Inspecting(disconnected()), inspecting),
            (Operation::Writing(disconnected()), writing),
        ] {
            host.operation = operation;
            let view = host.view(Page::InSession);
            assert!(
                view.lines.iter().any(|line| line == progress),
                "缺少 {progress}"
            );
            assert!(view.controls.is_empty(), "{progress} 期间不能调速");
            assert!(view.actions.is_empty(), "{progress} 期间不能离开会话");
            assert!(view.fast_forward.is_none());
            assert_eq!(host.finish_pending(), Some(Page::InSession));
            assert!(host.operation.idle());
            let restored = host.view(Page::InSession);
            assert_eq!(restored.error.as_deref(), Some(message));
            assert!(
                restored
                    .actions
                    .iter()
                    .any(|(_, a)| matches!(a, Action::Exit))
            );
            assert_eq!(host.test_checkpoint()?, checkpoint);
        }
    }
    Ok(())
}
