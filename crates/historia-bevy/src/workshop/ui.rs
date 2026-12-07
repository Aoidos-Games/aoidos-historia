//! 模组工坊编辑器界面树构建与场景预览网格。

use bevy::input_focus::tab_navigation::TabIndex;
use bevy::prelude::*;
use bevy::text::EditableText;
use bevy::ui_widgets::{Button, ScrollArea, TextInput, observe};
use historia_luau::Prefab;
use historia_workshop::Draft;

use crate::handoff::WorkshopFeedback;
use crate::scene_view::{self, SceneGridStyle};
use crate::session_host::{Host, UiLocale};

use super::{
    Action, Editor, EditorAction, EditorField, EditorRoot, EditorScroll, Field, Layout, add_button,
    console, enqueue_action,
};

pub(super) struct RenderedEditor {
    revision: u64,
    locale: UiLocale,
    console_open: bool,
    diagnostic: Option<String>,
}

pub(super) fn render(
    mut commands: Commands,
    mut editor: Option<ResMut<Editor>>,
    feedback: Res<WorkshopFeedback>,
    host: NonSend<Host>,
    roots: Query<Entity, With<EditorRoot>>,
    scroll: Query<&ScrollPosition, With<EditorScroll>>,
    mut rendered: Local<Option<RenderedEditor>>,
) {
    let Some(editor) = editor.as_deref_mut() else {
        return;
    };
    let locale = host.ui_locale();
    let console_open = feedback.console_open();
    let diagnostic = feedback.diagnostic();
    if !editor.changed
        && !roots.is_empty()
        && rendered.as_ref().is_some_and(|last| {
            last.revision == editor.revision
                && last.locale == locale
                && last.console_open == console_open
                && last.diagnostic.as_deref() == diagnostic
        })
    {
        return;
    }
    editor.changed = false;
    *rendered = Some(RenderedEditor {
        revision: editor.revision,
        locale,
        console_open,
        diagnostic: diagnostic.map(str::to_owned),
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
                Text::new(locale.label("模组工坊", "模組工坊", "Mod Workshop")),
                crate::theme::text_style(28.0, locale),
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
                .with_children(|toolbar| spawn_toolbar(toolbar, editor, console_open, locale));
            console::spawn(panel);
            if let Some(message) = diagnostic
                && !console_open
            {
                panel.spawn((
                    Text::new(message.to_owned()),
                    crate::theme::text_style(14.0, locale),
                    TextColor(Color::srgb(1.0, 0.57, 0.45)),
                ));
            } else if let Some(path) = &editor.published_path {
                panel.spawn((
                    Text::new(format!(
                        "{} · {}",
                        locale.label("已保存", "已儲存", "Saved"),
                        path.display()
                    )),
                    crate::theme::text_style(14.0, locale),
                    TextColor(Color::srgb(0.70, 0.88, 0.73)),
                ));
            }
            if editor.is_ready() {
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
                    .with_children(|body| spawn_content(body, editor, locale));
            }
        });
}

fn spawn_toolbar(
    toolbar: &mut ChildSpawnerCommands,
    editor: &Editor,
    console_open: bool,
    locale: UiLocale,
) {
    if editor.busy() {
        toolbar.spawn((
            Text::new(if editor.is_publishing() {
                locale.label("保存中…", "儲存中…", "Saving…")
            } else {
                locale.label("正在准备试玩…", "正在準備試玩…", "Preparing preview…")
            }),
            crate::theme::text_style(15.0, locale),
            TextColor(Color::srgb(0.84, 0.77, 0.60)),
        ));
    } else if editor.is_ready() {
        add_button(
            toolbar,
            locale.label("保存", "儲存", "Save"),
            Action::Save,
            Color::srgb(0.25, 0.42, 0.32),
            locale,
        );
        add_button(
            toolbar,
            locale.label("试玩", "試玩", "Preview"),
            Action::Preview,
            Color::srgb(0.23, 0.39, 0.49),
            locale,
        );
    }
    add_button(
        toolbar,
        if console_open {
            locale.label("收起调试控制台", "收起除錯主控台", "Hide debug console")
        } else {
            locale.label("展开调试控制台", "展開除錯主控台", "Show debug console")
        },
        Action::ToggleConsole,
        Color::srgb(0.27, 0.32, 0.38),
        locale,
    );
    if !editor.is_publishing() {
        add_button(
            toolbar,
            locale.label("返回", "返回", "Back"),
            Action::Back,
            Color::srgb(0.34, 0.30, 0.27),
            locale,
        );
    }
}

fn spawn_content(panel: &mut ChildSpawnerCommands, editor: &Editor, locale: UiLocale) {
    spawn_story_section(panel, editor, locale);
    if editor.busy() {
        return;
    }
    spawn_scene_editor(panel, editor, locale);
}

