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
use historia_core::{ChoiceInstance, Event, Id, Intent, Minute, Phase, Session};
use historia_luau::workshop::Scene;
use historia_luau::{
    Scenario, ScenarioSummary, Script, choice_key, load, locale_preferences, option_key,
};

use crate::scenario_source::LocalScenarios;
use crate::session_clock::{ForegroundClock, RATES, SessionClock};
use crate::storage::{LoadedSave, SaveSummary, SessionId, Slot, Storage};
use crate::workshop::EditorRequest;

mod storage_flow;
use storage_flow::SaveConfirmation;

const HISTORY_PAGE_SIZE: usize = 24;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq, States)]
pub(super) enum Page {
    #[default]
    Menu,
    Loading,
    InSession,
    Workshop,
}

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

pub(super) struct Host {
    source: LocalScenarios,
    language: String,
    entries: Vec<Entry>,
    diagnostics: Vec<String>,
    pending: Option<Pending>,
    active: Option<Active>,
    error: Option<String>,
    revision: u64,
    smoke: bool,
    previewing: bool,
    clock: SessionClock,
    storage: Option<Storage>,
    confirmation: Option<SaveConfirmation>,
    notice: Option<String>,
    console_open: bool,
    trace: VecDeque<String>,
    trace_changed: bool,
    preview_serial: u64,
    seed: u64,
    history_page: usize,
    unresolved_keys: RefCell<BTreeSet<(Id, String)>>,
}

impl Host {
    pub fn new(source: LocalScenarios, language: String, smoke: bool) -> Self {
        Self {
            source,
            language,
            entries: Vec::new(),
            diagnostics: Vec::new(),
            pending: None,
            active: None,
            error: None,
            revision: 0,
            smoke,
            previewing: false,
            clock: SessionClock::default(),
            storage: (!smoke)
                .then(LocalScenarios::save_directory)
                .flatten()
                .map(Storage::new),
            confirmation: None,
            notice: None,
            console_open: false,
            trace: VecDeque::new(),
            trace_changed: false,
            preview_serial: 0,
            seed: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |elapsed| elapsed.as_nanos() as u64),
            history_page: 0,
            unresolved_keys: RefCell::new(BTreeSet::new()),
        }
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn set_save_directory(&mut self, directory: PathBuf) {
        if !self.smoke {
            self.storage = Some(Storage::new(directory));
        }
    }

    pub fn visible_minute(&self) -> Option<Minute> {
        Some(self.active.as_ref()?.session.snapshot().minute)
    }

    pub fn clock_text(&self) -> Option<(Minute, String)> {
        let minute = self.visible_minute()?;
        Some((
            minute,
            format_minute(UiLocale::for_language(&self.language), minute),
        ))
    }

