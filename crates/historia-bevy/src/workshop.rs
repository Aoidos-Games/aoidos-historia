//! 提供内置剧本包编辑器的界面、输入和场景预览。

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread;

use bevy::prelude::*;
use bevy::text::EditableText;
use bevy::ui_widgets::{Activate, Button, observe};
use historia_luau::{Placement, Prefab, Scenario, Scene};
use historia_workshop::{Draft, ferry_scene, village_scene};

use crate::handoff::{PreviewStatus, WorkshopCommand, WorkshopFeedback, WorkshopOpen};
use crate::navigation::{Page, WorkshopOpenRequest};
use crate::session_host::{Host, UiLocale};

mod console;
mod source;
mod ui;

use source::{SourceCandidate, SourceStatus, SourceWatch, WorkFailure, WorkResult};
#[cfg(test)]
use ui::fields;
use ui::render;

#[cfg(test)]
mod tests;

#[derive(Component)]
struct EditorRoot;

#[derive(Component)]
struct EditorScroll;

#[derive(Component)]
struct EditorAction(Action);

#[derive(Component)]
struct EditorField(Field);

#[derive(Clone, Copy)]
enum Field {
    Id,
    Version,
    Title,
    Opening,
    LeftOption,
    RightOption,
    LeftEnding,
    RightEnding,
}

#[derive(Clone)]
enum Action {
    SelectPrefab(Prefab),
    SelectLayout(Layout),
    Cell(u8, u8),
    ToggleErase,
    Undo,
    Save,
    Preview,
    ToggleConsole,
    ValidateSource,
    Back,
}

#[derive(Clone, Copy)]
enum Layout {
    Ferry,
    Village,
}

#[derive(Default, Resource)]
struct EditorInput(Option<Action>);

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum OpenState {
    #[default]
    Ready,
    Loading,
    Failed,
}

#[derive(Resource)]
struct Editor {
    draft: Draft,
    open_state: OpenState,
    scroll: Vec2,
    prefab: Prefab,
    erase: bool,
    undo: Vec<Scene>,
    source: Option<SourceWatch>,
    changed: bool,
    revision: u64,
    draft_revision: u64,
    published_revision: Option<u64>,
    published_path: Option<PathBuf>,
    pending_job: Option<EditorJob>,
}

enum PendingWork<T> {
    CheckingSource,
    Running {
        revision: u64,
        receiver: Mutex<Receiver<WorkResult<T>>>,
    },
}

enum EditorJob {
    Publish(PendingWork<PathBuf>),
    Preview(PendingWork<Arc<Scenario>>),
}

enum PollOutcome<T> {
    Pending,
    Stale,
    Disconnected,
    SourceChanged,
    Completed(Result<T, WorkFailure>),
}

impl Default for Editor {
    fn default() -> Self {
        Self {
            draft: Draft::default(),
            open_state: OpenState::Ready,
            scroll: Vec2::ZERO,
            prefab: Prefab::Building,
            erase: false,
            undo: Vec::new(),
            source: None,
            changed: true,
            revision: 0,
            draft_revision: 0,
            published_revision: None,
            published_path: None,
            pending_job: None,
        }
    }
}

impl Editor {
    fn is_ready(&self) -> bool {
        self.open_state == OpenState::Ready
    }

    fn is_loading_source(&self) -> bool {
        self.open_state == OpenState::Loading
    }

    fn busy(&self) -> bool {
        self.pending_job.is_some()
    }

    fn is_publishing(&self) -> bool {
        matches!(self.pending_job, Some(EditorJob::Publish(_)))
    }

    fn is_running_job(&self) -> bool {
        matches!(
            self.pending_job,
            Some(
                EditorJob::Publish(PendingWork::Running { .. })
                    | EditorJob::Preview(PendingWork::Running { .. })
            )
        )
    }

    fn invalidate_view(&mut self) {
        self.changed = true;
        self.revision = self.revision.wrapping_add(1);
    }
}

pub(super) struct WorkshopPlugin;

impl Plugin for WorkshopPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<WorkshopOpen>()
            .init_resource::<WorkshopCommand>()
            .init_resource::<PreviewStatus>()
            .init_resource::<WorkshopFeedback>()
            .init_resource::<EditorInput>()
            .add_systems(OnEnter(Page::Workshop), enter)
            .add_systems(OnExit(Page::Workshop), leave)
            .add_systems(
                Update,
                // 先接收输入，再应用后台结果；控制台更新不会重建正在编辑的字段。
                (
                    sync_editor_fields,
                    apply_action,
                    poll_source,
                    poll_job,
                    render,
                    console::update,
                )
                    .chain()
                    .run_if(in_state(Page::Workshop)),
            )
            .add_systems(Update, poll_source.run_if(watch_in_preview));
    }
}