fn spawn_story_section(panel: &mut ChildSpawnerCommands, editor: &Editor, locale: UiLocale) {
    panel.spawn((
        Text::new(locale.label("故事", "故事", "Story")),
        crate::theme::text_style(19.0, locale),
        TextColor(Color::WHITE),
    ));
    if !editor.draft.can_edit_story() {
        panel.spawn((
            Text::new(locale.label(
                "原有 Luau 规则随新版本保留。可在这里编辑模组信息和场景。",
                "原有 Luau 規則會隨新版本保留。可在此編輯模組資訊與場景。",
                "New versions retain existing Luau rules. You can edit mod information and the scene here.",
            )),
            crate::theme::text_style(14.0, locale),
            TextColor(Color::srgb(0.84, 0.77, 0.60)),
        ));
    }
    for (field, label, value) in fields(&editor.draft, locale) {
        if editor.busy() {
            panel.spawn((
                Text::new(format!("{label}: {value}")),
                crate::theme::text_style(15.0, locale),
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
                    crate::theme::text_style(15.0, locale),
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
                    crate::theme::text_style(15.0, locale),
                    TextColor(Color::WHITE),
                ));
            });
    }
}

fn spawn_scene_editor(panel: &mut ChildSpawnerCommands, editor: &Editor, locale: UiLocale) {
    panel.spawn((
        Text::new(locale.label("场景", "場景", "Scene")),
        crate::theme::text_style(19.0, locale),
        TextColor(Color::WHITE),
    ));
    for prefab in [Prefab::Building, Prefab::Tree, Prefab::Wall, Prefab::Boat] {
        add_prefab_button(panel, prefab, editor.prefab == prefab, locale);
    }
    add_button(
        panel,
        locale.label("渡口布局", "渡口配置", "Ferry layout"),
        Action::SelectLayout(Layout::Ferry),
        Color::srgb(0.24, 0.36, 0.40),
        locale,
    );
    add_button(
        panel,
        locale.label("村庄布局", "村莊配置", "Village layout"),
        Action::SelectLayout(Layout::Village),
        Color::srgb(0.30, 0.37, 0.24),
        locale,
    );
    add_button(
        panel,
        if editor.erase {
            locale.label("已开启擦除模式", "清除模式已啟用", "Erase mode is on")
        } else {
            locale.label("擦除模式", "清除模式", "Erase")
        },
        Action::ToggleErase,
        Color::srgb(0.43, 0.26, 0.23),
        locale,
    );
    add_button(
        panel,
        locale.label("撤销", "復原", "Undo"),
        Action::Undo,
        Color::srgb(0.36, 0.30, 0.22),
        locale,
    );
    // 网格按固定坐标映射到场景；图标、底色与运行时预览共用 scene_view 模块。
    scene_view::spawn_scene_grid(
        panel,
        &editor.draft.scene,
        SceneGridStyle::EDITOR,
        locale,
        |x, y| {
            (
                Button,
                EditorAction(Action::Cell(x, y)),
                observe(enqueue_action),
            )
        },
    );
}

pub(super) fn fields(
    draft: &Draft,
    locale: UiLocale,
) -> impl Iterator<Item = (Field, String, &str)> {
    [
        (Field::Id, "ID".to_owned(), draft.id.as_str()),
        (
            Field::Version,
            locale.label("版本", "版本", "Version"),
            draft.version.as_str(),
        ),
        (
            Field::Title,
            locale.label("标题", "標題", "Title"),
            draft.title.as_str(),
        ),
        (
            Field::Opening,
            locale.label("开场", "開場", "Opening"),
            draft.opening.as_str(),
        ),
        (
            Field::LeftOption,
            locale.label("选项 A", "選項 A", "Option A"),
            draft.left_option.as_str(),
        ),
        (
            Field::RightOption,
            locale.label("选项 B", "選項 B", "Option B"),
            draft.right_option.as_str(),
        ),
        (
            Field::LeftEnding,
            locale.label("结局 A", "結局 A", "Ending A"),
            draft.left_ending.as_str(),
        ),
        (
            Field::RightEnding,
            locale.label("结局 B", "結局 B", "Ending B"),
            draft.right_ending.as_str(),
        ),
    ]
    .into_iter()
    .filter(|(field, ..)| {
        draft.can_edit_story() || matches!(field, Field::Id | Field::Version | Field::Title)
    })
}

fn add_prefab_button(
    parent: &mut ChildSpawnerCommands,
    prefab: Prefab,
    selected: bool,
    locale: UiLocale,
) {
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
                scene_view::prefab_color(prefab)
            } else {
                Color::srgb(0.24, 0.28, 0.26)
            }),
        ))
        .with_children(|palette| {
            scene_view::spawn_prefab(palette, prefab);
            palette.spawn((
                Text::new(scene_view::prefab_name(prefab, locale)),
                crate::theme::text_style(15.0, locale),
                TextColor(Color::WHITE),
            ));
        });
}
