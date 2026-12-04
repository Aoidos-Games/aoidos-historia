//! 提供内置剧本包编辑器的界面、输入和场景预览。

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, Mutex};
use std::thread;

use bevy::input_focus::tab_navigation::TabIndex;
use bevy::prelude::*;
use bevy::text::EditableText;
use bevy::ui_widgets::{Activate, Button, ScrollArea, TextInput, observe};
use historia_luau::Scenario;
use historia_luau::workshop::{Draft, Placement, Prefab, Scene};

use crate::session_host::Page;

mod console;
mod source;
mod visuals;

use source::{SourceCandidate, SourceStatus, SourceWatch, WorkResult};

#[cfg(test)]
mod tests;

#[derive(Default, Resource)]
pub(super) struct EditorRequest {
    pub catalog: Option<PathBuf>,
    pub official_catalog: Option<PathBuf>,
    pub open: Option<PathBuf>,
    pub copy: bool,
    pub fresh: bool,
    pub(super) prepared_preview: Option<Arc<Scenario>>,
    pub(super) preview_active: bool,
    pub(super) console_open: bool,
    pub(super) trace_lines: Vec<String>,
    pub rescan: bool,
    pub diagnostic: Option<String>,
}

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

#[derive(Resource)]
struct Editor {
    draft: Draft,
    open_failed: bool,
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
    pending_publish: Option<PublishPreparation>,
    pending_preview: Option<PreviewPreparation>,
}

enum PublishPreparation {
    CheckingSource,
    Writing {
        revision: u64,
        receiver: Mutex<Receiver<WorkResult<PathBuf>>>,
    },
}

enum PreviewPreparation {
    CheckingSource,
    Building {
        revision: u64,
        receiver: Mutex<Receiver<WorkResult<Arc<Scenario>>>>,
    },
}

impl Default for Editor {
    fn default() -> Self {
        Self {
            draft: Draft::default(),
            open_failed: false,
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
            pending_publish: None,
            pending_preview: None,
        }
    }
}

impl Editor {
    fn busy(&self) -> bool {
        self.pending_publish.is_some() || self.pending_preview.is_some()
    }

    fn invalidate_view(&mut self) {
        self.changed = true;
        self.revision = self.revision.wrapping_add(1);
    }
}

pub(super) struct WorkshopPlugin;

impl Plugin for WorkshopPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<EditorRequest>()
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
                    poll_publish,
                    poll_preview,
                    render,
                    console::update,
                )
                    .chain()
                    .run_if(in_state(Page::Workshop)),
            )
            .add_systems(Update, poll_source.run_if(watch_in_preview));
    }
}

fn watch_in_preview(page: Res<State<Page>>, request: Res<EditorRequest>) -> bool {
    request.preview_active && matches!(*page.get(), Page::Loading | Page::InSession)
}

fn enter(
    mut commands: Commands,
    mut existing: Option<ResMut<Editor>>,
    mut request: ResMut<EditorRequest>,
) {
    if !std::mem::take(&mut request.fresh)
        && let Some(editor) = existing.as_deref_mut()
    {
        if let Some(source) = &mut editor.source {
            source.watch_on_resume();
        }
        return;
    }
    request.prepared_preview = None;
    request.console_open = false;
    request.trace_lines.clear();
    request.diagnostic = None;
    let editor = Editor {
        open_failed: request.open.is_some(),
        source: request.open.clone().map(SourceWatch::new),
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
    mut request: ResMut<EditorRequest>,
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
            request.console_open = !request.console_open;
            return;
        }
        Action::ValidateSource if !editor.busy() => {
            if let Some(source) = &mut editor.source {
                source.request_check();
            }
            return;
        }
        Action::Back if editor.pending_publish.is_none() => {
            editor.pending_preview = None;
            request.prepared_preview = None;
            next.set(Page::Menu);
        }
        _ if editor.busy() || editor.open_failed => return,
        Action::SelectPrefab(prefab) => {
            editor.prefab = prefab;
            editor.erase = false;
        }
        Action::SelectLayout(layout) => {
            let scene = match layout {
                Layout::Ferry => Scene::ferry(),
                Layout::Village => Scene::village(),
            };
            apply_layout(editor, scene);
        }
        Action::Cell(x, y) => apply_cell(editor, x, y),
        Action::ToggleErase => editor.erase = !editor.erase,
        Action::Undo => {
            undo_scene(editor);
        }
        Action::Save => {
            request.diagnostic = None;
            if let Some(source) = &mut editor.source {
                source.request_check();
                editor.pending_publish = Some(PublishPreparation::CheckingSource);
            } else {
                prepare_publish(editor, &mut request, None);
            }
        }
        Action::Preview => {
            request.diagnostic = None;
            if let Some(source) = &mut editor.source {
                source.request_check();
                editor.pending_preview = Some(PreviewPreparation::CheckingSource);
            } else {
                prepare_preview(editor, &mut request, None);
            }
        }
        Action::Back | Action::ValidateSource => {}
    }
    editor.invalidate_view();
}