fn watch_in_preview(page: Res<State<Page>>, preview: Res<PreviewStatus>) -> bool {
    preview.active && matches!(*page.get(), Page::Loading | Page::InSession)
}

fn enter(
    mut commands: Commands,
    mut existing: Option<ResMut<Editor>>,
    mut open_request: ResMut<WorkshopOpen>,
    mut command: ResMut<WorkshopCommand>,
    mut preview: ResMut<PreviewStatus>,
    mut feedback: ResMut<WorkshopFeedback>,
) {
    if !std::mem::take(&mut open_request.fresh)
        && let Some(editor) = existing.as_deref_mut()
    {
        if let Some(source) = &mut editor.source {
            source.watch_on_resume();
        }
        return;
    }
    command.prepared_preview = None;
    preview.trace_lines.clear();
    feedback.reset();
    let editor = Editor {
        open_state: if open_request.open.is_some() {
            OpenState::Loading
        } else {
            OpenState::Ready
        },
        source: open_request
            .open
            .clone()
            .map(|path| SourceWatch::new(path, open_request.scene.clone())),
        ..default()
    };
    if let Some(existing) = existing.as_deref_mut() {
        *existing = editor;
    } else {
        commands.insert_resource(editor);
    }
}

fn leave(
    mut input: ResMut<EditorInput>,
    mut editor: Option<ResMut<Editor>>,
    roots: Query<Entity, With<EditorRoot>>,
    scroll: Query<&ScrollPosition, With<EditorScroll>>,
    mut commands: Commands,
) {
    input.0 = None;
    if let Some(editor) = editor.as_deref_mut()
        && let Ok(scroll) = scroll.single()
    {
        editor.scroll = scroll.0;
    }
    for root in &roots {
        commands.entity(root).despawn();
    }
}

fn enqueue_action(
    activate: On<Activate>,
    actions: Query<&EditorAction>,
    mut input: ResMut<EditorInput>,
) {
    if input.0.is_none()
        && let Ok(action) = actions.get(activate.entity)
    {
        input.0 = Some(action.0.clone());
    }
}

fn sync_editor_fields(
    mut editor: Option<ResMut<Editor>>,
    fields: Query<(&EditorField, &EditableText)>,
) {
    let Some(editor) = editor.as_deref_mut() else {
        return;
    };
    if editor.busy() {
        return;
    }
    for (field, input) in &fields {
        let value = input.value().to_string();
        let changed = {
            let draft_value = field_value_mut(&mut editor.draft, field.0);
            if *draft_value != value {
                *draft_value = value;
                true
            } else {
                false
            }
        };
        if changed {
            touch_draft(editor);
        }
    }
}

fn apply_action(
    mut input: ResMut<EditorInput>,
    mut editor: Option<ResMut<Editor>>,
    host: NonSend<Host>,
    open_request: Res<WorkshopOpen>,
    mut command: ResMut<WorkshopCommand>,
    mut feedback: ResMut<WorkshopFeedback>,
    mut next: ResMut<NextState<Page>>,
) {
    let Some(action) = input.0.take() else {
        return;
    };
    let Some(editor) = editor.as_deref_mut() else {
        return;
    };
    match action {
        Action::ToggleConsole => {
            feedback.toggle_console();
            return;
        }
        Action::ValidateSource if !editor.busy() => {
            if let Some(source) = &mut editor.source {
                source.request_check();
            }
            return;
        }
        Action::Back if !editor.is_publishing() => {
            editor.pending_job = None;
            command.prepared_preview = None;
            next.set(Page::Menu);
        }
        _ if editor.busy() || !editor.is_ready() => return,
        Action::SelectPrefab(prefab) => {
            editor.prefab = prefab;
            editor.erase = false;
        }
        Action::SelectLayout(layout) => {
            let scene = match layout {
                Layout::Ferry => ferry_scene(),
                Layout::Village => village_scene(),
            };
            apply_layout(editor, scene);
        }
        Action::Cell(x, y) => apply_cell(editor, x, y),
        Action::ToggleErase => editor.erase = !editor.erase,
        Action::Undo => {
            undo_scene(editor);
        }
        Action::Save => {
            feedback.clear_diagnostic();
            if let Some(source) = &mut editor.source {
                source.request_check();
                editor.pending_job = Some(EditorJob::Publish(PendingWork::CheckingSource));
            } else {
                prepare_publish(editor, &open_request, &mut feedback, None, host.ui_locale());
            }
        }
        Action::Preview => {
            feedback.clear_diagnostic();
            if let Some(source) = &mut editor.source {
                source.request_check();
                editor.pending_job = Some(EditorJob::Preview(PendingWork::CheckingSource));
            } else {
                prepare_preview(editor, &mut feedback, None, host.ui_locale());
            }
        }
        Action::Back | Action::ValidateSource => {}
    }
    editor.invalidate_view();
}

