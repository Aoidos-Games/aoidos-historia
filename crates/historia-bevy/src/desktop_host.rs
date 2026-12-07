//! 将窗口事件、页面切换和工坊资源接入会话宿主。

use std::path::PathBuf;

use bevy::prelude::*;
use bevy::state::state::FreelyMutableState;
use bevy::window::{AppLifecycle, PrimaryWindow, WindowFocused};

#[cfg(feature = "workshop")]
use crate::handoff::{PreviewStatus, WorkshopCommand, WorkshopFeedback, WorkshopOpen};
use crate::navigation::Page;
use crate::session_clock::ForegroundClock;
#[cfg(feature = "workshop")]
use crate::session_host::Action;
use crate::session_host::Host;

// 桌面适配层为同一套页面值注册 Bevy 状态转换。
impl States for Page {}
impl FreelyMutableState for Page {}

#[derive(Resource)]
pub(super) struct StartupScenario {
    pub path: Option<PathBuf>,
    pub scene: Option<historia_core::Id>,
}

#[cfg(all(test, feature = "workshop"))]
mod tests;

pub(super) fn begin(
    mut host: NonSendMut<Host>,
    mut selection: ResMut<StartupScenario>,
    mut next: ResMut<NextState<Page>>,
) {
    if let Some(page) = host.begin(selection.path.take(), selection.scene.take()) {
        next.set(page);
    }
}

#[cfg(feature = "workshop")]
pub(super) fn editor_updates(
    mut host: NonSendMut<Host>,
    mut open_workshop: ResMut<WorkshopOpen>,
    mut command: ResMut<WorkshopCommand>,
    mut preview_status: ResMut<PreviewStatus>,
    mut feedback: ResMut<WorkshopFeedback>,
    page: Res<State<Page>>,
    mut next: ResMut<NextState<Page>>,
) {
    if let Some(request) = host.take_workshop_open() {
        *open_workshop = WorkshopOpen(request);
        feedback.clear_diagnostic();
    }
    match *page.get() {
        Page::Workshop => {
            if let Some(scenario) = command.prepared_preview.take() {
                match host.preview_prepared(scenario, feedback.console_open()) {
                    Ok(page) => {
                        next.set(page);
                        feedback.clear_diagnostic();
                    }
                    Err(error) => feedback.set_diagnostic(error),
                }
            }
        }
        Page::InSession => {
            if let Some(open) = host.preview_console_open() {
                feedback.set_console_open(open);
            }
        }
        Page::Menu
            if command.rescan && host.can_rescan() && matches!(*next, NextState::Unchanged) =>
        {
            command.rescan = false;
            if let Some(page) = host.handle(&Action::Rescan, Page::Menu) {
                next.set(page);
            }
        }
        _ => {}
    }
    if let Some(lines) = host.take_preview_trace_update() {
        preview_status.trace_lines = lines;
    }
    preview_status.active = host.preview_console_open().is_some();
}

pub(super) fn tick(
    mut host: NonSendMut<Host>,
    page: Res<State<Page>>,
    time: Res<Time<Real>>,
    windows: Query<(Entity, &Window), With<PrimaryWindow>>,
    mut focused_events: MessageReader<WindowFocused>,
    mut lifecycle: MessageReader<AppLifecycle>,
    mut foreground: Local<ForegroundClock>,
) {
    let window = windows.single().ok();
    let focused = window.is_some_and(|(_, window)| window.focused);
    let mut changed = false;
    for event in focused_events.read() {
        changed |= window.is_some_and(|(id, _)| id == event.window);
    }
    let running = lifecycle
        .read()
        .last()
        .map(|event| *event == AppLifecycle::Running);
    let elapsed = foreground.sample(focused, changed, running, time.delta());
    if *page.get() == Page::InSession && !elapsed.is_zero() {
        host.advance_clock(elapsed);
    }
}

pub(super) fn sync_window_title(
    host: NonSend<Host>,
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
) {
    if let Ok(mut window) = windows.single_mut() {
        let title = host.ui_locale().window_title();
        if window.title != title {
            window.title = title.to_owned();
        }
    }
}

pub(super) fn poll(
    mut host: NonSendMut<Host>,
    #[cfg(feature = "workshop")] mut feedback: ResMut<WorkshopFeedback>,
    mut next: ResMut<NextState<Page>>,
) {
    if let Some(page) = host.finish_pending() {
        #[cfg(feature = "workshop")]
        if page == Page::Workshop {
            feedback.replace_diagnostic(host.take_workshop_diagnostic());
        }
        next.set(page);
    }
}

pub(super) fn smoke(
    host: NonSend<Host>,
    time: Res<Time>,
    mut visible_since: Local<Option<f64>>,
    mut exit: MessageWriter<AppExit>,
) {
    match host.smoke_status() {
        Some(Err(error)) => {
            tracing::error!(error, "Desktop smoke session failed");
            exit.write(AppExit::error());
        }
        Some(Ok(session)) => {
            let start = visible_since.get_or_insert(time.elapsed_secs_f64());
            if time.elapsed_secs_f64() - *start >= 0.5 {
                println!(
                    "Desktop smoke: {}/{} minute {}, {} moments",
                    session.scenario, session.scene, session.minute.0, session.moments
                );
                exit.write(AppExit::Success);
            }
        }
        None => {}
    }
}
