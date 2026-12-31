//! 将宿主与会话状态投影为界面只读视图。

use historia_core::{Minute, Phase};
use historia_luau::{choice_key, option_key};

use crate::navigation::Page;
use crate::session_clock::RATES;
use crate::storage::{RecoveryMode, SaveSummary, SaveTarget, Slot};

use super::{Action, Active, HISTORY_PAGE_SIZE, Host, Operation, SaveConfirmation, UiLocale, View};

fn save_caption(summary: &SaveSummary) -> String {
    let identity = &summary.identity;
    format!(
        "{} / {} · {}",
        identity.id, identity.scene, identity.version
    )
}

impl Host {
    pub fn view(&self, page: Page) -> View {
        let ui_locale = self.ui_locale();
        let mut view = View {
            title: ui_locale.label("往事录", "往事錄", "Aoidos Historia"),
            lines: Vec::new(),
            actions: Vec::new(),
            controls: Vec::new(),
            error: self.error.clone(),
            scene: None,
            fast_forward: None,
            clock: None,
        };
        match page {
            Page::Menu => self.populate_menu(&mut view, ui_locale),
            Page::Loading => populate_loading(
                &mut view,
                ui_locale,
                matches!(&self.operation, Operation::Loading(_)),
            ),
            Page::InSession => self.populate_in_session(&mut view, ui_locale),
            #[cfg(feature = "workshop")]
            Page::Workshop => {}
        }
        view
    }

    fn populate_menu(&self, view: &mut View, ui_locale: UiLocale) {
        if matches!(&self.operation, Operation::Discarding(_)) {
            view.error = None;
            view.lines.push(ui_locale.busy_loading_error());
            return;
        }
        view.lines.push(ui_locale.label(
            "选择官方剧本或模组。",
            "選擇官方劇本或模組。",
            "Choose an official scenario or a mod.",
        ));
        view.lines.extend(
            self.catalog
                .diagnostics
                .iter()
                .map(|error| error.render(ui_locale)),
        );
        #[cfg(feature = "workshop")]
        view.actions.push((
            ui_locale.label("模组工坊", "模組工坊", "Mod workshop"),
            Action::Edit {
                root: None,
                scene: None,
                copy: false,
            },
        ));
        for entry in &self.catalog.entries {
            let official = self.source.is_official(&entry.summary.root);
            let title = entry
                .verified
                .as_ref()
                .and_then(|scenario| scenario.text(&self.language, &scenario.title_key))
                .or_else(|| entry.summary.title(&self.language))
                .unwrap_or(entry.summary.id.as_str());
            let source = if official {
                ui_locale.label("官方剧本", "官方劇本", "Official scenario")
            } else {
                ui_locale.label("模组", "模組", "Mod")
            };
            view.actions.push((
                format!("{title} · {} · {source}", entry.summary.version),
                Action::Open {
                    root: entry.summary.root.clone(),
                    scene: Some(entry.summary.scene_id.clone()),
                },
            ));
            #[cfg(feature = "workshop")]
            {
                let label = if official {
                    ui_locale.label(
                        "从剧本创建模组",
                        "從劇本建立模組",
                        "Create a mod from scenario",
                    )
                } else {
                    ui_locale.label("编辑模组", "編輯模組", "Edit mod")
                };
                view.actions.push((
                    format!("{label} · {title} · {}", entry.summary.version),
                    Action::Edit {
                        root: Some(entry.summary.root.clone()),
                        scene: Some(entry.summary.scene_id.clone()),
                        copy: official,
                    },
                ));
            }
        }
        view.actions.push((
            ui_locale.label("重新扫描", "重新掃描", "Rescan"),
            Action::Rescan,
        ));
        if self.save.storage.is_some() {
            for slot in Slot::ALL {
                let slot_label = format!(
                    "{} {}",
                    ui_locale.label("槽位", "欄位", "Slot"),
                    slot.number()
                );
                let status = self
                    .save
                    .slots
                    .iter()
                    .find(|(scanned_slot, _)| *scanned_slot == slot)
                    .map(|(_, result)| match result {
                        Ok(None) => ui_locale.label("空", "空", "Empty"),
                        Ok(Some(summary)) => format!(
                            "{} · {}",
                            ui_locale.label("可用", "可用", "Available"),
                            save_caption(summary)
                        ),
                        Err(error) => ui_locale.storage_guidance(error),
                    })
                    .unwrap_or_else(|| ui_locale.label("尚未扫描", "尚未掃描", "Not scanned"));
                view.lines.push(format!("{slot_label} · {status}"));
                view.controls.push((
                    format!(
                        "{} {}",
                        ui_locale.label("读取槽位", "讀取欄位", "Load slot"),
                        slot.number()
                    ),
                    Action::LoadSlot(slot),
                ));
            }
        }
    }