fn poll_source(
    mut editor: Option<ResMut<Editor>>,
    host: NonSend<Host>,
    open_request: Res<WorkshopOpen>,
    mut feedback: ResMut<WorkshopFeedback>,
) {
    let Some(editor) = editor.as_deref_mut() else {
        return;
    };
    if editor.is_running_job() {
        return;
    }
    let Some(source) = &mut editor.source else {
        return;
    };
    if !source.poll() {
        return;
    }
    if editor.open_state != OpenState::Ready {
        if let Some(opened) = &source.opened {
            editor.draft = opened.clone();
            if open_request.copy {
                editor.draft.id = format!("{}-copy", editor.draft.id);
            } else {
                editor.published_revision = Some(editor.draft_revision);
                editor.published_path = Some(source.path.clone());
            }
            editor.open_state = OpenState::Ready;
            editor.invalidate_view();
        } else {
            editor.open_state = OpenState::Failed;
            feedback.set_console_open(true);
        }
    }
    let locale = host.ui_locale();
    match editor.pending_job {
        Some(EditorJob::Preview(PendingWork::CheckingSource)) => {
            if let Some(preview) = editor.source.as_ref().and_then(SourceWatch::candidate) {
                prepare_preview(editor, &mut feedback, Some(preview), locale);
            } else {
                editor.pending_job = None;
                feedback.set_console_open(true);
                feedback.set_diagnostic(locale.label(
                    "没有可用于试玩的来源快照",
                    "沒有可供試玩的來源快照",
                    "No verified source is available for preview.",
                ));
            }
            editor.invalidate_view();
        }
        Some(EditorJob::Publish(PendingWork::CheckingSource)) => {
            if let Some(candidate) = editor
                .source
                .as_ref()
                .filter(|source| source.status == SourceStatus::Valid)
                .and_then(SourceWatch::candidate)
            {
                prepare_publish(
                    editor,
                    &open_request,
                    &mut feedback,
                    Some(candidate),
                    locale,
                );
            } else {
                editor.pending_job = None;
                feedback.set_console_open(true);
                feedback.set_diagnostic(locale.label(
                    "来源校验失败，无法发布",
                    "來源驗證失敗，無法發布",
                    "Publishing requires a verified source.",
                ));
            }
            editor.invalidate_view();
        }
        _ => {}
    }
}

fn poll_pending_work<T>(work: &mut PendingWork<T>, draft_revision: u64) -> PollOutcome<T> {
    let PendingWork::Running { revision, receiver } = work else {
        return PollOutcome::Pending;
    };
    let received = match receiver.get_mut() {
        Ok(receiver) => receiver.try_recv(),
        Err(_) => Err(TryRecvError::Disconnected),
    };
    if matches!(received, Err(TryRecvError::Empty)) {
        return PollOutcome::Pending;
    }
    if *revision != draft_revision {
        return PollOutcome::Stale;
    }
    match received {
        Ok(WorkResult::Complete(result)) => PollOutcome::Completed(result),
        Ok(WorkResult::SourceChanged) => PollOutcome::SourceChanged,
        Err(_) => PollOutcome::Disconnected,
    }
}

