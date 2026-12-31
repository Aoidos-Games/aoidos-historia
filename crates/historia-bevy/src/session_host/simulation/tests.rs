use std::error::Error;
use std::time::{Duration, Instant};

use super::*;
use crate::navigation::Page;
use crate::session_host::tests::{catalog, fixture_host, wait_for_host};
use crate::session_host::{Host, Operation};
use crate::storage::{RecoveryMode, Slot, Storage};
use yuki_platform::staging::Staging;

#[test]
fn disconnected_worker_freezes_its_view_and_still_allows_exit() -> Result<(), Box<dyn Error>> {
    let mut host = fixture_host("en");
    let root = catalog().join("verification");
    assert_eq!(host.begin(Some(root), None), Some(Page::Loading));
    wait_for_host(&mut host, Page::InSession)?;
    let active = host.active.as_mut().ok_or("缺少运行中的会话")?;
    // 关闭工作线程的输入，让它正常退出，同时保留主线程这一侧的入口和最后投影。
    let (sender, receiver) = mpsc::sync_channel(1);
    drop(receiver);
    active.simulation.requests = sender;
    let source = active.simulation.checkpoint_source();
    assert!(matches!(source.request(), Err(Disconnected)));
    let deadline = Instant::now() + Duration::from_secs(10);
    while host.error.is_none() {
        host.poll_simulation();
        if Instant::now() >= deadline {
            return Err("没有收到模拟线程关闭通知".into());
        }
        std::thread::yield_now();
    }
    assert_eq!(host.visible_minute(), Some(Minute(0)));
    let view = host.view(Page::InSession);
    assert_eq!(
        view.error,
        Some(host.ui_locale().simulation_stopped_error())
    );
    assert!(
        view.actions
            .iter()
            .all(|(_, action)| matches!(action, Action::Exit))
    );
    host.handle(&Action::Language("zh-Hant"), Page::InSession);
    assert_eq!(
        host.view(Page::InSession).error,
        Some(host.ui_locale().simulation_stopped_error())
    );
    assert_eq!(
        host.handle(&Action::Exit, Page::InSession),
        Some(Page::Loading)
    );
    wait_for_host(&mut host, Page::Menu)?;
    assert!(host.active.is_none());
    Ok(())
}

fn saving_host(directory: &std::path::Path) -> Result<Host, Box<dyn Error>> {
    let mut host = fixture_host("en");
    host.set_save_directory(directory.to_owned());
    assert_eq!(host.begin(None, None), Some(Page::Loading));
    wait_for_host(&mut host, Page::Menu)?;
    let root = catalog().join("verification");
    assert_eq!(host.begin(Some(root), None), Some(Page::Loading));
    wait_for_host(&mut host, Page::InSession)?;
    host.handle(&Action::InspectSave(Slot::One), Page::InSession);
    assert!(matches!(host.operation, Operation::Inspecting(_)));
    Ok(host)
}

fn disconnect_replies(host: &mut Host) -> Result<(), Box<dyn Error>> {
    // 只断开模拟结果，独立控制存档回执与断线通知的先后顺序。
    let simulation = &mut host.active.as_mut().ok_or("缺少会话")?.simulation;
    let (sender, receiver) = mpsc::sync_channel(1);
    drop(sender);
    simulation.replies = receiver;
    Ok(())
}

#[test]
fn disconnect_drops_a_prompt_and_never_reopens_it_after_inspection() -> Result<(), Box<dyn Error>> {
    for inspection_finished in [false, true] {
        let directory = Staging::create(&std::env::temp_dir(), "historia-disconnect-inspect")?;
        let mut host = saving_host(directory.path())?;
        if inspection_finished {
            wait_for_host(&mut host, Page::InSession)?;
            assert!(matches!(host.operation, Operation::Confirming(_)));
        }
        disconnect_replies(&mut host)?;
        if inspection_finished {
            assert_eq!(host.finish_pending(), None);
        } else {
            wait_for_host(&mut host, Page::InSession)?;
        }
        assert!(host.operation.idle());
        let revision = host.revision();
        host.handle(&Action::ConfirmSave, Page::InSession);
        assert_eq!(host.revision(), revision);
        let view = host.view(Page::InSession);
        assert_eq!(
            view.error,
            Some(host.ui_locale().simulation_stopped_error())
        );
        assert!(matches!(view.actions.as_slice(), [(_, Action::Exit)]));
        assert!(!directory.path().join("slot-1.sqlite3").exists());
    }
    Ok(())
}

#[test]
fn confirm_before_observing_disconnect_cannot_write_without_a_checkpoint()
-> Result<(), Box<dyn Error>> {
    let directory = Staging::create(&std::env::temp_dir(), "historia-confirm-disconnect")?;
    let mut host = saving_host(directory.path())?;
    wait_for_host(&mut host, Page::InSession)?;
    disconnect_replies(&mut host)?;
    let (sender, receiver) = mpsc::sync_channel(1);
    drop(receiver);
    host.active.as_mut().ok_or("缺少会话")?.simulation.requests = sender;

    // 同帧先处理确认，随后轮询才看到模拟断开。后台无法取得检查点。
    host.handle(&Action::ConfirmSave, Page::InSession);
    assert!(matches!(host.operation, Operation::Writing(_)));
    wait_for_host(&mut host, Page::InSession)?;
    assert!(host.operation.idle());
    assert_eq!(
        host.error,
        Some(host.ui_locale().simulation_stopped_error())
    );
    assert!(host.save.notice.is_none());
    assert!(!directory.path().join("slot-1.sqlite3").exists());
    Ok(())
}