    pub fn editor_request(&self, request: &mut EditorRequest, path: Option<PathBuf>, copy: bool) {
        request.catalog = self.source.workshop_catalog();
        request.official_catalog = self.source.official_catalog().map(Path::to_path_buf);
        request.fresh = true;
        request.copy = copy;
        request.open = path;
        request.diagnostic = None;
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
            (Page::Menu, Action::Edit(..)) => {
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
                self.confirmation = None;
                self.notice = None;
                if self.previewing {
                    next.set(self.after_preview());
                    Ok(())
                } else if self.entries.is_empty() && self.diagnostics.is_empty() {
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
            (Page::InSession, Action::ToggleConsole) if self.previewing => {
                self.console_open = !self.console_open;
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
                self.confirmation = None;
                Ok(())
            }
            _ => return,
        };
        self.error = result.err();
        self.revision = self.revision.wrapping_add(1);
    }

    fn after_preview(&mut self) -> Page {
        if std::mem::take(&mut self.previewing) {
            self.trace_changed = true;
            Page::Workshop
        } else {
            Page::Menu
        }
    }

    fn preview_prepared(
        &mut self,
        scenario: Arc<Scenario>,
        next: &mut NextState<Page>,
    ) -> Result<(), String> {
        if self.pending.is_some() {
            return Err("上一次目录读取还在结束，请稍后重试。".to_owned());
        }
        self.previewing = true;
        match self.publish(Loaded::Preview(scenario)) {
            Ok(page) => next.set(page),
            Err(error) => {
                self.previewing = false;
                return Err(error);
            }
        }
        self.revision = self.revision.wrapping_add(1);
        Ok(())
    }

    fn open(&mut self, path: PathBuf, next: &mut NextState<Page>) -> Result<(), String> {
        let selected = self.entries.iter().find(|entry| entry.summary.root == path);
        let expected =
            selected.map(|entry| (entry.summary.id.clone(), entry.summary.version.clone()));
        let previous = selected.and_then(|entry| entry.verified.clone());
        self.start(next, move || {
            let identity = expected
                .as_ref()
                .map(|(id, version)| (id, version.as_str()));
            let candidate = load_selected(&path, identity).map(Arc::new);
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
        let known: Vec<_> = self
            .entries
            .iter()
            .filter(|entry| entry.verified.is_some())
            .map(|entry| entry.summary.root.clone())
            .collect();
        self.start(next, move || Ok(scan_catalog(&source, refreshed, &known)))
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
            return Err("上一次目录读取还在结束，请稍后重试。".to_owned());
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
            } => {
                let mut ready = entries;
                if refreshed && !diagnostics.is_empty() {
                    // 同一目录或身份验证失败时保留上次已装配的源码和数据。
                    for entry in self.entries.drain(..) {
                        if entry.verified.is_some()
                            && retained.contains(&entry.summary.root)
                            && !conflicts.contains(&(
                                entry.summary.id.clone(),
                                entry.summary.version.clone(),
                            ))
                            && !ready.iter().any(|new| {
                                new.summary.root == entry.summary.root
                                    || (new.summary.id == entry.summary.id
                                        && new.summary.version == entry.summary.version)
                            })
                        {
                            ready.push(entry);
                        }
                    }
                }
                self.entries = ready;
                self.diagnostics = diagnostics;
                Ok(Page::Menu)
            }
            Loaded::Scenario {
                path,
                source_hint,
                candidate,
                previous,
            } => {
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
                if let Some(entry) = self
                    .entries
                    .iter_mut()
                    .find(|entry| entry.summary.root == path)
                {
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
                        .ok_or("没有待处理事件")?;
                    self.advance(&Action::Advance(minute))?;
                }
                Ok(Page::InSession)
            }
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
                self.confirmation = Some(confirmation);
                Ok(Page::InSession)
            }
            Loaded::Saved { slot, summary } => {
                if let Some(active) = &mut self.active {
                    active.session_id = Some(summary.session_id);
                }
                self.notice = Some(format!(
                    "{} {}",
                    UiLocale::for_language(&self.language).label(
                        "已保存到槽位",
                        "已儲存至欄位",
                        "Saved to slot"
                    ),
                    slot.number()
                ));
                Ok(Page::InSession)
            }
        }
    }

    fn finish_pending(&mut self) -> Option<Page> {
        let pending = self.pending.as_ref()?;
        let result = match pending.receiver.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Disconnected) => Err("剧本加载任务意外退出".to_owned()),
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
        self.notice = None;
        self.history_page = 0;
        if self.previewing {
            self.preview_serial = self.preview_serial.wrapping_add(1);
            self.trace.clear();
            self.push_trace(format!("#{} · seed {seed}", self.preview_serial));
        }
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
        let active = self.active.as_mut().ok_or("没有活动会话")?;
        let mut trace = Vec::new();
        let result = if self.previewing {
            active
                .session
                .apply_traced(intent, &mut active.script, &mut trace)
        } else {
            active.session.apply(intent, &mut active.script)
        }
        .map_err(|error| error.to_string());
        if self.previewing {
            let locale = UiLocale::for_language(&self.language);
            let committed = result.is_ok();
            let label = if committed {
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
                if let Some(commands) = step.commands {
                    for (index, command) in commands.iter().enumerate() {
                        self.push_trace(format!("  {} {command:?}", index + 1));
                    }
                }
            }
            if let Err(error) = &result {
                self.push_trace(format!("{label} · {error}"));
            }
        }
        result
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