fn poll_job(
    mut editor: Option<ResMut<Editor>>,
    host: NonSend<Host>,
    mut command: ResMut<WorkshopCommand>,
    mut feedback: ResMut<WorkshopFeedback>,
) {
    let Some(editor) = editor.as_deref_mut() else {
        return;
    };
    let Some(mut job) = editor.pending_job.take() else {
        return;
    };
    let draft_revision = editor.draft_revision;
    let locale = host.ui_locale();
    match &mut job {
        EditorJob::Preview(work) => match poll_pending_work(work, draft_revision) {
            PollOutcome::Pending => {
                editor.pending_job = Some(job);
                return;
            }
            PollOutcome::Stale => {
                feedback.set_diagnostic(locale.label(
                    "准备试玩期间草稿发生变化，已保留当前编辑",
                    "準備試玩期間草稿已變更，已保留目前的編輯",
                    "The draft changed while preparing the preview. Your edits were kept.",
                ));
            }
            PollOutcome::SourceChanged => {
                if let Some(source) = &mut editor.source {
                    source.request_check();
                    editor.pending_job = Some(EditorJob::Preview(PendingWork::CheckingSource));
                }
            }
            PollOutcome::Completed(Ok(scenario)) => {
                command.prepared_preview = Some(scenario);
            }
            PollOutcome::Disconnected => {
                tracing::warn!("workshop preview worker exited");
                feedback.set_console_open(true);
                feedback.set_diagnostic(locale.label(
                    "后台试玩准备任务意外退出",
                    "背景試玩準備工作意外結束",
                    "Background preview preparation stopped unexpectedly.",
                ));
            }
            PollOutcome::Completed(Err(error)) => report_work_failure(
                &mut feedback,
                locale,
                locale.label(
                    "无法准备试玩",
                    "無法準備試玩",
                    "Could not prepare the preview",
                ),
                error,
            ),
        },
        EditorJob::Publish(work) => match poll_pending_work(work, draft_revision) {
            PollOutcome::Pending => {
                editor.pending_job = Some(job);
                return;
            }
            PollOutcome::Stale => {
                feedback.set_diagnostic(locale.label(
                    "保存期间草稿发生变化，已保留当前编辑",
                    "儲存期間草稿已變更，已保留目前的編輯",
                    "The draft changed while saving. Your edits were kept.",
                ));
            }
            PollOutcome::SourceChanged => {
                if let Some(source) = &mut editor.source {
                    source.request_check();
                    editor.pending_job = Some(EditorJob::Publish(PendingWork::CheckingSource));
                }
            }
            PollOutcome::Completed(Ok(path)) => {
                feedback.clear_diagnostic();
                command.rescan = true;
                editor.published_revision = Some(editor.draft_revision);
                editor.published_path = Some(path);
            }
            PollOutcome::Disconnected => {
                tracing::warn!("workshop save worker exited");
                feedback.set_console_open(true);
                feedback.set_diagnostic(locale.label(
                    "后台保存任务意外退出",
                    "背景儲存工作意外結束",
                    "Background save stopped unexpectedly.",
                ));
            }
            PollOutcome::Completed(Err(error)) => report_work_failure(
                &mut feedback,
                locale,
                locale.label("模组保存失败", "模組儲存失敗", "Could not save the mod"),
                error,
            ),
        },
    }
    editor.invalidate_view();
}

fn prepare_preview(
    editor: &mut Editor,
    feedback: &mut WorkshopFeedback,
    source: Option<SourceCandidate>,
    locale: UiLocale,
) {
    let draft = editor.draft.clone();
    let (sender, receiver) = mpsc::channel();
    match thread::Builder::new()
        .name("historia-workshop-preview".to_owned())
        .spawn(move || {
            let result = match source {
                Some(source) => source.preview(&draft),
                None => WorkResult::Complete(draft.prepare_preview().map_err(WorkFailure::from)),
            };
            let _ = sender.send(result);
        }) {
        Ok(_) => {
            editor.pending_job = Some(EditorJob::Preview(PendingWork::Running {
                revision: editor.draft_revision,
                receiver: Mutex::new(receiver),
            }));
        }
        Err(error) => {
            editor.pending_job = None;
            report_job_error(
                feedback,
                locale.label(
                    "无法启动试玩准备",
                    "無法啟動試玩準備",
                    "Could not start preview preparation",
                ),
                &error,
            );
        }
    }
}