#[test]
fn disconnect_keeps_the_save_receiver_and_reports_a_late_write_error() -> Result<(), Box<dyn Error>>
{
    let directory = Staging::create(&std::env::temp_dir(), "historia-disconnect-save")?;
    let mut host = saving_host(directory.path())?;
    wait_for_host(&mut host, Page::InSession)?;
    let (sender, receiver) = mpsc::sync_channel(1);
    host.operation = Operation::Writing(receiver);
    disconnect_replies(&mut host)?;
    assert_eq!(host.finish_pending(), None);
    assert!(matches!(host.operation, Operation::Writing(_)));
    assert_eq!(host.handle(&Action::Exit, Page::InSession), None);
    sender.send(Err("write failed".to_owned()))?;
    wait_for_host(&mut host, Page::InSession)?;
    assert!(host.operation.idle());
    let view = host.view(Page::InSession);
    assert_eq!(
        view.error,
        Some(host.ui_locale().simulation_stopped_error())
    );
    assert!(view.lines.iter().any(|line| line == "write failed"));
    assert!(matches!(view.actions.as_slice(), [(_, Action::Exit)]));
    Ok(())
}

#[test]
fn disconnect_does_not_hide_a_committed_archive_or_its_slot() -> Result<(), Box<dyn Error>> {
    let directory = Staging::create(&std::env::temp_dir(), "historia-disconnect-archive")?;
    let original = b"broken slot";
    std::fs::write(directory.path().join("slot-1.sqlite3"), original)?;
    let mut host = saving_host(directory.path())?;
    wait_for_host(&mut host, Page::InSession)?;
    let checkpoint = host.test_checkpoint()?;
    host.handle(
        &Action::SelectRecovery(RecoveryMode::Archive),
        Page::InSession,
    );

    // 保留已提交的检查点，等宿主观察到断线后才送达。真正的归档和写盘仍由存档任务执行。
    let (sender, requests) = mpsc::sync_channel(1);
    host.active.as_mut().ok_or("缺少会话")?.simulation.requests = sender;
    disconnect_replies(&mut host)?;
    host.handle(&Action::ConfirmSave, Page::InSession);
    let Request::Checkpoint(reply) = requests.recv_timeout(Duration::from_secs(10))? else {
        return Err("确认保存没有请求检查点".into());
    };
    assert_eq!(host.finish_pending(), None);
    assert!(matches!(host.operation, Operation::Writing(_)));
    assert!(
        host.active
            .as_ref()
            .ok_or("缺少会话")?
            .simulation
            .disconnected()
    );
    reply.send(checkpoint.clone())?;
    wait_for_host(&mut host, Page::InSession)?;

    let notice = host.save.notice.as_ref().ok_or("缺少保存回执")?;
    assert_eq!(notice.slot, Slot::One);
    let archive = notice.archive.as_ref().ok_or("缺少归档路径")?;
    assert_eq!(std::fs::read(archive)?, original);
    let saved = Storage::new(directory.path().to_owned())
        .load(Slot::One)?
        .ok_or("没有读回存档")?;
    assert_eq!(saved.checkpoint, checkpoint);
    let active = host.active.as_ref().ok_or("缺少会话")?;
    assert_eq!(active.session_id.as_ref(), Some(&saved.summary.session_id));
    let cached = host
        .save
        .slots
        .iter()
        .find(|(slot, _)| *slot == Slot::One)
        .ok_or("缺少菜单槽位")?;
    assert_eq!(cached.1.as_ref().ok(), Some(&Some(saved.summary)));
    let view = host.view(Page::InSession);
    assert_eq!(
        view.error,
        Some(host.ui_locale().simulation_stopped_error())
    );
    assert!(view.lines.iter().any(|line| line == "Saved to slot 1"));
    assert!(
        view.lines
            .iter()
            .any(|line| line.ends_with(&*archive.display().to_string()))
    );
    Ok(())
}

#[test]
fn dropping_an_unclaimed_view_releases_the_waiting_worker() -> Result<(), Box<dyn Error>> {
    let root = catalog().join("verification");
    let scenario = historia_luau::load(&root)?;
    let (published, pending) = mpsc::sync_channel(1);
    let (signal, started) = mpsc::sync_channel(1);
    let (exited, finished) = mpsc::sync_channel(1);
    let thread = std::thread::spawn(move || {
        let worker = Worker::new(
            &scenario,
            Initial::Fresh(7),
            crate::session_host::UiLocale::English,
        )?;
        worker.serve(|simulation| published.send(simulation).is_ok() && signal.send(()).is_ok());
        let _ = exited.send(());
        Ok::<_, String>(())
    });
    // 装配已经结束，宿主在接收首帧前关闭。此时请求端还留在启动通道内。
    started.recv_timeout(Duration::from_secs(10))?;
    drop(pending);
    finished.recv_timeout(Duration::from_secs(10))?;
    thread.join().map_err(|_| "模拟线程退出异常")??;
    Ok(())
}
