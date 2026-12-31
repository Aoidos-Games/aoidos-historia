//! 在主线程装配会话，在后台读取剧本目录，只发布当前请求的结果。

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use historia_core::{ChoiceInstance, Id, Intent, Minute, Phase, Session};
use historia_luau::{
    PackageError, Scenario, ScenarioSummary, Scene, Script, load_scene, locale_preferences,
};

use crate::navigation::Page;
#[cfg(feature = "workshop")]
use crate::navigation::WorkshopOpenRequest;
use crate::scenario_source::LocalScenarios;
use crate::session_clock::SessionClock;
use crate::storage::{
    LoadedSave, RecoveryMode, SaveSummary, SessionId, Slot, Storage, StorageError,
};

mod errors;
#[cfg(feature = "workshop")]
mod preview;
mod storage_flow;
mod view;
use errors::ScriptDiagnostic;
#[cfg(feature = "workshop")]
use preview::PreviewConsole;
use storage_flow::SaveConfirmation;
use view::format_minute;

const HISTORY_PAGE_SIZE: usize = 24;

#[cfg(test)]
mod tests;

#[derive(Clone)]
pub(super) enum Action {
    Open {
        root: PathBuf,
        scene: Option<Id>,
    },
    Rescan,
    Cancel,
    Exit,
    Advance(Minute),
    AdvanceTo(String),
    TogglePause,
    Rate(u16),
    Language(&'static str),
    #[cfg(feature = "workshop")]
    ToggleConsole,
    OlderHistory,
    NewerHistory,
    InspectSave(Slot),
    SelectRecovery(RecoveryMode),
    ConfirmSave,
    CancelSave,
    LoadSlot(Slot),
    Choose(ChoiceInstance, Id),
    #[cfg(feature = "workshop")]
    Edit {
        root: Option<PathBuf>,
        scene: Option<Id>,
        copy: bool,
    },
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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum UiLocale {
    SimplifiedChinese,
    TraditionalChinese,
    English,
}

impl UiLocale {
    pub(super) fn label(self, simplified: &str, traditional: &str, english: &str) -> String {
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

    pub(super) fn missing_saved_scenario_error(self, id: &Id, version: &str, scene: &Id) -> String {
        match self {
            Self::SimplifiedChinese => format!("缺少存档所需的剧本 {id} 场景 {scene} {version}"),
            Self::TraditionalChinese => format!("缺少存檔所需的劇本 {id} 場景 {scene} {version}"),
            Self::English => {
                format!(
                    "Missing scenario {id} scene {scene} version {version} required by this save."
                )
            }
        }
    }

    pub(super) fn mismatched_saved_scenario_error(
        self,
        id: &Id,
        version: &str,
        scene: &Id,
        path: &Path,
    ) -> String {
        let display = path.display();
        match self {
            Self::SimplifiedChinese => {
                format!("存档的剧本 {id} 场景 {scene} {version} 与 {display} 的内容不匹配")
            }
            Self::TraditionalChinese => {
                format!("存檔的劇本 {id} 場景 {scene} {version} 與 {display} 的內容不符")
            }
            Self::English => {
                format!(
                    "Saved scenario {id} scene {scene} version {version} does not match the contents of {display}."
                )
            }
        }
    }
}

pub(super) struct SmokeSession<'a> {
    pub scenario: &'a Id,
    pub scene: &'a Id,
    pub minute: Minute,
    pub moments: usize,
}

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
        slots: SlotSummaries,
        diagnostics: Vec<CatalogDiagnostic>,
        refreshed: bool,
        conflicts: BTreeSet<(Id, String, Id)>,
        retained: BTreeSet<PathBuf>,
    },
    Scenario {
        path: PathBuf,
        scene: Option<Id>,
        source_hint: Option<PathBuf>,
        candidate: Result<Arc<Scenario>, CatalogDiagnostic>,
        previous: Option<Arc<Scenario>>,
    },
    Restored {
        scenario: Arc<Scenario>,
        saved: Box<LoadedSave>,
        source_hint: Option<PathBuf>,
    },
    SaveInspected(SaveConfirmation),
    Saved {
        slot: Slot,
        summary: SaveSummary,
        archive: Option<PathBuf>,
    },
}