    fn populate_in_session(&self, view: &mut View, ui_locale: UiLocale) {
        if let Some(active) = &self.active {
            let session = active.simulation.view();
            let disconnected = active.simulation.disconnected();
            let available = active.simulation.available() && self.operation.idle();
            view.title = self.resolve_message(active, &active.scenario.title_key);
            if !active.scenario.scene.objects.is_empty() {
                view.scene = Some(active.scenario.scene.clone());
            }
            if disconnected {
                let stopped = ui_locale.simulation_stopped_error();
                if let Some(error) = view.error.take()
                    && error != stopped
                {
                    view.lines.push(error);
                }
                view.error = Some(stopped);
            } else {
                view.clock = Some((session.minute, format_minute(ui_locale, session.minute)));
            }
            self.append_timeline(view, active, session, available, ui_locale);
            self.append_phase_controls(view, active, session, available, ui_locale);
            if let Some(notice) = &self.save.notice {
                let label = ui_locale.label("已保存到槽位", "已儲存至欄位", "Saved to slot");
                view.lines.push(format!("{label} {}", notice.slot.number()));
                if let Some(path) = &notice.archive {
                    view.lines.push(format!(
                        "{} · {}",
                        ui_locale.label(
                            "原存档已归档至",
                            "原存檔已封存至",
                            "Previous save archived to"
                        ),
                        path.display()
                    ));
                }
            }
            match &self.operation {
                Operation::Idle => {
                    self.append_runtime_controls(view, session, available, disconnected, ui_locale)
                }
                Operation::Inspecting(_) => view.lines.push(ui_locale.label(
                    "正在检查存档…",
                    "正在檢查存檔…",
                    "Inspecting save slot…",
                )),
                Operation::Writing(_) => view.lines.push(ui_locale.label(
                    "正在写入存档…",
                    "正在寫入存檔…",
                    "Writing save…",
                )),
                Operation::Confirming(confirmation) => {
                    Self::append_confirmation(view, confirmation, ui_locale)
                }
                Operation::Loading(_) | Operation::Discarding(_) => {}
            }
        }
        if !self.operation.idle() {
            return;
        }
        let label = ("返回内容列表", "返回內容列表", "Back to content list");
        #[cfg(feature = "workshop")]
        let label = if self.is_preview() {
            ("回到工坊", "返回工坊", "Back to workshop")
        } else {
            label
        };
        view.actions
            .push((ui_locale.label(label.0, label.1, label.2), Action::Exit));
    }

    fn resolve_message(&self, active: &Active, key: &str) -> String {
        if let Some(message) = active.scenario.text(&self.language, key) {
            return message.to_owned();
        }
        if self
            .unresolved_keys
            .borrow_mut()
            .insert((active.scenario.id.clone(), key.to_owned()))
        {
            tracing::warn!(scenario = %active.scenario.id, key, "unresolved scenario message key");
        }
        key.to_owned()
    }

    fn append_timeline(
        &self,
        view: &mut View,
        active: &Active,
        session: &super::simulation::Projection,
        available: bool,
        ui_locale: UiLocale,
    ) {
        let ended = matches!(session.phase, Phase::Ended { .. });
        view.lines.extend(session.timeline.iter().map(|moment| {
            format!(
                "{} · {}",
                format_minute(ui_locale, moment.minute),
                self.resolve_message(active, &moment.key)
            )
        }));
        if ended && available {
            let skip = session.page.saturating_mul(HISTORY_PAGE_SIZE);
            if session.page > 0 {
                view.controls.push((
                    ui_locale.label("较新记录", "較新紀錄", "Newer entries"),
                    Action::NewerHistory,
                ));
            }
            if session.total > skip.saturating_add(HISTORY_PAGE_SIZE) {
                view.controls.push((
                    ui_locale.label("较早记录", "較早紀錄", "Older entries"),
                    Action::OlderHistory,
                ));
            }
        }
    }

    fn append_phase_controls(
        &self,
        view: &mut View,
        active: &Active,
        session: &super::simulation::Projection,
        available: bool,
        ui_locale: UiLocale,
    ) {
        match &session.phase {
            Phase::Running => {
                if available && let Some(minute) = session.next_event {
                    view.actions.push((
                        ui_locale.label(
                            "推进到下一时间节点",
                            "推進到下一時間節點",
                            "Advance to next story point",
                        ),
                        Action::Advance(minute),
                    ));
                }
            }
            Phase::AwaitingChoice {
                instance,
                choice,
                options,
            } => {
                view.lines
                    .push(self.resolve_message(active, &choice_key(choice)));
                if available {
                    view.actions.extend(options.iter().map(|option| {
                        (
                            self.resolve_message(active, &option_key(option)),
                            Action::Choose(*instance, option.clone()),
                        )
                    }));
                }
            }
            Phase::Ended { key } => {
                view.lines.push(self.resolve_message(active, key));
            }
        }
    }

