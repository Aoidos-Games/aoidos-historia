//! 模组工坊编辑器界面树构建与场景预览网格。

use bevy::input_focus::tab_navigation::TabIndex;
use bevy::prelude::*;
use bevy::text::EditableText;
use bevy::ui_widgets::{Button, ScrollArea, TextInput, observe};
use historia_luau::workshop::{Draft, Prefab, Scene};

use crate::navigation::EditorRequest;

use super::{
    Action, Editor, EditorAction, EditorField, EditorRoot, EditorScroll, Field, Layout, add_button,
    console, enqueue_action, visuals,
};

pub(super) struct RenderedEditor {
    revision: u64,
    console_open: bool,
    diagnostic: Option<String>,
}

pub(super) fn render(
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
    spawn_story_section(panel, editor);
    if editor.busy() {
        return;
    }
    spawn_scene_editor(panel, editor);
}

fn spawn_story_section(panel: &mut ChildSpawnerCommands, editor: &Editor) {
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
}

fn spawn_scene_editor(panel: &mut ChildSpawnerCommands, editor: &Editor) {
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

pub(super) fn fields(draft: &Draft) -> impl Iterator<Item = (Field, &'static str, &str)> {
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

pub(crate) fn spawn_scene(parent: &mut ChildSpawnerCommands, scene: &Scene) {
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
