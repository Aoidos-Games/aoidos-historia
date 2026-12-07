//! 记录工坊试玩的控制台状态和提交轨迹。

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use historia_core::{Event, Id, Intent, TraceStep};
use historia_luau::Scenario;

use crate::navigation::{Page, WorkshopOpenRequest};

use super::{Action, Active, Host, UiLocale, View, prepare};

#[derive(Default)]
pub(super) struct PreviewConsole {
    pub(super) active: bool,
    pub(super) console_open: bool,
    pub(super) trace: VecDeque<String>,
    trace_changed: bool,
    serial: u64,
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
        self.push_trace(format!("#{} · seed {seed}", self.serial));
    }

    fn push_trace(&mut self, mut line: String) {
        const MAX_LINES: usize = 96;
        const MAX_CHARACTERS: usize = 1_024;
        if self.trace.len() == MAX_LINES {
            // 第一行保存试玩序号和种子，回看时始终可用。
            let _ = self.trace.remove(1);
        }
        if let Some((end, _)) = line.char_indices().nth(MAX_CHARACTERS) {
            line.truncate(end);
            line.push('…');
        }
        self.trace.push_back(line);
        self.trace_changed = true;
    }

    fn take_trace_update(&mut self) -> Option<Vec<String>> {
        std::mem::take(&mut self.trace_changed).then(|| self.trace.iter().cloned().collect())
    }

    fn record_trace(&mut self, locale: UiLocale, trace: &[TraceStep], error: Option<&str>) {
        let label = if error.is_none() {
            locale.label("提交", "提交", "Committed")
        } else {
            locale.label("回滚", "復原", "Rolled back")
        };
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
            self.push_trace(format!("{} · {event} ← {source} · {label}", minute.0));
            if let Some((choice, option)) = choice {
                self.push_trace(format!("  {choice} → {option}"));
            }
            if let Some(commands) = &step.commands {
                for (index, command) in commands.iter().enumerate() {
                    self.push_trace(format!("  {} {command:?}", index + 1));
                }
            }
        }
        if let Some(error) = error {
            self.push_trace(format!("{label} · {error}"));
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
            .apply_traced(intent, &mut active.script, &mut trace)
            .map_err(|error| error.to_string());
        self.record_trace(locale, &trace, result.as_ref().err().map(String::as_str));
        result
    }

    pub(super) fn append_controls(&self, view: &mut View, ui_locale: UiLocale) {
        if self.active {
            view.controls.push((
                ui_locale.label("调试控制台", "除錯主控台", "Debug console"),
                Action::ToggleConsole,
            ));
            if self.console_open {
                view.lines.extend(self.trace.iter().cloned());
            }
        }
    }
}

impl Host {
    pub(super) fn request_workshop(&mut self, path: Option<PathBuf>, copy: bool) {
        self.pending_workshop_open = Some(WorkshopOpenRequest {
            catalog: self.source.workshop_catalog(),
            official_catalog: self.source.official_catalog().map(Path::to_path_buf),
            open: path,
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
        self.active = Some(prepare(scenario, seed)?);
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
        self.preview.take_trace_update()
    }

    pub(crate) fn take_workshop_diagnostic(&mut self) -> Option<String> {
        self.error.take()
    }

    pub(crate) fn can_rescan(&self) -> bool {
        self.pending.is_none()
    }
}