#[derive(Debug)]
enum CatalogDiagnostic {
    Package(Box<PackageError>),
    Title(String),
    IdentityChanged(PathBuf),
    Script(ScriptDiagnostic),
}

impl CatalogDiagnostic {
    fn render(&self, locale: UiLocale) -> String {
        match self {
            Self::Package(error) => locale.package_error(error),
            Self::Title(detail) => {
                let label = locale.label(
                    "无法读取剧本标题",
                    "無法讀取劇本標題",
                    "Could not read the scenario title",
                );
                format!("{label}\n{detail}")
            }
            Self::IdentityChanged(path) => locale.scenario_identity_changed_error(path),
            Self::Script(error) => locale.script_error(error),
        }
    }
}

struct Pending {
    receiver: Receiver<Result<Loaded, String>>,
    canceled: bool,
}

#[derive(Default)]
struct CatalogState {
    entries: Vec<Entry>,
    diagnostics: Vec<CatalogDiagnostic>,
}

impl CatalogState {
    fn is_empty(&self) -> bool {
        self.entries.is_empty() && self.diagnostics.is_empty()
    }

    fn find(&self, root: &Path, scene: &Id) -> Option<&Entry> {
        self.entries
            .iter()
            .find(|entry| entry.summary.root == root && entry.summary.scene_id == *scene)
    }

    fn find_mut(&mut self, root: &Path, scene: &Id) -> Option<&mut Entry> {
        self.entries
            .iter_mut()
            .find(|entry| entry.summary.root == root && entry.summary.scene_id == *scene)
    }

    fn verified_roots(&self) -> Vec<PathBuf> {
        self.entries
            .iter()
            .filter(|entry| entry.verified.is_some())
            .map(|entry| entry.summary.root.clone())
            .collect()
    }
}

type SlotSummaries = Vec<(Slot, Result<Option<SaveSummary>, StorageError>)>;

#[derive(Default)]
struct SaveState {
    storage: Option<Storage>,
    slots: SlotSummaries,
    confirmation: Option<SaveConfirmation>,
    notice: Option<Slot>,
    archive: Option<PathBuf>,
}

impl SaveState {
    fn clear_session(&mut self) {
        self.confirmation = None;
        self.notice = None;
        self.archive = None;
    }
}

