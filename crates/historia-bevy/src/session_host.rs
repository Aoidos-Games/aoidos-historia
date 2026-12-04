//! 在主线程装配会话，在后台读取剧本目录，只发布当前请求的结果。

use std::cell::RefCell;
use std::collections::{BTreeSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bevy::prelude::*;
use bevy::window::{AppLifecycle, PrimaryWindow, WindowFocused};
use historia_core::{ChoiceInstance, Event, Id, Intent, Minute, Phase, Session, TraceStep};
use historia_luau::{Scenario, ScenarioSummary, Scene, Script, load, locale_preferences};

use crate::handoff::{PreviewStatus, WorkshopCommand, WorkshopFeedback};
use crate::navigation::{Page, WorkshopOpenRequest};
use crate::scenario_source::LocalScenarios;
use crate::session_clock::{ForegroundClock, SessionClock};
use crate::storage::{LoadedSave, SaveSummary, SessionId, Slot, Storage};

mod storage_flow;
mod view;
use storage_flow::SaveConfirmation;
use view::format_minute;

const HISTORY_PAGE_SIZE: usize = 24;

#[cfg(test)]
mod tests;

#[derive(Clone)]
pub(super) enum Action {
    Open(PathBuf),
    Rescan,
    Cancel,
    Exit,
    Advance(Minute),
    AdvanceTo(String),
    TogglePause,
    Rate(u16),
    Language(&'static str),
    ToggleConsole,
    OlderHistory,
    NewerHistory,
    InspectSave(Slot),
    ConfirmSave,
    CancelSave,
    LoadSlot(Slot),
    Choose(ChoiceInstance, Id),
    Edit(Option<PathBuf>, bool),
}

pub(super) struct View {
    pub title: String,
    pub lines: Vec<String>,
    pub actions: Vec<(String, Action)>,
    pub controls: Vec<(String, Action)>,
    pub error: Option<String>,
    pub scene: Option<Scene>,
    pub fast_forward: Option<(String, String)>,
    pub clock: Option<(Minute, String)>,
}

#[derive(Clone, Copy)]
pub(super) enum UiLocale {
    SimplifiedChinese,
    TraditionalChinese,
    English,
}

impl UiLocale {
    fn label(self, simplified: &str, traditional: &str, english: &str) -> String {
        match self {
            Self::SimplifiedChinese => simplified,
            Self::TraditionalChinese => traditional,
            Self::English => english,
        }
        .to_owned()
    }

    pub(super) fn for_language(language: &str) -> Self {
        locale_preferences(language)
            .and_then(|preferences| {
                preferences.iter().find_map(|locale| match locale.as_str() {
                    "zh-Hans" => Some(Self::SimplifiedChinese),
                    "zh-Hant" => Some(Self::TraditionalChinese),
                    "en" => Some(Self::English),
                    _ => None,
                })
            })
            .unwrap_or(Self::English)
    }

    pub(super) fn window_title(self) -> &'static str {
        match self {
            Self::SimplifiedChinese | Self::English => "Aoidos Historia · 往事录",
            Self::TraditionalChinese => "Aoidos Historia · 往事錄",
        }
    }

    pub(super) fn busy_loading_error(self) -> String {
        self.label(
            "上一次目录读取还在结束，请稍后重试。",
            "上一次目錄讀取仍在結束，請稍後重試。",
            "The previous background load is still finishing. Please try again shortly.",
        )
    }

    pub(super) fn no_pending_event_error(self) -> String {
        self.label("没有待处理事件", "沒有待處理事件", "No pending event.")
    }

    pub(super) fn scenario_loader_exited_error(self) -> String {
        self.label(
            "剧本加载任务意外退出",
            "劇本載入工作意外結束",
            "The scenario loader stopped unexpectedly.",
        )
    }

    pub(super) fn no_active_session_error(self) -> String {
        self.label("没有活动会话", "沒有進行中的會話", "No active session.")
    }

    pub(super) fn scenario_identity_changed_error(self, path: &Path) -> String {
        let display = path.display();
        match self {
            Self::SimplifiedChinese => format!("剧本身份已变更，请重新扫描 {display}"),
            Self::TraditionalChinese => format!("劇本身分已變更，請重新掃描 {display}"),
            Self::English => format!("Scenario identity changed; please rescan {display}"),
        }
    }

    pub(super) fn cannot_save_session_error(self) -> String {
        self.label(
            "当前无法保存会话",
            "目前無法儲存會話",
            "Cannot save the current session.",
        )
    }

    pub(super) fn no_pending_save_error(self) -> String {
        self.label(
            "没有待确认的存档",
            "沒有待確認的存檔",
            "No pending save confirmation.",
        )
    }

    pub(super) fn empty_save_slot_error(self, slot: Slot) -> String {
        let number = slot.number();
        match self {
            Self::SimplifiedChinese => format!("槽位 {number} 没有存档"),
            Self::TraditionalChinese => format!("欄位 {number} 沒有存檔"),
            Self::English => format!("Slot {number} has no save."),
        }
    }

    pub(super) fn missing_save_directory_error(self) -> String {
        self.label(
            "无法确定本机存档目录",
            "無法確定本機存檔目錄",
            "Could not determine the local save directory.",
        )
    }

    pub(super) fn missing_saved_scenario_error(self, id: &Id, version: &str) -> String {
        match self {
            Self::SimplifiedChinese => format!("缺少存档所需的剧本 {id} {version}"),
            Self::TraditionalChinese => format!("缺少存檔所需的劇本 {id} {version}"),
            Self::English => format!("Missing scenario {id} {version} required by this save."),
        }
    }

    pub(super) fn mismatched_saved_scenario_error(
        self,
        id: &Id,
        version: &str,
        path: &Path,
    ) -> String {
        let display = path.display();
        match self {
            Self::SimplifiedChinese => {
                format!("存档的剧本 {id} {version} 与 {display} 的内容不匹配")
            }
            Self::TraditionalChinese => {
                format!("存檔的劇本 {id} {version} 與 {display} 的內容不符")
            }
            Self::English => {
                format!("Saved scenario {id} {version} does not match the contents of {display}.")
            }
        }
    }
}

#[derive(Resource)]
pub(super) struct StartupScenario(pub Option<PathBuf>);

struct Entry {
    summary: ScenarioSummary,
    verified: Option<Arc<Scenario>>,
}

struct Active {
    scenario: Arc<Scenario>,
    script: Script,
    session: Session,
    session_id: Option<SessionId>,
    source_hint: Option<PathBuf>,
}

enum Loaded {
    Catalog {
        entries: Vec<Entry>,
        diagnostics: Vec<String>,
        refreshed: bool,
        conflicts: BTreeSet<(Id, String)>,
        retained: BTreeSet<PathBuf>,
    },
    Scenario {
        path: PathBuf,
        source_hint: Option<PathBuf>,
        candidate: Result<Arc<Scenario>, String>,
        previous: Option<Arc<Scenario>>,
    },
    Preview(Arc<Scenario>),
    Restored {
        scenario: Arc<Scenario>,
        saved: Box<LoadedSave>,
        source_hint: Option<PathBuf>,
    },
    SaveInspected(SaveConfirmation),
    Saved {
        slot: Slot,
        summary: SaveSummary,
    },
}

struct Pending {
    receiver: Receiver<Result<Loaded, String>>,
    canceled: bool,
}

#[derive(Default)]
struct CatalogState {
    entries: Vec<Entry>,
    diagnostics: Vec<String>,
}

impl CatalogState {
    fn is_empty(&self) -> bool {
        self.entries.is_empty() && self.diagnostics.is_empty()
    }

    fn find(&self, root: &Path) -> Option<&Entry> {
        self.entries.iter().find(|entry| entry.summary.root == root)
    }

    fn find_mut(&mut self, root: &Path) -> Option<&mut Entry> {
        self.entries
            .iter_mut()
            .find(|entry| entry.summary.root == root)
    }

    fn verified_roots(&self) -> Vec<PathBuf> {
        self.entries
            .iter()
            .filter(|entry| entry.verified.is_some())
            .map(|entry| entry.summary.root.clone())
            .collect()
    }
}

#[derive(Default)]
struct SaveState {
    storage: Option<Storage>,
    confirmation: Option<SaveConfirmation>,
    notice: Option<String>,
}

impl SaveState {
    fn new(smoke: bool) -> Self {
        Self {
            storage: (!smoke)
                .then(LocalScenarios::save_directory)
                .flatten()
                .map(Storage::new),
            confirmation: None,
            notice: None,
        }
    }

    fn clear_session(&mut self) {
        self.confirmation = None;
        self.notice = None;
    }
}

#[derive(Default)]
struct PreviewConsole {
    active: bool,
    console_open: bool,
    trace: VecDeque<String>,
    trace_changed: bool,
    serial: u64,
}

impl PreviewConsole {
    fn leave(&mut self) -> Page {
        if std::mem::take(&mut self.active) {
            self.trace_changed = true;
            Page::Workshop
        } else {
            Page::Menu
        }
    }

    fn start_run(&mut self, seed: u64) {
        if self.active {
            self.serial = self.serial.wrapping_add(1);
            self.trace.clear();
            self.push_trace(format!("#{} · seed {seed}", self.serial));
        }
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
        if !self.active {
            return;
        }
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
}

pub(super) struct Host {
    source: LocalScenarios,
    language: String,
    catalog: CatalogState,
    pending: Option<Pending>,
    pending_workshop_open: Option<WorkshopOpenRequest>,
    active: Option<Active>,
    error: Option<String>,
    revision: u64,
    smoke: bool,
    clock: SessionClock,
    save: SaveState,
    preview: PreviewConsole,
    seed: u64,
    history_page: usize,
    unresolved_keys: RefCell<BTreeSet<(Id, String)>>,
}

impl Host {
    pub fn new(source: LocalScenarios, language: String, smoke: bool) -> Self {
        Self {
            source,
            language,
            catalog: CatalogState::default(),
            pending: None,
            pending_workshop_open: None,
            active: None,
            error: None,
            revision: 0,
            smoke,
            clock: SessionClock::default(),
            save: SaveState::new(smoke),
            preview: PreviewConsole::default(),
            seed: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |elapsed| elapsed.as_nanos() as u64),
            history_page: 0,
            unresolved_keys: RefCell::new(BTreeSet::new()),
        }
    }

    pub(super) fn ui_locale(&self) -> UiLocale {
        UiLocale::for_language(&self.language)
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn set_save_directory(&mut self, directory: PathBuf) {
        if !self.smoke {
            self.save.storage = Some(Storage::new(directory));
        }
    }

    pub fn visible_minute(&self) -> Option<Minute> {
        Some(self.active.as_ref()?.session.snapshot().minute)
    }

    pub fn clock_text(&self) -> Option<(Minute, String)> {
        let minute = self.visible_minute()?;
        Some((minute, format_minute(self.ui_locale(), minute)))
    }

    fn build_workshop_open_request(
        &self,
        path: Option<PathBuf>,
        copy: bool,
    ) -> WorkshopOpenRequest {
        WorkshopOpenRequest {
            catalog: self.source.workshop_catalog(),
            official_catalog: self.source.official_catalog().map(Path::to_path_buf),
            open: path,
            copy,
            fresh: true,
        }
    }

    pub fn handle(&mut self, action: &Action, page: Page, next: &mut NextState<Page>) {
        if page == Page::InSession && self.pending.is_some() {
            return;
        }
        if let (Page::InSession, Action::Advance(minute)) = (page, action)
            && !self.active.as_ref().is_some_and(|active| {
                active.session.snapshot().phase == Phase::Running
                    && active.session.next_event_minute() == Some(*minute)
            })
        {
            return;
        }
        let result = match (page, action) {
            (Page::Menu, Action::Open(path)) => self.open(path.clone(), next),
            (Page::Menu, Action::Rescan) => self.scan(true, next),
            (Page::Menu, Action::LoadSlot(slot)) => self.restore_slot(*slot, next),
            (Page::Menu, Action::Edit(path, copy)) => {
                self.pending_workshop_open =
                    Some(self.build_workshop_open_request(path.clone(), *copy));
                next.set(Page::Workshop);
                Ok(())
            }
            (Page::Loading, Action::Cancel) => {
                if let Some(pending) = &mut self.pending {
                    pending.canceled = true;
                }
                next.set(self.after_preview());
                Ok(())
            }
            (Page::InSession, Action::Exit) => {
                self.active = None;
                self.save.clear_session();
                if self.preview.active {
                    next.set(self.after_preview());
                    Ok(())
                } else if self.catalog.is_empty() {
                    self.scan(false, next)
                } else {
                    next.set(Page::Menu);
                    Ok(())
                }
            }
            (Page::InSession, Action::Advance(_) | Action::AdvanceTo(_) | Action::Choose(..)) => {
                self.advance(action)
            }
            (Page::InSession, Action::TogglePause) => {
                self.clock.set_paused(!self.clock.paused());
                Ok(())
            }
            (Page::InSession, Action::Rate(rate)) => {
                self.clock.set_rate(*rate);
                Ok(())
            }
            (Page::InSession, Action::Language(language)) => {
                self.language = (*language).to_owned();
                Ok(())
            }
            (Page::InSession, Action::ToggleConsole) if self.preview.active => {
                self.preview.console_open = !self.preview.console_open;
                Ok(())
            }
            (Page::InSession, Action::OlderHistory) => {
                if let Some(active) = &self.active {
                    let last = active.session.snapshot().timeline.len().saturating_sub(1)
                        / HISTORY_PAGE_SIZE;
                    self.history_page = self.history_page.saturating_add(1).min(last);
                }
                Ok(())
            }
            (Page::InSession, Action::NewerHistory) => {
                self.history_page = self.history_page.saturating_sub(1);
                Ok(())
            }
            (Page::InSession, Action::InspectSave(slot)) => self.inspect_slot(*slot),
            (Page::InSession, Action::ConfirmSave) => self.confirm_save(),
            (Page::InSession, Action::CancelSave) => {
                self.save.confirmation = None;
                Ok(())
            }
            _ => return,
        };
        self.error = result.err();
        self.revision = self.revision.wrapping_add(1);
    }

    fn after_preview(&mut self) -> Page {
        self.preview.leave()
    }

    fn preview_prepared(
        &mut self,
        scenario: Arc<Scenario>,
        next: &mut NextState<Page>,
    ) -> Result<(), String> {
        if self.pending.is_some() {
            return Err(self.ui_locale().busy_loading_error());
        }
        self.preview.active = true;
        match self.publish(Loaded::Preview(scenario)) {
            Ok(page) => next.set(page),
            Err(error) => {
                self.preview.active = false;
                return Err(error);
            }
        }
        self.revision = self.revision.wrapping_add(1);
        Ok(())
    }

    fn open(&mut self, path: PathBuf, next: &mut NextState<Page>) -> Result<(), String> {
        let selected = self.catalog.find(&path);
        let expected =
            selected.map(|entry| (entry.summary.id.clone(), entry.summary.version.clone()));
        let previous = selected.and_then(|entry| entry.verified.clone());
        let locale = self.ui_locale();
        self.start(next, move || {
            let identity = expected
                .as_ref()
                .map(|(id, version)| (id, version.as_str()));
            let candidate = load_selected(&path, identity, locale).map(Arc::new);
            Ok(Loaded::Scenario {
                source_hint: path.canonicalize().ok(),
                path,
                candidate,
                previous,
            })
        })
    }

    fn scan(&mut self, refreshed: bool, next: &mut NextState<Page>) -> Result<(), String> {
        let source = self.source.clone();
        let known = self.catalog.verified_roots();
        let locale = self.ui_locale();
        self.start(next, move || {
            Ok(scan_catalog(&source, refreshed, &known, locale))
        })
    }

    fn start(
        &mut self,
        next: &mut NextState<Page>,
        work: impl FnOnce() -> Result<Loaded, String> + Send + 'static,
    ) -> Result<(), String> {
        self.spawn(work)?;
        next.set(Page::Loading);
        Ok(())
    }

    fn spawn(
        &mut self,
        work: impl FnOnce() -> Result<Loaded, String> + Send + 'static,
    ) -> Result<(), String> {
        if self.pending.is_some() {
            return Err(self.ui_locale().busy_loading_error());
        }
        let (sender, receiver) = mpsc::sync_channel(1);
        thread::Builder::new()
            .name("historia-package".to_owned())
            .spawn(move || {
                // 只有当前会话宿主可以决定是否发布后台结果。
                let _ = sender.send(work());
            })
            .map_err(|error| error.to_string())?;
        self.pending = Some(Pending {
            receiver,
            canceled: false,
        });
        Ok(())
    }

    fn publish(&mut self, loaded: Loaded) -> Result<Page, String> {
        match loaded {
            Loaded::Catalog {
                entries,
                diagnostics,
                refreshed,
                conflicts,
                retained,
            } => Ok(self.publish_catalog(entries, diagnostics, refreshed, conflicts, retained)),
            Loaded::Scenario {
                path,
                source_hint,
                candidate,
                previous,
            } => self.publish_scenario(path, source_hint, candidate, previous),
            Loaded::Preview(scenario) => {
                let seed = self.next_seed();
                self.active = Some(prepare(scenario, seed)?);
                self.started(seed);
                Ok(Page::InSession)
            }
            Loaded::Restored {
                scenario,
                saved,
                source_hint,
            } => self.publish_restore(scenario, *saved, source_hint),
            Loaded::SaveInspected(confirmation) => {
                self.save.confirmation = Some(confirmation);
                Ok(Page::InSession)
            }
            Loaded::Saved { slot, summary } => Ok(self.publish_saved(slot, summary)),
        }
    }

    fn publish_catalog(
        &mut self,
        mut entries: Vec<Entry>,
        diagnostics: Vec<String>,
        refreshed: bool,
        conflicts: BTreeSet<(Id, String)>,
        retained: BTreeSet<PathBuf>,
    ) -> Page {
        if refreshed && !diagnostics.is_empty() {
            // 同一目录或身份验证失败时保留上次已装配的源码和数据。
            for entry in self.catalog.entries.drain(..) {
                let duplicate = entries.iter().any(|new| {
                    new.summary.root == entry.summary.root
                        || (new.summary.id == entry.summary.id
                            && new.summary.version == entry.summary.version)
                });
                let conflicted =
                    conflicts.contains(&(entry.summary.id.clone(), entry.summary.version.clone()));
                if entry.verified.is_some()
                    && retained.contains(&entry.summary.root)
                    && !conflicted
                    && !duplicate
                {
                    entries.push(entry);
                }
            }
        }
        self.catalog.entries = entries;
        self.catalog.diagnostics = diagnostics;
        Page::Menu
    }

    fn publish_scenario(
        &mut self,
        path: PathBuf,
        source_hint: Option<PathBuf>,
        candidate: Result<Arc<Scenario>, String>,
        previous: Option<Arc<Scenario>>,
    ) -> Result<Page, String> {
        let seed = self.next_seed();
        let mut active = match candidate.and_then(|scenario| prepare(scenario, seed)) {
            Ok(active) => active,
            Err(error) => {
                let Some(previous) = previous else {
                    return Err(error);
                };
                let active = prepare(previous, seed)?;
                self.error = Some(error);
                active
            }
        };
        if let Some(entry) = self.catalog.find_mut(&path) {
            entry.verified = Some(active.scenario.clone());
        }
        active.source_hint = source_hint;
        self.active = Some(active);
        self.started(seed);
        if self.smoke {
            let minute = self
                .active
                .as_ref()
                .and_then(|active| active.session.next_event_minute())
                .ok_or_else(|| self.ui_locale().no_pending_event_error())?;
            self.advance(&Action::Advance(minute))?;
        }
        Ok(Page::InSession)
    }

    fn publish_saved(&mut self, slot: Slot, summary: SaveSummary) -> Page {
        if let Some(active) = &mut self.active {
            active.session_id = Some(summary.session_id);
        }
        self.save.notice = Some(format!(
            "{} {}",
            UiLocale::for_language(&self.language).label(
                "已保存到槽位",
                "已儲存至欄位",
                "Saved to slot"
            ),
            slot.number()
        ));
        Page::InSession
    }

    fn finish_pending(&mut self) -> Option<Page> {
        let pending = self.pending.as_ref()?;
        let result = match pending.receiver.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Disconnected) => Err(self.ui_locale().scenario_loader_exited_error()),
            Err(TryRecvError::Empty) => return None,
        };
        let canceled = pending.canceled;
        self.pending = None;
        self.revision = self.revision.wrapping_add(1);
        if canceled {
            // 取消只放弃发布。保留工作位直到读取结束，避免重复操作积累线程。
            self.error = None;
            return None;
        }
        Some(match result.and_then(|loaded| self.publish(loaded)) {
            Ok(page) => page,
            Err(error) => {
                self.error = Some(error);
                if self.active.is_some() {
                    Page::InSession
                } else {
                    self.after_preview()
                }
            }
        })
    }

    fn next_seed(&mut self) -> u64 {
        self.seed = self.seed.wrapping_add(1);
        if self.smoke { 0 } else { self.seed }
    }

    fn started(&mut self, seed: u64) {
        self.clock = SessionClock::default();
        self.save.notice = None;
        self.history_page = 0;
        self.preview.start_run(seed);
    }

    fn advance(&mut self, action: &Action) -> Result<(), String> {
        let intent = match action {
            Action::Advance(minute) => Intent::AdvanceTo(*minute),
            Action::AdvanceTo(value) => {
                let minute = value.trim().parse().map_err(|_| {
                    UiLocale::for_language(&self.language).label(
                        "请输入有效的模拟分钟",
                        "請輸入有效的模擬分鐘",
                        "Enter a valid simulation minute.",
                    )
                })?;
                self.clock.stop_and_clear();
                Intent::AdvanceTo(Minute(minute))
            }
            Action::Choose(instance, option) => Intent::Choose {
                instance: *instance,
                option: option.clone(),
            },
            _ => return Ok(()),
        };
        self.clock.clear_remainder();
        self.apply_intent(intent)
    }

    fn apply_intent(&mut self, intent: Intent) -> Result<(), String> {
        let locale = self.ui_locale();
        let active = self
            .active
            .as_mut()
            .ok_or_else(|| locale.no_active_session_error())?;
        let mut trace = Vec::new();
        let result = if self.preview.active {
            active
                .session
                .apply_traced(intent, &mut active.script, &mut trace)
        } else {
            active.session.apply(intent, &mut active.script)
        }
        .map_err(|error| error.to_string());
        self.preview
            .record_trace(locale, &trace, result.as_ref().err().map(String::as_str));
        result
    }

    fn advance_clock(&mut self, elapsed: Duration) {
        if self.smoke || self.pending.is_some() || self.save.confirmation.is_some() {
            return;
        }
        if !self
            .active
            .as_ref()
            .is_some_and(|active| active.session.snapshot().phase == Phase::Running)
        {
            self.clock.clear_remainder();
            return;
        }
        for _ in 0..self.clock.accumulate(elapsed) {
            let Some(active) = self.active.as_ref() else {
                break;
            };
            if active.session.snapshot().phase != Phase::Running {
                self.clock.clear_remainder();
                break;
            }
            let Some(next) = active.session.snapshot().minute.0.checked_add(1) else {
                self.clock.stop_and_clear();
                break;
            };
            let due = active
                .session
                .next_event_minute()
                .is_some_and(|minute| minute.0 <= next);
            if let Err(error) = self.apply_intent(Intent::AdvanceTo(Minute(next))) {
                self.error = Some(error);
                self.clock.stop_and_clear();
                self.revision = self.revision.wrapping_add(1);
                break;
            }
            if due {
                self.revision = self.revision.wrapping_add(1);
            }
        }
    }
}

