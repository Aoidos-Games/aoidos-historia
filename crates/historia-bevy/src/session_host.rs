//! 在主线程装配会话，在后台读取剧本目录，只发布当前请求的结果。

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;

use bevy::prelude::*;
use historia_core::{ChoiceInstance, Id, Intent, Phase, Session};
use historia_luau::workshop::Scene;
use historia_luau::{
    Scenario, ScenarioSummary, Script, choice_key, load, locale_preferences, option_key,
};

use crate::scenario_source::LocalScenarios;
use crate::workshop::EditorRequest;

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
    Advance,
    Choose(ChoiceInstance, Id),
    Edit(Option<PathBuf>, bool),
}

pub(super) struct View {
    pub title: String,
    pub lines: Vec<String>,
    pub actions: Vec<(String, Action)>,
    pub error: Option<String>,
    pub scene: Option<Scene>,
}

#[derive(Clone, Copy)]
pub(super) enum UiLocale {
    SimplifiedChinese,
    TraditionalChinese,
    English,
}

impl UiLocale {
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
        candidate: Result<Arc<Scenario>, String>,
        previous: Option<Arc<Scenario>>,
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
            unresolved_keys: RefCell::new(BTreeSet::new()),
        }
    }

    pub fn revision(&self) -> u64 {
        self.revision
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
        let result = match (page, action) {
            (Page::Menu, Action::Open(path)) => self.open(path.clone(), next),
            (Page::Menu, Action::Rescan) => self.scan(true, next),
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
            (Page::InSession, Action::Advance | Action::Choose(..)) => self.advance(action),
            _ => return,
        };
        self.error = result.err();
        self.revision = self.revision.wrapping_add(1);
    }

    fn after_preview(&mut self) -> Page {
        if std::mem::take(&mut self.previewing) {
            Page::Workshop
        } else {
            Page::Menu
        }
    }

    fn preview(&mut self, path: PathBuf, next: &mut NextState<Page>) -> Result<(), String> {
        self.start(next, move || {
            Ok(Loaded::Scenario {
                candidate: load_selected(&path, None).map(Arc::new),
                path,
                previous: None,
            })
        })?;
        self.previewing = true;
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
        next.set(Page::Loading);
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
                candidate,
                previous,
            } => {
                let active = match candidate.and_then(prepare) {
                    Ok(active) => active,
                    Err(error) => {
                        let Some(previous) = previous else {
                            return Err(error);
                        };
                        let active = prepare(previous)?;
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
                self.active = Some(active);
                if self.smoke {
                    self.advance(&Action::Advance)?;
                }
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
                self.after_preview()
            }
        })
    }

    fn advance(&mut self, action: &Action) -> Result<(), String> {
        let active = self.active.as_mut().ok_or("没有活动会话")?;
        let intent = match action {
            Action::Advance => {
                let minute = active.session.next_event_minute().ok_or("没有待处理事件")?;
                Intent::AdvanceTo(minute)
            }
            Action::Choose(instance, option) => Intent::Choose {
                instance: *instance,
                option: option.clone(),
            },
            _ => return Ok(()),
        };
        active
            .session
            .apply(intent, &mut active.script)
            .map_err(|error| error.to_string())
    }

    pub fn view(&self, page: Page) -> View {
        let ui_locale = UiLocale::for_language(&self.language);
        let text = |simplified: &str, traditional: &str, english: &str| {
            match ui_locale {
                UiLocale::SimplifiedChinese => simplified,
                UiLocale::TraditionalChinese => traditional,
                UiLocale::English => english,
            }
            .to_owned()
        };
        let mut view = View {
            title: text("往事录", "往事錄", "Aoidos Historia"),
            lines: Vec::new(),
            actions: Vec::new(),
            error: self.error.clone(),
            scene: None,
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
                    view.lines.push(format!(
                        "{} {}",
                        text("模拟分钟", "模擬分鐘", "Minute"),
                        session.minute.0
                    ));
                    view.lines.extend(
                        session.timeline.iter().rev().take(7).rev().map(|moment| {
                            format!("{} · {}", moment.minute.0, message(&moment.key))
                        }),
                    );
                    match &session.phase {
                        Phase::Running if active.session.next_event_minute().is_some() => {
                            view.actions.push((
                                text("推进到下一事件", "推進至下一事件", "Next event"),
                                Action::Advance,
                            ));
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
                        Phase::Ended { key } => view.lines.push(message(key)),
                        Phase::Running => {}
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

fn prepare(scenario: Arc<Scenario>) -> Result<Active, String> {
    let script = Script::new(&scenario).map_err(|error| error.to_string())?;
    let session = Session::new(scenario.world.clone()).map_err(|error| error.to_string())?;
    Ok(Active {
        scenario,
        script,
        session,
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
            if request.launched_preview.is_some()
                && let Some(path) = request.launched_preview.take()
            {
                request.diagnostic = host.preview(path, &mut next).err();
            }
        }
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