fn poll_source(mut editor: Option<ResMut<Editor>>, mut request: ResMut<EditorRequest>) {
    let Some(editor) = editor.as_deref_mut() else {
        return;
    };
    if matches!(
        editor.pending_preview,
        Some(PreviewPreparation::Building { .. })
    ) || matches!(
        editor.pending_publish,
        Some(PublishPreparation::Writing { .. })
    ) {
        return;
    }
    let Some(source) = &mut editor.source else {
        return;
    };
    if !source.poll() {
        return;
    }
    if editor.open_failed {
        if let Some(opened) = &source.opened {
            editor.draft = opened.clone();
            if request.copy {
                editor.draft.id = format!("{}-copy", editor.draft.id);
            } else {
                editor.published_revision = Some(editor.draft_revision);
                editor.published_path = Some(source.path.clone());
            }
            editor.open_failed = false;
            editor.invalidate_view();
        } else {
            request.console_open = true;
        }
    }
    if matches!(
        editor.pending_preview,
        Some(PreviewPreparation::CheckingSource)
    ) {
        if let Some(preview) = editor.source.as_ref().and_then(SourceWatch::candidate) {
            prepare_preview(editor, &mut request, Some(preview));
        } else {
            editor.pending_preview = None;
            request.console_open = true;
            request.diagnostic =
                Some("没有可用于试玩的来源快照 / No verified source for preview".into());
        }
        editor.invalidate_view();
    } else if matches!(
        editor.pending_publish,
        Some(PublishPreparation::CheckingSource)
    ) {
        if let Some(candidate) = editor
            .source
            .as_ref()
            .filter(|source| source.status == SourceStatus::Valid)
            .and_then(SourceWatch::candidate)
        {
            prepare_publish(editor, &mut request, Some(candidate));
        } else {
            editor.pending_publish = None;
            request.console_open = true;
            request.diagnostic =
                Some("来源校验失败，无法发布 / Save requires a verified source".into());
        }
        editor.invalidate_view();
    }
}

fn prepare_preview(
    editor: &mut Editor,
    request: &mut EditorRequest,
    source: Option<SourceCandidate>,
) {
    let draft = editor.draft.clone();
    let (sender, receiver) = mpsc::channel();
    match thread::Builder::new()
        .name("historia-workshop-preview".to_owned())
        .spawn(move || {
            let result = match source {
                Some(source) => source.preview(&draft),
                None => {
                    WorkResult::Complete(draft.prepare_preview().map_err(|error| error.to_string()))
                }
            };
            let _ = sender.send(result);
        }) {
        Ok(_) => {
            editor.pending_preview = Some(PreviewPreparation::Building {
                revision: editor.draft_revision,
                receiver: Mutex::new(receiver),
            });
        }
        Err(error) => {
            editor.pending_preview = None;
            request.diagnostic = Some(format!(
                "无法启动试玩准备 / Could not prepare preview: {error}"
            ));
        }
    }
}