fn prepare(scenario: Arc<Scenario>, seed: u64) -> Result<Active, String> {
    let script = Script::new(&scenario).map_err(|error| error.to_string())?;
    let session = scenario
        .new_session(seed)
        .map_err(|error| error.to_string())?;
    Ok(Active {
        scenario,
        script,
        session,
        session_id: None,
        source_hint: None,
    })
}

fn load_selected(
    path: &Path,
    identity: Option<(&Id, &str)>,
    locale: UiLocale,
) -> Result<Scenario, String> {
    let scenario = load(path).map_err(|error| error.to_string())?;
    if let Some((id, version)) = identity
        && (id != &scenario.id || version != scenario.version)
    {
        return Err(locale.scenario_identity_changed_error(path));
    }
    Ok(scenario)
}

fn scan_catalog(
    source: &LocalScenarios,
    refreshed: bool,
    known: &[PathBuf],
    locale: UiLocale,
) -> Loaded {
    let mut entries = Vec::new();
    let mut diagnostics = Vec::new();
    let mut conflicts = BTreeSet::new();
    for summary in source.discover() {
        let summary = match summary {
            Ok(summary) => summary,
            Err(error) => {
                diagnostics.push(error.detail);
                conflicts.extend(error.conflict);
                continue;
            }
        };
        diagnostics.extend(summary.title_diagnostics.iter().cloned());
        let result = (|| -> Result<Entry, String> {
            let verified = if refreshed {
                let scenario =
                    load_selected(&summary.root, Some((&summary.id, &summary.version)), locale)?;
                Script::new(&scenario).map_err(|error| error.to_string())?;
                Some(Arc::new(scenario))
            } else {
                None
            };
            Ok(Entry { summary, verified })
        })();
        match result {
            Ok(entry) => entries.push(entry),
            Err(error) => diagnostics.push(error),
        }
    }
    let retained = if refreshed && !diagnostics.is_empty() {
        known
            .iter()
            .filter(|path| LocalScenarios::may_exist(path))
            .cloned()
            .collect()
    } else {
        BTreeSet::new()
    };
    Loaded::Catalog {
        entries,
        diagnostics,
        refreshed,
        conflicts,
        retained,
    }
}

