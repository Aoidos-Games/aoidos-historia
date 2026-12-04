//! 从工坊校验和宿主试玩记录投影可折叠的控制台。

use bevy::prelude::*;
use bevy::ui_widgets::ScrollArea;

use super::source::SourceStatus;
use super::{Action, Editor, EditorRequest, add_button};

#[derive(Component)]
pub(super) struct Console;

pub(super) struct ConsoleView {
    open: bool,
    can_validate: bool,
    status: Option<SourceStatus>,
    diagnostic: Option<String>,
    trace: Vec<String>,
}

pub(super) fn spawn(parent: &mut ChildSpawnerCommands) {
    parent.spawn((
        Console,
        ScrollArea,
        ScrollPosition::default(),
        Node {
            flex_direction: FlexDirection::Column,
            flex_shrink: 0.0,
            row_gap: Val::Px(5.0),
            max_height: Val::Px(220.0),
            overflow: Overflow::scroll_y(),
            ..default()
        },
        BackgroundColor(Color::srgb(0.16, 0.20, 0.19)),
    ));
}

pub(super) fn update(
    mut commands: Commands,
    editor: Option<Res<Editor>>,
    request: Res<EditorRequest>,
    consoles: Query<Entity, With<Console>>,
    mut rendered: Local<Option<(Entity, ConsoleView)>>,
) {
    let (Some(editor), Ok(entity)) = (editor, consoles.single()) else {
        return;
    };
    let open = request.console_open;
    let can_validate = open && editor.source.is_some() && !editor.busy();
    let status = editor.source.as_ref().map(|source| &source.status);
    let diagnostic = if open {
        request.diagnostic.as_deref()
    } else {
        None
    };
    let trace = if open {
        request.trace_lines.as_slice()
    } else {
        &[]
    };
    if rendered.as_ref().is_some_and(|(last_entity, last)| {
        *last_entity == entity
            && last.open == open
            && last.can_validate == can_validate
            && last.status.as_ref() == status
            && last.diagnostic.as_deref() == diagnostic
            && last.trace == trace
    }) {
        return;
    }
    commands
        .entity(entity)
        .despawn_related::<Children>()
        .with_children(|panel| {
            if can_validate {
                add_button(
                    panel,
                    "校验来源 / Validate source".to_owned(),
                    Action::ValidateSource,
                    Color::srgb(0.25, 0.35, 0.40),
                );
            }
            if let Some(source) = &editor.source {
                show_status(panel, source, open, editor.open_failed);
            }
            if let Some(diagnostic) = diagnostic {
                add_line(panel, diagnostic.to_owned(), true);
            }
            if open {
                if trace.is_empty() {
                    add_line(
                        panel,
                        "暂无试玩记录 / No preview trace yet".to_owned(),
                        false,
                    );
                } else {
                    for line in trace {
                        add_line(panel, line.clone(), false);
                    }
                }
            }
        });
    *rendered = Some((
        entity,
        ConsoleView {
            open,
            can_validate,
            status: status.cloned(),
            diagnostic: diagnostic.map(str::to_owned),
            trace: trace.to_vec(),
        },
    ));
}

fn show_status(
    panel: &mut ChildSpawnerCommands,
    source: &super::source::SourceWatch,
    open: bool,
    opening_source: bool,
) {
    let message = match &source.status {
        SourceStatus::Checking if open || opening_source => {
            "正在校验来源… / Validating source…".to_owned()
        }
        SourceStatus::Valid if open => {
            format!("来源校验通过 / Source verified · {}", source.path.display())
        }
        SourceStatus::Invalid(error) if open => format!(
            "来源校验失败 / Source validation failed · {}\n{error}{}",
            source.path.display(),
            if source.has_fallback() {
                "\n试玩可使用最近校验通过的来源 / Preview can use the last verified source"
            } else {
                ""
            }
        ),
        SourceStatus::Invalid(_) => {
            "来源校验失败，请打开调试控制台 / Source validation failed".to_owned()
        }
        _ => return,
    };
    add_line(
        panel,
        message,
        matches!(source.status, SourceStatus::Invalid(_)),
    );
}

fn add_line(panel: &mut ChildSpawnerCommands, line: String, diagnostic: bool) {
    panel.spawn((
        Text::new(line),
        Node {
            flex_shrink: 0.0,
            padding: UiRect::horizontal(Val::Px(8.0)),
            ..default()
        },
        crate::ui::text_style(14.0),
        TextColor(if diagnostic {
            Color::srgb(1.0, 0.60, 0.49)
        } else {
            Color::srgb(0.82, 0.88, 0.82)
        }),
    ));
}
