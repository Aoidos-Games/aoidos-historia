use std::error::Error;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use super::*;
use crate::navigation::Page;
use crate::scenario_source::LocalScenarios;
use crate::session_host::{Host, tests::wait_for_host};

#[test]
fn disconnected_worker_freezes_its_view_and_still_allows_exit() -> Result<(), Box<dyn Error>> {
    let mut host = Host::new(LocalScenarios::new(None), "en".to_owned(), false);
    let root = PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../scenarios/verification"
    ));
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

#[test]
fn dropping_an_unclaimed_view_releases_the_waiting_worker() -> Result<(), Box<dyn Error>> {
    let root = PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../scenarios/verification"
    ));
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