pub(super) fn begin(
    mut host: NonSendMut<Host>,
    mut selection: ResMut<StartupScenario>,
    mut next: ResMut<NextState<Page>>,
) {
    let result = match selection.0.take() {
        Some(path) => host.open(path, &mut next),
        None => host.scan(false, &mut next),
    };
    host.error = result.err();
}

pub(super) fn editor_updates(
    mut host: NonSendMut<Host>,
    mut open_workshop: ResMut<WorkshopOpenRequest>,
    mut command: ResMut<WorkshopCommand>,
    mut preview_status: ResMut<PreviewStatus>,
    mut feedback: ResMut<WorkshopFeedback>,
    page: Res<State<Page>>,
    mut next: ResMut<NextState<Page>>,
) {
    if let Some(request) = host.pending_workshop_open.take() {
        *open_workshop = request;
        feedback.clear_diagnostic();
    }
    match *page.get() {
        Page::Workshop => {
            if let Some(scenario) = command.prepared_preview.take() {
                host.preview.console_open = feedback.console_open();
                feedback.replace_diagnostic(host.preview_prepared(scenario, &mut next).err());
            }
        }
        Page::InSession if host.preview.active => {
            feedback.set_console_open(host.preview.console_open);
        }
        Page::Menu
            if command.rescan
                && host.pending.is_none()
                && matches!(*next, NextState::Unchanged) =>
        {
            command.rescan = false;
            host.handle(&Action::Rescan, Page::Menu, &mut next);
        }
        _ => {}
    }
    if let Some(lines) = host.preview.take_trace_update() {
        preview_status.trace_lines = lines;
    }
    preview_status.active = host.preview.active;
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
        let title = UiLocale::for_language(&host.language).window_title();
        if window.title != title {
            window.title = title.to_owned();
        }
    }
}

pub(super) fn poll(
    mut host: NonSendMut<Host>,
    mut feedback: ResMut<WorkshopFeedback>,
    mut next: ResMut<NextState<Page>>,
) {
    if let Some(page) = host.finish_pending() {
        if page == Page::Workshop {
            feedback.replace_diagnostic(host.error.take());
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
    if !host.smoke {
        return;
    }
    if let Some(error) = &host.error {
        eprintln!("{error}");
        exit.write(AppExit::error());
    } else if let Some(active) = &host.active {
        let start = visible_since.get_or_insert(time.elapsed_secs_f64());
        if time.elapsed_secs_f64() - *start >= 0.5 {
            let session = active.session.snapshot();
            println!(
                "Desktop smoke: {} minute {}, {} moments",
                active.scenario.id,
                session.minute.0,
                session.timeline.len()
            );
            exit.write(AppExit::Success);
        }
    }
}