pub(super) struct Host {
    source: LocalScenarios,
    language: String,
    catalog: CatalogState,
    pending: Option<Pending>,
    #[cfg(feature = "workshop")]
    pending_workshop_open: Option<WorkshopOpenRequest>,
    active: Option<Active>,
    error: Option<String>,
    revision: u64,
    smoke: bool,
    clock: SessionClock,
    save: SaveState,
    #[cfg(feature = "workshop")]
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
            #[cfg(feature = "workshop")]
            pending_workshop_open: None,
            active: None,
            error: None,
            revision: 0,
            smoke,
            clock: SessionClock::default(),
            save: SaveState::default(),
            #[cfg(feature = "workshop")]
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
            self.save = SaveState {
                storage: Some(Storage::new(directory)),
                ..SaveState::default()
            };
        }
    }

    pub fn visible_minute(&self) -> Option<Minute> {
        Some(self.active.as_ref()?.session.snapshot().minute)
    }

    pub fn clock_text(&self) -> Option<(Minute, String)> {
        let minute = self.visible_minute()?;
        Some((minute, format_minute(self.ui_locale(), minute)))
    }

    pub fn smoke_status(&self) -> Option<Result<SmokeSession<'_>, &str>> {
        if !self.smoke {
            return None;
        }
        if let Some(error) = self.error.as_deref() {
            return Some(Err(error));
        }
        let active = self.active.as_ref()?;
        let session = active.session.snapshot();
        Some(Ok(SmokeSession {
            scenario: &active.scenario.id,
            scene: &active.scenario.scene_id,
            minute: session.minute,
            moments: session.timeline.len(),
        }))
    }

    pub fn begin(&mut self, selection: Option<PathBuf>, scene: Option<Id>) -> Option<Page> {
        let result = match selection {
            Some(path) => self.open(path, scene),
            None => self.scan(false),
        };
        self.transition(result.map(Some))
    }

    /// 处理当前页面的动作，并返回调用方需要切换到的页面。
    pub fn handle(&mut self, action: &Action, page: Page) -> Option<Page> {
        if page == Page::InSession
            && (self.pending.is_some()
                || self
                    .save
                    .confirmation
                    .as_ref()
                    .is_some_and(|confirmation| !confirmation.accepts(action)))
        {
            return None;
        }
        if let (Page::InSession, Action::Advance(minute)) = (page, action)
            && !self.active.as_ref().is_some_and(|active| {
                active.session.snapshot().phase == Phase::Running
                    && active.session.next_event_minute() == Some(*minute)
            })
        {
            return None;
        }
        let result = match (page, action) {
            (Page::Menu, Action::Open { root, scene }) => {
                self.open(root.clone(), scene.clone()).map(Some)
            }
            (Page::Menu, Action::Rescan) => self.scan(true).map(Some),
            (Page::Menu, Action::LoadSlot(slot)) => self.restore_slot(*slot).map(Some),
            #[cfg(feature = "workshop")]
            (Page::Menu, Action::Edit { root, scene, copy }) => {
                self.request_workshop(root.clone(), scene.clone(), *copy);
                Ok(Some(Page::Workshop))
            }
            (Page::Loading, Action::Cancel) => {
                if let Some(pending) = &mut self.pending {
                    pending.canceled = true;
                }
                Ok(Some(self.after_preview()))
            }
            (Page::InSession, Action::Exit) => {
                self.active = None;
                self.save.clear_session();
                if self.is_preview() {
                    Ok(Some(self.after_preview()))
                } else if self.catalog.is_empty() {
                    self.scan(false).map(Some)
                } else {
                    Ok(Some(Page::Menu))
                }
            }
            (Page::InSession, Action::Advance(_) | Action::AdvanceTo(_) | Action::Choose(..)) => {
                self.advance(action).map(|()| None)
            }
            (Page::InSession, Action::TogglePause) => {
                self.clock.set_paused(!self.clock.paused());
                Ok(None)
            }
            (Page::InSession, Action::Rate(rate)) => {
                self.clock.set_rate(*rate);
                Ok(None)
            }
            (Page::InSession, Action::Language(language)) => {
                self.language = (*language).to_owned();
                Ok(None)
            }
            #[cfg(feature = "workshop")]
            (Page::InSession, Action::ToggleConsole) if self.preview.active => {
                self.preview.console_open = !self.preview.console_open;
                Ok(None)
            }
            (Page::InSession, Action::OlderHistory) => {
                if let Some(active) = &self.active {
                    let last = active.session.snapshot().timeline.len().saturating_sub(1)
                        / HISTORY_PAGE_SIZE;
                    self.history_page = self.history_page.saturating_add(1).min(last);
                }
                Ok(None)
            }
            (Page::InSession, Action::NewerHistory) => {
                self.history_page = self.history_page.saturating_sub(1);
                Ok(None)
            }
            (Page::InSession, Action::InspectSave(slot)) => self.inspect_slot(*slot).map(|()| None),
            (Page::InSession, Action::SelectRecovery(mode)) => {
                let confirmation = self.save.confirmation.as_mut()?;
                confirmation.mode = Some(*mode);
                Ok(None)
            }
            (Page::InSession, Action::ConfirmSave) => self.confirm_save().map(|()| None),
            (Page::InSession, Action::CancelSave) => {
                self.save.confirmation = None;
                Ok(None)
            }
            _ => return None,
        };
        self.revision = self.revision.wrapping_add(1);
        self.transition(result)
    }

    fn transition(&mut self, result: Result<Option<Page>, String>) -> Option<Page> {
        match result {
            Ok(next) => {
                self.error = None;
                next
            }
            Err(error) => {
                self.error = Some(error);
                None
            }
        }
    }

    fn is_preview(&self) -> bool {
        #[cfg(feature = "workshop")]
        {
            self.preview.active
        }
        #[cfg(not(feature = "workshop"))]
        {
            false
        }
    }

    fn after_preview(&mut self) -> Page {
        #[cfg(feature = "workshop")]
        {
            self.preview.leave()
        }
        #[cfg(not(feature = "workshop"))]
        {
            Page::Menu
        }
    }

    fn open(&mut self, path: PathBuf, scene: Option<Id>) -> Result<Page, String> {
        let selected = scene
            .as_ref()
            .and_then(|scene| self.catalog.find(&path, scene));
        let expected =
            selected.map(|entry| (entry.summary.id.clone(), entry.summary.version.clone()));
        let previous = selected.and_then(|entry| entry.verified.clone());
        self.start(move || {
            let identity = expected
                .as_ref()
                .map(|(id, version)| (id, version.as_str()));
            let candidate = load_selected(&path, scene.as_ref(), identity).map(Arc::new);
            Ok(Loaded::Scenario {
                source_hint: path.canonicalize().ok(),
                path,
                scene,
                candidate,
                previous,
            })
        })
    }

    fn scan(&mut self, refreshed: bool) -> Result<Page, String> {
        let source = self.source.clone();
        let known = self.catalog.verified_roots();
        let storage = self.save.storage.clone();
        self.start(move || Ok(scan_catalog(&source, refreshed, &known, storage.as_ref())))
    }

    fn start(
        &mut self,
        work: impl FnOnce() -> Result<Loaded, String> + Send + 'static,
    ) -> Result<Page, String> {
        self.spawn(work)?;
        Ok(Page::Loading)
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
            .map_err(|error| {
                tracing::warn!(%error, "could not start background host task");
                self.ui_locale().label(
                    "无法启动后台加载任务",
                    "無法啟動背景載入工作",
                    "Could not start the background loader.",
                )
            })?;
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
                slots,
                diagnostics,
                refreshed,
                conflicts,
                retained,
            } => {
                self.save.slots = slots;
                Ok(self.publish_catalog(entries, diagnostics, refreshed, conflicts, retained))
            }
            Loaded::Scenario {
                path,
                scene,
                source_hint,
                candidate,
                previous,
            } => self.publish_scenario(path, scene, source_hint, candidate, previous),
            Loaded::Restored {
                scenario,
                saved,
                source_hint,
            } => self.publish_restore(scenario, *saved, source_hint),
            Loaded::SaveInspected(confirmation) => {
                self.save.confirmation = Some(confirmation);
                Ok(Page::InSession)
            }
            Loaded::Saved {
                slot,
                summary,
                archive,
            } => Ok(self.publish_saved(slot, summary, archive)),
        }
    }

    fn publish_catalog(
        &mut self,
        mut entries: Vec<Entry>,
        diagnostics: Vec<CatalogDiagnostic>,
        refreshed: bool,
        conflicts: BTreeSet<(Id, String, Id)>,
        retained: BTreeSet<PathBuf>,
    ) -> Page {
        if refreshed && !diagnostics.is_empty() {
            // 同一场景验证失败时保留上次已装配的源码和数据。
            for entry in self.catalog.entries.drain(..) {
                let duplicate = entries.iter().any(|new| {
                    new.summary.scene_id == entry.summary.scene_id
                        && (new.summary.root == entry.summary.root
                            || (new.summary.id == entry.summary.id
                                && new.summary.version == entry.summary.version))
                });
                let conflicted = conflicts.contains(&(
                    entry.summary.id.clone(),
                    entry.summary.version.clone(),
                    entry.summary.scene_id.clone(),
                ));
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
        _scene: Option<Id>,
        source_hint: Option<PathBuf>,
        candidate: Result<Arc<Scenario>, CatalogDiagnostic>,
        previous: Option<Arc<Scenario>>,
    ) -> Result<Page, String> {
        let seed = self.next_seed();
        let locale = self.ui_locale();
        let result = candidate
            .map_err(|error| error.render(locale))
            .and_then(|scenario| prepare(scenario, seed, locale));
        let mut active = match result {
            Ok(active) => active,
            Err(error) => {
                let Some(previous) = previous else {
                    return Err(error);
                };
                let active = prepare(previous, seed, locale)?;
                self.error = Some(error);
                active
            }
        };
        let loaded_scene = active.scenario.scene_id.clone();
        if let Some(entry) = self.catalog.find_mut(&path, &loaded_scene) {
            entry.verified = Some(active.scenario.clone());
        }
        active.source_hint = source_hint;
        self.active = Some(active);
        self.started();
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

    fn publish_saved(
        &mut self,
        slot: Slot,
        summary: SaveSummary,
        archive: Option<PathBuf>,
    ) -> Page {
        if let Some(active) = &mut self.active {
            active.session_id = Some(summary.session_id.clone());
        }
        // 菜单保留最近一次扫描的结果，成功保存后只刷新刚提交的槽位。
        if let Some((_, status)) = self.save.slots.iter_mut().find(|(id, _)| *id == slot) {
            *status = Ok(Some(summary));
        }
        self.save.notice = Some(slot);
        self.save.archive = archive;
        Page::InSession
    }

    pub fn finish_pending(&mut self) -> Option<Page> {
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

    fn started(&mut self) {
        self.clock = SessionClock::default();
        self.save.clear_session();
        self.history_page = 0;
    }

    fn advance(&mut self, action: &Action) -> Result<(), String> {
        let intent = match action {
            Action::Advance(_) => Intent::AdvanceToStoryPoint,
            Action::AdvanceTo(value) => {
                let minute = value.trim().parse().map_err(|_| {
                    self.ui_locale().label(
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
        #[cfg(feature = "workshop")]
        if self.preview.active {
            return self.preview.apply_intent(active, intent, locale);
        }
        active
            .session
            .apply(intent, &mut active.script)
            .map_err(|error| {
                tracing::warn!(%error, scenario = %active.scenario.id, "session intent failed");
                locale.apply_error(&error)
            })
    }

    pub fn advance_clock(&mut self, elapsed: Duration) {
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

fn prepare(scenario: Arc<Scenario>, seed: u64, locale: UiLocale) -> Result<Active, String> {
    let script = Script::new(&scenario).map_err(|error| {
        tracing::warn!(%error, scenario = %scenario.id, "scenario script could not be initialized");
        locale.script_error(&ScriptDiagnostic::from(&error))
    })?;
    let session = scenario.new_session(seed).map_err(|error| {
        tracing::warn!(%error, scenario = %scenario.id, "session could not be initialized");
        locale.domain_error(&error)
    })?;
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
    scene: Option<&Id>,
    identity: Option<(&Id, &str)>,
) -> Result<Scenario, CatalogDiagnostic> {
    let scenario = load_scene(path, scene).map_err(|error| {
        tracing::warn!(%error, path = %path.display(), "scenario package could not be loaded");
        CatalogDiagnostic::Package(Box::new(error))
    })?;
    if scene.is_some_and(|scene| scene != &scenario.scene_id) {
        tracing::warn!(path = %path.display(), "scenario scene changed");
        return Err(CatalogDiagnostic::IdentityChanged(path.to_path_buf()));
    }
    if let Some((id, version)) = identity
        && (id != &scenario.id || version != scenario.version)
    {
        tracing::warn!(path = %path.display(), expected_scenario = %id, expected_version = version, "scenario identity changed");
        return Err(CatalogDiagnostic::IdentityChanged(path.to_path_buf()));
    }
    Ok(scenario)
}

fn scan_catalog(
    source: &LocalScenarios,
    refreshed: bool,
    known: &[PathBuf],
    storage: Option<&Storage>,
) -> Loaded {
    let mut entries = Vec::new();
    let mut diagnostics = Vec::new();
    let mut conflicts = BTreeSet::new();
    for summary in source.discover() {
        let summary = match summary {
            Ok(summary) => summary,
            Err(error) => {
                tracing::warn!(error = %error.error, "scenario package could not be discovered");
                diagnostics.push(CatalogDiagnostic::Package(error.error));
                conflicts.extend(error.conflict);
                continue;
            }
        };
        for detail in &summary.title_diagnostics {
            tracing::warn!(%detail, scenario = %summary.id, "scenario title could not be read");
            diagnostics.push(CatalogDiagnostic::Title(detail.clone()));
        }
        let result = (|| -> Result<Entry, CatalogDiagnostic> {
            let verified = if refreshed {
                let scenario = load_selected(
                    &summary.root,
                    Some(&summary.scene_id),
                    Some((&summary.id, &summary.version)),
                )?;
                Script::new(&scenario).map_err(|error| {
                    tracing::warn!(%error, scenario = %scenario.id, "scenario script could not be initialized");
                    CatalogDiagnostic::Script(ScriptDiagnostic::from(&error))
                })?;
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
        slots: storage
            .map(|storage| {
                Slot::ALL
                    .into_iter()
                    .map(|slot| (slot, storage.summary(slot)))
                    .collect()
            })
            .unwrap_or_default(),
        diagnostics,
        refreshed,
        conflicts,
        retained,
    }
}