fn poll_preview(mut editor: Option<ResMut<Editor>>, mut request: ResMut<EditorRequest>) {
    let Some(editor) = editor.as_deref_mut() else {
        return;
    };
    let Some(PreviewPreparation::Building { revision, receiver }) = &mut editor.pending_preview
    else {
        return;
    };
    let received = match receiver.get_mut() {
        Ok(receiver) => receiver.try_recv(),
        Err(_) => Err(TryRecvError::Disconnected),
    };
    let result = match received {
        Ok(result) => result,
        Err(TryRecvError::Empty) => return,
        Err(TryRecvError::Disconnected) => {
            WorkResult::Complete(Err("后台试玩准备任务意外退出".to_owned()))
        }
    };
    let stale = *revision != editor.draft_revision;
    editor.pending_preview = None;
    if stale {
        request.diagnostic = Some("准备试玩期间草稿发生变化，已保留当前编辑".to_owned());
    } else {
        match result {
            WorkResult::Complete(Ok(scenario)) => {
                request.prepared_preview = Some(scenario);
            }
            WorkResult::Complete(Err(error)) => {
                request.console_open = true;
                request.diagnostic = Some(error);
            }
            WorkResult::SourceChanged => {
                if let Some(source) = &mut editor.source {
                    source.request_check();
                    editor.pending_preview = Some(PreviewPreparation::CheckingSource);
                }
            }
        }
    }
    editor.invalidate_view();
}

fn prepare_publish(
    editor: &mut Editor,
    request: &mut EditorRequest,
    source: Option<SourceCandidate>,
) {
    editor.pending_publish = None;
    let Some(catalog) = request.catalog.clone() else {
        request.diagnostic = Some("未配置模组目录 / Mod directory is not configured".into());
        return;
    };
    if editor.published_revision == Some(editor.draft_revision) {
        request.diagnostic = Some("模组已保存 / Mod already saved".into());
        return;
    }
    let draft = editor.draft.clone();
    let official = request.official_catalog.clone();
    let (sender, receiver) = mpsc::channel();
    match thread::Builder::new()
        .name("historia-workshop-publish".to_owned())
        .spawn(move || {
            let result = match source {
                Some(source) => source.publish(&draft, &catalog, official.as_deref()),
                None => WorkResult::Complete(
                    draft
                        .publish_with_official(&catalog, official.as_deref())
                        .map_err(|error| error.to_string()),
                ),
            };
            let _ = sender.send(result);
        }) {
        Ok(_) => {
            editor.pending_publish = Some(PublishPreparation::Writing {
                revision: editor.draft_revision,
                receiver: Mutex::new(receiver),
            });
        }
        Err(error) => {
            request.diagnostic = Some(format!(
                "无法启动后台保存 / Could not start background save: {error}"
            ));
        }
    }
}