fn prepare_publish(
    editor: &mut Editor,
    open_request: &WorkshopOpenRequest,
    feedback: &mut WorkshopFeedback,
    source: Option<SourceCandidate>,
    locale: UiLocale,
) {
    editor.pending_job = None;
    let Some(catalog) = open_request.catalog.clone() else {
        feedback.set_diagnostic(locale.label(
            "未配置模组目录",
            "尚未設定模組目錄",
            "The mod directory is not configured.",
        ));
        return;
    };
    if editor.published_revision == Some(editor.draft_revision) {
        feedback.set_diagnostic(locale.label(
            "模组已保存",
            "模組已儲存",
            "The mod is already saved.",
        ));
        return;
    }
    let draft = editor.draft.clone();
    let official = open_request.official_catalog.clone();
    let (sender, receiver) = mpsc::channel();
    match thread::Builder::new()
        .name("historia-workshop-publish".to_owned())
        .spawn(move || {
            let result = match source {
                Some(source) => source.publish(&draft, &catalog, official.as_deref()),
                None => WorkResult::Complete(
                    draft
                        .publish_with_official(&catalog, official.as_deref())
                        .map_err(WorkFailure::from),
                ),
            };
            let _ = sender.send(result);
        }) {
        Ok(_) => {
            editor.pending_job = Some(EditorJob::Publish(PendingWork::Running {
                revision: editor.draft_revision,
                receiver: Mutex::new(receiver),
            }));
        }
        Err(error) => {
            report_job_error(
                feedback,
                locale.label(
                    "无法启动后台保存",
                    "無法啟動背景儲存",
                    "Could not start the background save",
                ),
                &error,
            );
        }
    }
}

fn report_work_failure(
    feedback: &mut WorkshopFeedback,
    locale: UiLocale,
    label: String,
    error: WorkFailure,
) {
    match error {
        WorkFailure::DestinationExists(path) => {
            tracing::warn!(path = %path.display(), "workshop destination version already exists");
            let message = locale.label(
                "目标版本已存在",
                "目標版本已存在",
                "The target version already exists",
            );
            feedback.set_console_open(true);
            feedback.set_diagnostic(format!("{message} · {}", path.display()));
        }
        WorkFailure::Detail(error) => report_job_error(feedback, label, &error),
    }
}

fn report_job_error(
    feedback: &mut WorkshopFeedback,
    label: String,
    error: &impl std::fmt::Display,
) {
    tracing::warn!(%error, "workshop editor job failed");
    feedback.set_console_open(true);
    feedback.set_diagnostic(format!("{label}\n{error}"));
}

fn apply_layout(editor: &mut Editor, scene: Scene) {
    if editor.draft.scene != scene {
        push_undo(editor);
        editor.draft.scene = scene;
        touch_draft(editor);
    }
}

fn apply_cell(editor: &mut Editor, x: u8, y: u8) {
    let index = editor
        .draft
        .scene
        .objects
        .iter()
        .position(|item| item.x == x && item.y == y);
    if editor.erase {
        if let Some(index) = index {
            push_undo(editor);
            editor.draft.scene.objects.remove(index);
            touch_draft(editor);
        }
    } else {
        let placement = Placement {
            kind: editor.prefab,
            x,
            y,
        };
        if let Some(index) = index {
            if editor.draft.scene.objects[index] != placement {
                push_undo(editor);
                editor.draft.scene.objects[index] = placement;
                touch_draft(editor);
            }
        } else {
            push_undo(editor);
            editor.draft.scene.objects.push(placement);
            touch_draft(editor);
        }
    }
}

fn undo_scene(editor: &mut Editor) {
    if let Some(scene) = editor.undo.pop()
        && editor.draft.scene != scene
    {
        editor.draft.scene = scene;
        touch_draft(editor);
    }
}

fn touch_draft(editor: &mut Editor) {
    editor.draft_revision = editor.draft_revision.wrapping_add(1);
    editor.published_revision = None;
    editor.published_path = None;
}

fn field_value_mut(draft: &mut Draft, field: Field) -> &mut String {
    match field {
        Field::Id => &mut draft.id,
        Field::Version => &mut draft.version,
        Field::Title => &mut draft.title,
        Field::Opening => &mut draft.opening,
        Field::LeftOption => &mut draft.left_option,
        Field::RightOption => &mut draft.right_option,
        Field::LeftEnding => &mut draft.left_ending,
        Field::RightEnding => &mut draft.right_ending,
    }
}

fn push_undo(editor: &mut Editor) {
    editor.undo.push(editor.draft.scene.clone());
    if editor.undo.len() > 64 {
        editor.undo.remove(0);
    }
}

fn add_button(
    parent: &mut ChildSpawnerCommands,
    label: String,
    action: Action,
    color: Color,
    locale: UiLocale,
) {
    parent
        .spawn((
            Button,
            EditorAction(action),
            observe(enqueue_action),
            Node {
                align_self: AlignSelf::FlexStart,
                flex_shrink: 0.0,
                min_width: Val::Px(56.0),
                padding: UiRect::axes(Val::Px(10.0), Val::Px(5.0)),
                ..default()
            },
            BackgroundColor(color),
        ))
        .with_child((
            Text::new(label),
            crate::theme::text_style(15.0, locale),
            TextColor(Color::WHITE),
        ));
}
