//! 记录工坊试玩的控制台状态和提交轨迹。

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use historia_core::{Event, Id, Intent, TraceStep};
use historia_luau::Scenario;

use crate::navigation::{Page, WorkshopOpenRequest};

use super::{Action, Active, Host, UiLocale, View, prepare};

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

impl PreviewConsole {
    pub(super) fn leave(&mut self) -> Page {
        if std::mem::take(&mut self.active) {
            self.trace_changed = true;
            Page::Workshop
        } else {
            Page::Menu
        }
    }

    fn start_run(&mut self, seed: u64) {
        self.serial = self.serial.wrapping_add(1);
        self.trace.clear();
        self.push_trace(TraceLine::Run {
            serial: self.serial,
            seed,
        });
    }

    fn push_trace(&mut self, mut line: TraceLine) {
        match &mut line {
            TraceLine::Event { detail, .. }
            | TraceLine::Detail(detail)
            | TraceLine::Failure(detail) => {
                truncate_trace(detail);
            }
            TraceLine::Run { .. } => {}
        }
        const MAX_LINES: usize = 96;
        if self.trace.len() == MAX_LINES {
            // 第一行保存试玩序号和种子，回看时始终可用。
            let _ = self.trace.remove(1);
        }
        self.trace.push_back(line);
        self.trace_changed = true;
    }

    fn take_trace_update(&mut self, locale: UiLocale) -> Option<Vec<String>> {
        let locale_changed = self.trace_locale.replace(locale) != Some(locale);
        (std::mem::take(&mut self.trace_changed) || (locale_changed && self.active))
            .then(|| self.trace.iter().map(|line| line.render(locale)).collect())
    }

    fn record_trace(&mut self, trace: &[TraceStep], error: Option<String>) {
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
            self.push_trace(TraceLine::Event {
                detail: format!("{} · {event} ← {source}", minute.0),
                host: step.host,
                rolled_back: error.is_some(),
            });
            if let Some((choice, option)) = choice {
                self.push_trace(TraceLine::Detail(format!("  {choice} → {option}")));
            }
            if let Some(commands) = &step.commands {
                for (index, command) in commands.iter().enumerate() {
                    self.push_trace(TraceLine::Detail(format!("  {} {command:?}", index + 1)));
                }
            }
        }
        if let Some(error) = error {
            self.push_trace(TraceLine::Failure(error));
        }
    }

    pub(super) fn apply_intent(
        &mut self,
        active: &mut Active,
        intent: Intent,
        locale: UiLocale,
    ) -> Result<(), String> {
        let mut trace = Vec::new();
        let result = active
            .session
            .apply_traced(intent, &mut active.script, &mut trace);
        self.record_trace(&trace, result.as_ref().err().map(ToString::to_string));
        result.map_err(|error| {
            tracing::warn!(%error, scenario = %active.scenario.id, "preview session intent failed");
            locale.apply_error(&error)
        })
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
        self.preview.console_open = console_open;
        if self.pending.is_some() {
            return Err(self.ui_locale().busy_loading_error());
        }
        let seed = self.next_seed();
        self.active = Some(prepare(scenario, seed, self.ui_locale())?);
        self.started();
        self.preview.active = true;
        self.preview.start_run(seed);
        self.revision = self.revision.wrapping_add(1);
        Ok(Page::InSession)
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