fn poll_publish(mut editor: Option<ResMut<Editor>>, mut request: ResMut<EditorRequest>) {
    let Some(editor) = editor.as_deref_mut() else {
        return;
    };
    let Some(PublishPreparation::Writing { revision, receiver }) = &mut editor.pending_publish
    else {
        return;
    };
    let received = match receiver.get_mut() {
        Ok(receiver) => receiver.try_recv(),
        Err(_) => Err(TryRecvError::Disconnected),
    };
    let result = match received {
        Ok(result) => result,
        Err(TryRecvError::Disconnected) => {
            WorkResult::Complete(Err("后台保存任务意外退出".to_owned()))
        }
        Err(TryRecvError::Empty) => return,
    };
    let stale = *revision != editor.draft_revision;
    editor.pending_publish = None;
    if stale {
        request.diagnostic = Some("保存期间草稿发生变化，已保留当前编辑".to_owned());
    } else {
        match result {
            WorkResult::Complete(Ok(path)) => {
                request.diagnostic = None;
                request.rescan = true;
                editor.published_revision = Some(editor.draft_revision);
                editor.published_path = Some(path);
            }
            WorkResult::Complete(Err(error)) => request.diagnostic = Some(error),
            WorkResult::SourceChanged => {
                if let Some(source) = &mut editor.source {
                    source.request_check();
                    editor.pending_publish = Some(PublishPreparation::CheckingSource);
                }
            }
        }
    }
    editor.invalidate_view();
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

struct RenderedEditor {
    revision: u64,
    console_open: bool,
    diagnostic: Option<String>,
}

fn render(
    mut commands: Commands,
    mut editor: Option<ResMut<Editor>>,
    request: Res<EditorRequest>,
    roots: Query<Entity, With<EditorRoot>>,
    scroll: Query<&ScrollPosition, With<EditorScroll>>,
    mut rendered: Local<Option<RenderedEditor>>,
) {
    let Some(editor) = editor.as_deref_mut() else {
        return;
    };
    if !editor.changed
        && !roots.is_empty()
        && rendered.as_ref().is_some_and(|last| {
            last.revision == editor.revision
                && last.console_open == request.console_open
                && last.diagnostic == request.diagnostic
        })
    {
        return;
    }
    editor.changed = false;
    *rendered = Some(RenderedEditor {
        revision: editor.revision,
        console_open: request.console_open,
        diagnostic: request.diagnostic.clone(),
    });
    if let Ok(scroll) = scroll.single() {
        editor.scroll = scroll.0;
    }
    for root in &roots {
        commands.entity(root).despawn();
    }
    commands
        .spawn((
            EditorRoot,
            Node {
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                padding: UiRect::all(Val::Px(20.0)),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(8.0),
                ..default()
            },
            BackgroundColor(Color::srgb(0.12, 0.15, 0.14)),
        ))
        .with_children(|panel| {
            panel.spawn((
                Text::new("模组工坊  ·  Mod Workshop"),
                crate::ui::text_style(28.0),
                TextColor(Color::srgb(0.95, 0.86, 0.68)),
            ));
            panel
                .spawn(Node {
                    column_gap: Val::Px(8.0),
                    row_gap: Val::Px(4.0),
                    flex_wrap: FlexWrap::Wrap,
                    flex_shrink: 0.0,
                    ..default()
                })
                .with_children(|toolbar| spawn_toolbar(toolbar, editor, request.console_open));
            console::spawn(panel);
            if let Some(message) = &request.diagnostic
                && !request.console_open
            {
                panel.spawn((
                    Text::new(message.clone()),
                    crate::ui::text_style(14.0),
                    TextColor(Color::srgb(1.0, 0.57, 0.45)),
                ));
            } else if let Some(path) = &editor.published_path {
                panel.spawn((
                    Text::new(format!("已保存 · {}", path.display())),
                    crate::ui::text_style(14.0),
                    TextColor(Color::srgb(0.70, 0.88, 0.73)),
                ));
            }
            if !editor.open_failed {
                panel
                    .spawn((
                        EditorScroll,
                        ScrollArea,
                        ScrollPosition(editor.scroll),
                        Node {
                            flex_direction: FlexDirection::Column,
                            flex_grow: 1.0,
                            min_height: Val::Px(0.0),
                            row_gap: Val::Px(8.0),
                            overflow: Overflow::scroll_y(),
                            ..default()
                        },
                    ))
                    .with_children(|body| spawn_content(body, editor));
            }
        });
}

fn spawn_toolbar(toolbar: &mut ChildSpawnerCommands, editor: &Editor, console_open: bool) {
    if editor.busy() {
        toolbar.spawn((
            Text::new(if editor.pending_publish.is_some() {
                "保存中… / Saving…"
            } else {
                "正在准备试玩… / Preparing preview…"
            }),
            crate::ui::text_style(15.0),
            TextColor(Color::srgb(0.84, 0.77, 0.60)),
        ));
    } else if !editor.open_failed {
        add_button(
            toolbar,
            "保存 / Save".to_owned(),
            Action::Save,
            Color::srgb(0.25, 0.42, 0.32),
        );
        add_button(
            toolbar,
            "试玩 / Preview".to_owned(),
            Action::Preview,
            Color::srgb(0.23, 0.39, 0.49),
        );
    }
    add_button(
        toolbar,
        if console_open {
            "收起调试控制台 / Hide debug console"
        } else {
            "展开调试控制台 / Show debug console"
        }
        .to_owned(),
        Action::ToggleConsole,
        Color::srgb(0.27, 0.32, 0.38),
    );
    if editor.pending_publish.is_none() {
        add_button(
            toolbar,
            "返回 / Back".to_owned(),
            Action::Back,
            Color::srgb(0.34, 0.30, 0.27),
        );
    }
}

fn spawn_content(panel: &mut ChildSpawnerCommands, editor: &Editor) {
    panel.spawn((
        Text::new("故事 / Story"),
        crate::ui::text_style(19.0),
        TextColor(Color::WHITE),
    ));
    if !editor.draft.can_edit_story() {
        panel.spawn((
            Text::new("原有 Luau 规则随新版本保留。可在这里编辑模组信息和场景。"),
            crate::ui::text_style(14.0),
            TextColor(Color::srgb(0.84, 0.77, 0.60)),
        ));
    }
    for (field, label, value) in fields(&editor.draft) {
        if editor.busy() {
            panel.spawn((
                Text::new(format!("{label}: {value}")),
                crate::ui::text_style(15.0),
                TextColor(Color::WHITE),
            ));
            continue;
        }
        panel
            .spawn(Node {
                width: Val::Percent(100.0),
                flex_direction: FlexDirection::Row,
                column_gap: Val::Px(8.0),
                align_items: AlignItems::Center,
                flex_shrink: 0.0,
                ..default()
            })
            .with_children(|row| {
                row.spawn((
                    Text::new(label),
                    Node {
                        width: Val::Px(180.0),
                        ..default()
                    },
                    crate::ui::text_style(15.0),
                    TextColor(Color::WHITE),
                ));
                let mut input = EditableText::new(value);
                input.max_characters = Some(4096);
                row.spawn((
                    EditorField(field),
                    TextInput,
                    TabIndex(0),
                    input,
                    Node {
                        flex_grow: 1.0,
                        flex_basis: Val::Px(0.0),
                        min_width: Val::Px(0.0),
                        min_height: Val::Px(34.0),
                        padding: UiRect::axes(Val::Px(8.0), Val::Px(5.0)),
                        flex_shrink: 0.0,
                        ..default()
                    },
                    BackgroundColor(Color::srgb(0.23, 0.29, 0.27)),
                    crate::ui::text_style(15.0),
                    TextColor(Color::WHITE),
                ));
            });
    }
    if editor.busy() {
        return;
    }
    panel.spawn((
        Text::new("场景 / Scene"),
        crate::ui::text_style(19.0),
        TextColor(Color::WHITE),
    ));
    for prefab in [Prefab::Building, Prefab::Tree, Prefab::Wall, Prefab::Boat] {
        add_prefab_button(panel, prefab, editor.prefab == prefab);
    }
    add_button(
        panel,
        "摆渡口 / Ferry layout".to_owned(),
        Action::SelectLayout(Layout::Ferry),
        Color::srgb(0.24, 0.36, 0.40),
    );
    add_button(
        panel,
        "村庄 / Village layout".to_owned(),
        Action::SelectLayout(Layout::Village),
        Color::srgb(0.30, 0.37, 0.24),
    );
    add_button(
        panel,
        if editor.erase {
            "擦除：开启 / Erase: on"
        } else {
            "擦除模式 / Erase"
        }
        .to_owned(),
        Action::ToggleErase,
        Color::srgb(0.43, 0.26, 0.23),
    );
    add_button(
        panel,
        "撤销 / Undo".to_owned(),
        Action::Undo,
        Color::srgb(0.36, 0.30, 0.22),
    );
    // 网格按固定坐标映射到场景；图标、底色与运行时预览共用 visuals 模块。
    for y in 0..6 {
        panel
            .spawn(Node {
                flex_direction: FlexDirection::Row,
                column_gap: Val::Px(3.0),
                ..default()
            })
            .with_children(|cells| {
                for x in 0..8 {
                    let placement = editor
                        .draft
                        .scene
                        .objects
                        .iter()
                        .find(|item| item.x == x && item.y == y);
                    let (background, prefab) = placement
                        .map(|item| (visuals::prefab_color(item.kind), Some(item.kind)))
                        .unwrap_or((Color::srgb(0.20, 0.27, 0.26), None));
                    cells
                        .spawn((
                            Button,
                            EditorAction(Action::Cell(x, y)),
                            observe(enqueue_action),
                            Node {
                                width: Val::Px(48.0),
                                height: Val::Px(40.0),
                                justify_content: JustifyContent::Center,
                                align_items: AlignItems::Center,
                                flex_shrink: 0.0,
                                ..default()
                            },
                            BackgroundColor(background),
                        ))
                        .with_children(|tile| {
                            if let Some(prefab) = prefab {
                                visuals::spawn_prefab(tile, prefab);
                            } else {
                                tile.spawn((
                                    Text::new("·"),
                                    crate::ui::text_style(16.0),
                                    TextColor(Color::WHITE),
                                ));
                            }
                        });
                }
            });
    }
}

fn fields(draft: &Draft) -> impl Iterator<Item = (Field, &'static str, &str)> {
    [
        (Field::Id, "ID", draft.id.as_str()),
        (Field::Version, "Version", draft.version.as_str()),
        (Field::Title, "标题 / Title", draft.title.as_str()),
        (Field::Opening, "开场 / Opening", draft.opening.as_str()),
        (
            Field::LeftOption,
            "选择 A / Option A",
            draft.left_option.as_str(),
        ),
        (
            Field::RightOption,
            "选择 B / Option B",
            draft.right_option.as_str(),
        ),
        (
            Field::LeftEnding,
            "结局 A / Ending A",
            draft.left_ending.as_str(),
        ),
        (
            Field::RightEnding,
            "结局 B / Ending B",
            draft.right_ending.as_str(),
        ),
    ]
    .into_iter()
    .filter(|(field, ..)| {
        draft.can_edit_story() || matches!(field, Field::Id | Field::Version | Field::Title)
    })
}

fn add_button(parent: &mut ChildSpawnerCommands, label: String, action: Action, color: Color) {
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
            crate::ui::text_style(15.0),
            TextColor(Color::WHITE),
        ));
}

