//! 记录工坊试玩的控制台状态和提交轨迹。

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use historia_core::{Event, Id, TraceStep};
use historia_luau::Scenario;

use crate::navigation::{Page, WorkshopOpenRequest};

use super::{Action, Host, Launch, UiLocale, View};

#[cfg(test)]
mod tests;

#[derive(Default)]
pub(super) struct PreviewConsole {
    pub(super) active: bool,
    pub(super) console_open: bool,
    trace: VecDeque<TraceLine>,
    trace_changed: bool,
    trace_locale: Option<UiLocale>,
    serial: u64,
}

#[derive(Default)]
pub(super) struct TraceBatch {
    trace: VecDeque<TraceLine>,
}

enum TraceLine {
    Run {
        serial: u64,
        seed: u64,
    },
    Event {
        detail: String,
        host: bool,
        rolled_back: bool,
    },
    Detail(String),
    Failure(String),
}

const MAX_TRACE_CHARACTERS: usize = 1_024;
// 控制台额外保留首行的试玩序号和种子。
const TRACE_DETAILS: usize = 95;

fn truncate_trace(line: &mut String) {
    if let Some((end, _)) = line.char_indices().nth(MAX_TRACE_CHARACTERS) {
        line.truncate(end);
        line.push('…');
        line.shrink_to_fit();
    }
}

impl TraceLine {
    fn render(&self, locale: UiLocale) -> String {
        let rolled_back = || locale.label("回滚", "回復", "Rolled back");
        let mut line = match self {
            Self::Run { serial, seed } => {
                let label = locale.label("种子", "種子", "seed");
                format!("#{serial} · {label} {seed}")
            }
            Self::Event {
                detail,
                host,
                rolled_back: was_rolled_back,
            } => {
                let status = if *was_rolled_back {
                    rolled_back()
                } else {
                    locale.label("提交", "提交", "Committed")
                };
                if *host {
                    let host = locale.label("宿主", "宿主", "Host");
                    format!("{detail} · {host} · {status}")
                } else {
                    format!("{detail} · {status}")
                }
            }
            Self::Detail(detail) => detail.clone(),
            Self::Failure(detail) => format!("{} · {detail}", rolled_back()),
        };
        truncate_trace(&mut line);
        line
    }
}

impl TraceBatch {
    pub(super) fn record(&mut self, trace: &[TraceStep], error: Option<String>) {
        for step in trace {
            let (event, minute, source, choice) = match &step.event {
                Event::ScheduledEvent {
                    event,
                    minute,
                    source,
                } => (event, minute, source, None),
                Event::ChoiceMade {
                    event,
                    minute,
                    source,
                    choice,
                    option,
                } => (event, minute, source, Some((choice, option))),
            };
            let source = source.as_ref().map_or("–", Id::as_str);
            self.push(TraceLine::Event {
                detail: format!("{} · {event} ← {source}", minute.0),
                host: step.host,
                rolled_back: error.is_some(),
            });
            if let Some((choice, option)) = choice {
                self.push(TraceLine::Detail(format!("  {choice} → {option}")));
            }
            if let Some(commands) = &step.commands {
                for (index, command) in commands.iter().enumerate() {
                    self.push(TraceLine::Detail(format!("  {} {command:?}", index + 1)));
                }
            }
        }
        if let Some(error) = error {
            self.push(TraceLine::Failure(error));
        }
    }

    fn push(&mut self, mut line: TraceLine) {
        truncate_trace_line(&mut line);
        if self.trace.len() == TRACE_DETAILS {
            self.trace.pop_front();
        }
        self.trace.push_back(line);
    }
}

fn truncate_trace_line(line: &mut TraceLine) {
    match line {
        TraceLine::Event { detail, .. }
        | TraceLine::Detail(detail)
        | TraceLine::Failure(detail) => truncate_trace(detail),
        TraceLine::Run { .. } => {}
    }
}

impl PreviewConsole {
    pub(super) fn leave(&mut self) -> Page {
        if std::mem::take(&mut self.active) {
            self.trace_changed = true;
            Page::Workshop
        } else {
            Page::Menu
        }
    }

    pub(super) fn start_run(&mut self, seed: u64) {
        self.serial = self.serial.wrapping_add(1);
        self.trace.clear();
        self.trace.push_back(TraceLine::Run {
            serial: self.serial,
            seed,
        });
        self.trace_changed = true;
    }

    fn take_trace_update(&mut self, locale: UiLocale) -> Option<Vec<String>> {
        let locale_changed = self.trace_locale.replace(locale) != Some(locale);
        (std::mem::take(&mut self.trace_changed) || (locale_changed && self.active))
            .then(|| self.trace.iter().map(|line| line.render(locale)).collect())
    }

    pub(super) fn append(&mut self, batch: TraceBatch) {
        if !batch.trace.is_empty() {
            let count = (self.trace.len() + batch.trace.len()).saturating_sub(TRACE_DETAILS + 1);
            if count != 0 {
                self.trace.drain(1..1 + count);
            }
            self.trace.extend(batch.trace);
            self.trace_changed = true;
        }
    }

    pub(super) fn append_controls(&self, view: &mut View, ui_locale: UiLocale) {
        if self.active {
            view.controls.push((
                ui_locale.label("调试控制台", "除錯主控台", "Debug console"),
                Action::ToggleConsole,
            ));
            if self.console_open {
                view.lines
                    .extend(self.trace.iter().map(|line| line.render(ui_locale)));
            }
        }
    }
}

impl Host {
    pub(super) fn request_workshop(
        &mut self,
        path: Option<PathBuf>,
        scene: Option<Id>,
        copy: bool,
    ) {
        self.pending_workshop_open = Some(WorkshopOpenRequest {
            catalog: self.source.workshop_catalog(),
            official_catalog: self.source.official_catalog().map(Path::to_path_buf),
            open: path,
            scene,
            copy,
            fresh: true,
        });
    }

    pub(crate) fn take_workshop_open(&mut self) -> Option<WorkshopOpenRequest> {
        self.pending_workshop_open.take()
    }

    pub(crate) fn preview_prepared(
        &mut self,
        scenario: Arc<Scenario>,
        console_open: bool,
    ) -> Result<Page, String> {
        if self.pending.is_some() {
            return Err(self.ui_locale().busy_loading_error());
        }
        let page = self.start_session(move || Ok(Launch::Preview(scenario)))?;
        self.preview.console_open = console_open;
        self.preview.active = true;
        self.revision = self.revision.wrapping_add(1);
        Ok(page)
    }

    pub(crate) fn preview_console_open(&self) -> Option<bool> {
        self.preview.active.then_some(self.preview.console_open)
    }

    pub(crate) fn take_preview_trace_update(&mut self) -> Option<Vec<String>> {
        self.preview.take_trace_update(self.ui_locale())
    }

    pub(crate) fn take_workshop_diagnostic(&mut self) -> Option<String> {
        self.error.take()
    }

    pub(crate) fn can_rescan(&self) -> bool {
        self.pending.is_none()
    }
}