    fn append_confirmation(view: &mut View, confirmation: &SaveConfirmation, ui_locale: UiLocale) {
        match &confirmation.target {
            SaveTarget::Recovery(recovery) => {
                view.lines.push(ui_locale.storage_message(&recovery.reason));
                match confirmation.mode() {
                    None => {
                        view.lines.push(ui_locale.label(
                            "请选择如何处理原存档。",
                            "請選擇如何處理原存檔。",
                            "Choose how to handle the existing save.",
                        ));
                        view.actions.push((
                            ui_locale.label("归档并新建", "封存並新建", "Archive and create"),
                            Action::SelectRecovery(RecoveryMode::Archive),
                        ));
                        view.actions.push((
                            ui_locale.label("直接覆盖", "直接覆寫", "Overwrite directly"),
                            Action::SelectRecovery(RecoveryMode::Replace),
                        ));
                    }
                    Some(RecoveryMode::Archive) => {
                        view.lines.push(ui_locale.label(
                            "确认先归档原存档，再在此槽位创建新存档？",
                            "確認先封存原存檔，再於此欄位建立新存檔？",
                            "Archive the existing save and create a new one in this slot?",
                        ));
                        view.actions.push((
                            ui_locale.label(
                                "确认归档并新建",
                                "確認封存並新建",
                                "Confirm archive and create",
                            ),
                            Action::ConfirmSave,
                        ));
                    }
                    Some(RecoveryMode::Replace) => {
                        view.lines.push(ui_locale.label(
                            "确认直接覆盖原存档？原文件将无法保留。",
                            "確認直接覆寫原存檔？原檔案將無法保留。",
                            "Overwrite the existing save directly? The original file cannot be preserved.",
                        ));
                        view.actions.push((
                            ui_locale.label(
                                "确认直接覆盖",
                                "確認直接覆寫",
                                "Confirm direct overwrite",
                            ),
                            Action::ConfirmSave,
                        ));
                    }
                }
            }
            SaveTarget::Ordinary {
                previous: Some(previous),
                ..
            } => view.actions.push((
                format!(
                    "{} {} · {}",
                    ui_locale.label("确认覆盖槽位", "確認覆寫欄位", "Overwrite slot"),
                    confirmation.slot.number(),
                    save_caption(previous)
                ),
                Action::ConfirmSave,
            )),
            SaveTarget::Ordinary { previous: None, .. } => view.actions.push((
                format!(
                    "{} {}",
                    ui_locale.label("确认保存到槽位", "確認儲存至欄位", "Confirm save to slot"),
                    confirmation.slot.number()
                ),
                Action::ConfirmSave,
            )),
        }
        view.actions.push((
            ui_locale.label("取消", "取消", "Cancel"),
            Action::CancelSave,
        ));
    }

    fn append_runtime_controls(
        &self,
        view: &mut View,
        session: &super::simulation::Projection,
        available: bool,
        disconnected: bool,
        ui_locale: UiLocale,
    ) {
        if session.phase == Phase::Running && !disconnected {
            let toggle = if self.clock.paused() {
                ui_locale.label("继续时间", "繼續時間", "Resume time")
            } else {
                ui_locale.label("暂停时间", "暫停時間", "Pause time")
            };
            view.controls.push((toggle, Action::TogglePause));
            view.controls.extend(RATES.into_iter().map(|rate| {
                let selected = if self.clock.rate() == rate {
                    "● "
                } else {
                    ""
                };
                (format!("{selected}{rate}×"), Action::Rate(rate))
            }));
            if available && self.clock.paused() {
                view.fast_forward = Some((
                    ui_locale.label("模拟分钟", "模擬分鐘", "Simulation minute"),
                    ui_locale.label("快进", "快轉", "Fast-forward"),
                ));
            }
        }
        view.controls.extend(
            [
                ("简体中文", "zh-Hans"),
                ("繁體中文", "zh-Hant"),
                ("English", "en"),
            ]
            .map(|(label, language)| (label.to_owned(), Action::Language(language))),
        );
        if available && !self.is_preview() && self.save.storage.is_some() {
            view.controls.extend(Slot::ALL.map(|slot| {
                (
                    format!(
                        "{} {}",
                        ui_locale.label("存到槽位", "儲存至欄位", "Save to slot"),
                        slot.number()
                    ),
                    Action::InspectSave(slot),
                )
            }));
        }
        #[cfg(feature = "workshop")]
        self.preview.append_controls(view, ui_locale);
    }
}

fn populate_loading(view: &mut View, ui_locale: UiLocale, loading: bool) {
    view.lines
        .push(ui_locale.label("正在加载内容…", "正在載入內容…", "Loading content…"));
    if loading {
        view.actions
            .push((ui_locale.label("取消", "取消", "Cancel"), Action::Cancel));
    }
}

pub(super) fn format_minute(locale: UiLocale, minute: Minute) -> String {
    let day = locale.label("日序", "日序", "Day");
    let minutes = minute.0;
    format!(
        "{day} {} · {:02}:{:02}",
        minutes / 1_440 + 1,
        minutes % 1_440 / 60,
        minutes % 60
    )
}