fn add_prefab_button(parent: &mut ChildSpawnerCommands, prefab: Prefab, selected: bool) {
    parent
        .spawn((
            Button,
            EditorAction(Action::SelectPrefab(prefab)),
            observe(enqueue_action),
            Node {
                width: Val::Px(190.0),
                min_height: Val::Px(44.0),
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                column_gap: Val::Px(8.0),
                padding: UiRect::axes(Val::Px(8.0), Val::Px(4.0)),
                flex_shrink: 0.0,
                ..default()
            },
            BackgroundColor(if selected {
                visuals::prefab_color(prefab)
            } else {
                Color::srgb(0.24, 0.28, 0.26)
            }),
        ))
        .with_children(|palette| {
            visuals::spawn_prefab(palette, prefab);
            palette.spawn((
                Text::new(visuals::prefab_name(prefab)),
                crate::ui::text_style(15.0),
                TextColor(Color::WHITE),
            ));
        });
}

pub(super) fn spawn_scene(parent: &mut ChildSpawnerCommands, scene: &Scene) {
    for y in 0..6 {
        parent
            .spawn(Node {
                flex_direction: FlexDirection::Row,
                column_gap: Val::Px(2.0),
                ..default()
            })
            .with_children(|cells| {
                for x in 0..8 {
                    let placement = scene.objects.iter().find(|item| item.x == x && item.y == y);
                    let (background, prefab) = placement
                        .map(|item| (visuals::prefab_color(item.kind), Some(item.kind)))
                        .unwrap_or((Color::srgb(0.20, 0.27, 0.26), None));
                    cells
                        .spawn((
                            Node {
                                width: Val::Px(32.0),
                                height: Val::Px(28.0),
                                justify_content: JustifyContent::Center,
                                align_items: AlignItems::Center,
                                ..default()
                            },
                            BackgroundColor(background),
                        ))
                        .with_children(|tile| {
                            if let Some(prefab) = prefab {
                                visuals::spawn_prefab(tile, prefab);
                            } else {
                                tile.spawn((
                                    Text::new("·"),
                                    crate::ui::text_style(13.0),
                                    TextColor(Color::WHITE),
                                ));
                            }
                        });
                }
            });
    }
}