    fn advance_clock(&mut self, elapsed: Duration) {
        if self.smoke || self.pending.is_some() || self.confirmation.is_some() {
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

    pub fn view(&self, page: Page) -> View {
        let ui_locale = UiLocale::for_language(&self.language);
        let text = |simplified: &str, traditional: &str, english: &str| {
            ui_locale.label(simplified, traditional, english)
        };
        let mut view = View {
            title: text("往事录", "往事錄", "Aoidos Historia"),
            lines: Vec::new(),
            actions: Vec::new(),
            controls: Vec::new(),
            error: self.error.clone(),
            scene: None,
            fast_forward: None,
            clock: None,
        };
        match page {
            Page::Menu => {
                view.lines.push(text(
                    "选择官方剧本或模组。",
                    "選擇官方劇本或模組。",
                    "Choose an official scenario or a mod.",
                ));
                view.lines.extend(self.diagnostics.iter().cloned());
                view.actions.push((
                    text("模组工坊", "模組工坊", "Mod workshop"),
                    Action::Edit(None, false),
                ));
                for entry in &self.entries {
                    let official = self.source.is_official(&entry.summary.root);
                    let title = entry
                        .verified
                        .as_ref()
                        .and_then(|scenario| scenario.text(&self.language, &scenario.title_key))
                        .or_else(|| entry.summary.title(&self.language))
                        .unwrap_or(entry.summary.id.as_str());
                    let source = if official {
                        text("官方剧本", "官方劇本", "Official scenario")
                    } else {
                        text("模组", "模組", "Mod")
                    };
                    view.actions.push((
                        format!("{title} · {} · {source}", entry.summary.version),
                        Action::Open(entry.summary.root.clone()),
                    ));
                    let label = if official {
                        text(
                            "从剧本创建模组",
                            "從劇本建立模組",
                            "Create a mod from scenario",
                        )
                    } else {
                        text("编辑模组", "編輯模組", "Edit mod")
                    };
                    view.actions.push((
                        format!("{label} · {title} · {}", entry.summary.version),
                        Action::Edit(Some(entry.summary.root.clone()), official),
                    ));
                }
                view.actions
                    .push((text("重新扫描", "重新掃描", "Rescan"), Action::Rescan));
                if self.storage.is_some() {
                    for slot in Slot::ALL {
                        view.controls.push((
                            format!(
                                "{} {}",
                                text("读取槽位", "讀取欄位", "Load slot"),
                                slot.number()
                            ),
                            Action::LoadSlot(slot),
                        ));
                    }
                }
            }
            Page::Loading => {
                view.lines
                    .push(text("正在加载内容…", "正在載入內容…", "Loading content…"));
                view.actions
                    .push((text("取消", "取消", "Cancel"), Action::Cancel));
            }
            Page::InSession => {
                if let Some(active) = &self.active {
                    let session = active.session.snapshot();
                    let message = |key: &str| {
                        let resolved = active.scenario.text(&self.language, key).map(str::to_owned);
                        match resolved {
                            Some(message) => message,
                            None => {
                                if self
                                    .unresolved_keys
                                    .borrow_mut()
                                    .insert((active.scenario.id.clone(), key.to_owned()))
                                {
                                    eprintln!(
                                        "unresolved scenario message key {:?} in {}",
                                        key, active.scenario.id
                                    );
                                }
                                key.to_owned()
                            }
                        }
                    };
                    view.title = message(&active.scenario.title_key);
                    if !active.scenario.scene.objects.is_empty() {
                        view.scene = Some(active.scenario.scene.clone());
                    }
                    view.clock = self.clock_text();
                    let ended = matches!(session.phase, Phase::Ended { .. });
                    let history = if ended { HISTORY_PAGE_SIZE } else { 7 };
                    let skip = if ended {
                        self.history_page.saturating_mul(HISTORY_PAGE_SIZE)
                    } else {
                        0
                    };
                    view.lines.extend(
                        session
                            .timeline
                            .iter()
                            .rev()
                            .skip(skip)
                            .take(history)
                            .rev()
                            .map(|moment| {
                                format!(
                                    "{} · {}",
                                    format_minute(ui_locale, moment.minute),
                                    message(&moment.key)
                                )
                            }),
                    );
                    match &session.phase {
                        Phase::Running => {
                            if let Some(minute) = active.session.next_event_minute() {
                                view.actions.push((
                                    text("推进到下一事件", "推進至下一事件", "Next event"),
                                    Action::Advance(minute),
                                ));
                            }
                        }
                        Phase::AwaitingChoice {
                            instance,
                            choice,
                            options,
                        } => {
                            view.lines.push(message(&choice_key(choice)));
                            view.actions.extend(options.iter().map(|option| {
                                (
                                    message(&option_key(option)),
                                    Action::Choose(*instance, option.clone()),
                                )
                            }));
                        }
                        Phase::Ended { key } => {
                            view.lines.push(message(key));
                            if skip > 0 {
                                view.controls.push((
                                    text("较新记录", "較新紀錄", "Newer entries"),
                                    Action::NewerHistory,
                                ));
                            }
                            if session.timeline.len() > skip.saturating_add(history) {
                                view.controls.push((
                                    text("较早记录", "較早紀錄", "Older entries"),
                                    Action::OlderHistory,
                                ));
                            }
                        }
                    }
                    if let Some(notice) = &self.notice {
                        view.lines.push(notice.clone());
                    }
                    if self.pending.is_some() {
                        view.lines.push(text(
                            "正在处理存档…",
                            "正在處理存檔…",
                            "Working with save slot…",
                        ));
                        view.actions.clear();
                        return view;
                    }
                    if let Some(confirmation) = &self.confirmation {
                        let label = if let Some(previous) = &confirmation.previous {
                            format!(
                                "{} {} · {} {}",
                                text("确认覆盖槽位", "確認覆寫欄位", "Overwrite slot"),
                                confirmation.slot.number(),
                                previous.identity.id,
                                previous.identity.version
                            )
                        } else {
                            format!(
                                "{} {}",
                                text("确认保存到槽位", "確認儲存至欄位", "Confirm save to slot"),
                                confirmation.slot.number()
                            )
                        };
                        view.actions.clear();
                        view.actions.push((label, Action::ConfirmSave));
                        view.actions
                            .push((text("取消", "取消", "Cancel"), Action::CancelSave));
                        return view;
                    }
                    if session.phase == Phase::Running {
                        let toggle = if self.clock.paused() {
                            text("继续时间", "繼續時間", "Resume time")
                        } else {
                            text("暂停时间", "暫停時間", "Pause time")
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
                        if self.clock.paused() {
                            view.fast_forward = Some((
                                text("模拟分钟", "模擬分鐘", "Simulation minute"),
                                text("快进", "快轉", "Fast-forward"),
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
                    if !self.previewing && self.storage.is_some() {
                        view.controls.extend(Slot::ALL.map(|slot| {
                            (
                                format!(
                                    "{} {}",
                                    text("存到槽位", "儲存至欄位", "Save to slot"),
                                    slot.number()
                                ),
                                Action::InspectSave(slot),
                            )
                        }));
                    }
                    if self.previewing {
                        view.controls.push((
                            text("调试控制台", "除錯主控台", "Debug console"),
                            Action::ToggleConsole,
                        ));
                        if self.console_open {
                            view.lines.extend(self.trace.iter().cloned());
                        }
                    }
                }
                let label = if self.previewing {
                    text("回到工坊", "返回工坊", "Back to workshop")
                } else {
                    text("返回内容列表", "返回內容列表", "Back to content list")
                };
                view.actions.push((label, Action::Exit));
            }
            Page::Workshop => {}
        }
        view
    }
}

fn format_minute(locale: UiLocale, minute: Minute) -> String {
    let day = locale.label("日序", "日序", "Day");
    let minutes = minute.0;
    format!(
        "{day} {} · {:02}:{:02}",
        minutes / 1_440 + 1,
        minutes % 1_440 / 60,
        minutes % 60
    )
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

fn load_selected(path: &Path, identity: Option<(&Id, &str)>) -> Result<Scenario, String> {
    let scenario = load(path).map_err(|error| error.to_string())?;
    if let Some((id, version)) = identity
        && (id != &scenario.id || version != scenario.version)
    {
        return Err(format!("剧本身份已变更，请重新扫描 {}", path.display()));
    }
    Ok(scenario)
}

fn scan_catalog(source: &LocalScenarios, refreshed: bool, known: &[PathBuf]) -> Loaded {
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
                let scenario = load_selected(&summary.root, Some((&summary.id, &summary.version)))?;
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
    mut request: ResMut<EditorRequest>,
    page: Res<State<Page>>,
    mut next: ResMut<NextState<Page>>,
) {
    match *page.get() {
        Page::Workshop => {
            if let Some(scenario) = request.prepared_preview.take() {
                host.console_open = request.console_open;
                request.diagnostic = host.preview_prepared(scenario, &mut next).err();
            }
        }
        Page::InSession if host.previewing => request.console_open = host.console_open,
        Page::Menu
            if request.rescan
                && host.pending.is_none()
                && matches!(*next, NextState::Unchanged) =>
        {
            request.rescan = false;
            host.handle(&Action::Rescan, Page::Menu, &mut next);
        }
        _ => {}
    }
    if std::mem::take(&mut host.trace_changed) {
        request.trace_lines = host.trace.iter().cloned().collect();
    }
    request.preview_active = host.previewing;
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
    mut request: ResMut<EditorRequest>,
    mut next: ResMut<NextState<Page>>,
) {
    if let Some(page) = host.finish_pending() {
        if page == Page::Workshop {
            request.diagnostic = host.error.take();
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
