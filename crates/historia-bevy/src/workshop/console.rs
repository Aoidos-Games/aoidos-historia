//! 从工坊校验和宿主试玩记录投影可折叠的控制台。

use bevy::prelude::*;
use bevy::ui_widgets::ScrollArea;

use crate::handoff::{PreviewStatus, WorkshopFeedback};
use crate::session_host::{Host, UiLocale};

use super::source::{SourceIssue, SourceStatus};
use super::{Action, Editor, add_button};

#[derive(Component)]
pub(super) struct Console;

pub(super) struct ConsoleView {
    locale: UiLocale,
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
    preview: Res<PreviewStatus>,
    feedback: Res<WorkshopFeedback>,
    host: NonSend<Host>,
    consoles: Query<Entity, With<Console>>,
    mut rendered: Local<Option<(Entity, ConsoleView)>>,
) {
    let (Some(editor), Ok(entity)) = (editor, consoles.single()) else {
        return;
    };
    let locale = host.ui_locale();
    let open = feedback.console_open();
    let can_validate = open && editor.source.is_some() && !editor.busy();
    let status = editor.source.as_ref().map(|source| &source.status);
    let diagnostic = if open { feedback.diagnostic() } else { None };
    let trace = if open {
        preview.trace_lines.as_slice()
    } else {
        &[]
    };
    if rendered.as_ref().is_some_and(|(last_entity, last)| {
        *last_entity == entity
            && last.locale == locale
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
                    locale.label("校验来源", "驗證來源", "Validate source"),
                    Action::ValidateSource,
                    Color::srgb(0.25, 0.35, 0.40),
                    locale,
                );
            }
            if let Some(source) = &editor.source {
                show_status(panel, source, open, editor.is_loading_source(), locale);
            }
            if let Some(diagnostic) = diagnostic {
                add_line(panel, diagnostic.to_owned(), true, locale);
            }
            if open {
                if trace.is_empty() {
                    add_line(
                        panel,
                        locale.label("暂无试玩记录", "目前沒有試玩記錄", "No preview trace yet"),
                        false,
                        locale,
                    );
                } else {
                    for line in trace {
                        add_line(panel, line.clone(), false, locale);
                    }
                }
            }
        });
    *rendered = Some((
        entity,
        ConsoleView {
            locale,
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
    locale: UiLocale,
) {
    let message = match &source.status {
        SourceStatus::Checking if open || opening_source => {
            locale.label("正在校验来源…", "正在驗證來源…", "Validating source…")
        }
        SourceStatus::Valid if open => {
            let label = locale.label("来源校验通过", "來源驗證通過", "Source verified");
            format!("{label} · {}", source.path.display())
        }
        SourceStatus::Invalid(error) if open => {
            let label = match error {
                SourceIssue::Validation(_) => {
                    locale.label("来源校验失败", "來源驗證失敗", "Source validation failed")
                }
                SourceIssue::WorkerExited => locale.label(
                    "后台校验任务意外退出",
                    "背景驗證工作意外結束",
                    "Background validation stopped unexpectedly",
                ),
                SourceIssue::WorkerStart(_) => locale.label(
                    "无法启动后台校验",
                    "無法啟動背景驗證",
                    "Could not start background validation",
                ),
            };
            let mut message = format!("{label} · {}", source.path.display());
            if let SourceIssue::Validation(detail) | SourceIssue::WorkerStart(detail) = error {
                message.push('\n');
                message.push_str(detail);
            }
            if source.has_fallback() {
                message.push('\n');
                message.push_str(&locale.label(
                    "试玩可使用最近校验通过的来源",
                    "試玩可使用最近驗證通過的來源",
                    "Preview can use the last verified source",
                ));
            }
            message
        }
        SourceStatus::Invalid(_) => locale.label(
            "来源校验失败，请打开调试控制台",
            "來源驗證失敗，請開啟除錯主控台",
            "Source validation failed. Open the debug console for details.",
        ),
        _ => return,
    };
    add_line(
        panel,
        message,
        matches!(source.status, SourceStatus::Invalid(_)),
        locale,
    );
}

fn add_line(panel: &mut ChildSpawnerCommands, line: String, diagnostic: bool, locale: UiLocale) {
    panel.spawn((
        Text::new(line),
        Node {
            flex_shrink: 0.0,
            padding: UiRect::horizontal(Val::Px(8.0)),
            ..default()
        },
        crate::theme::text_style(14.0, locale),
        TextColor(if diagnostic {
            Color::srgb(1.0, 0.60, 0.49)
        } else {
            Color::srgb(0.82, 0.88, 0.82)
        }),
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn console_texts(world: &mut World) -> Vec<String> {
        let mut query = world.query::<&Text>();
        query.iter(world).map(|text| text.0.clone()).collect()
    }

    #[test]
    fn console_projects_collapsed_and_expanded_states_with_diagnostic_and_trace() {
        let mut app = App::new();
        let mut feedback = WorkshopFeedback::default();
        feedback.set_diagnostic("剧本校验失败");
        app.insert_non_send(Host::new(
            crate::scenario_source::LocalScenarios::new(None),
            "zh-Hans".to_owned(),
            false,
        ))
        .insert_resource(Editor::default())
        .insert_resource(PreviewStatus {
            active: false,
            trace_lines: vec!["event -> arrival".to_owned()],
        })
        .insert_resource(feedback)
        .add_systems(Update, update);
        let console_entity = app.world_mut().spawn(Console).id();

        app.update();
        assert!(console_texts(app.world_mut()).is_empty());

        app.world_mut()
            .resource_mut::<WorkshopFeedback>()
            .set_console_open(true);
        app.update();
        let texts = console_texts(app.world_mut());
        assert!(texts.iter().any(|line| line == "剧本校验失败"));
        assert!(texts.iter().any(|line| line == "event -> arrival"));
        let children_after_open = app
            .world()
            .get::<Children>(console_entity)
            .map_or(0, Children::len);
        assert_eq!(children_after_open, 2);

        // 状态未变时跳过重建，保留已有子节点。
        let first_child = app
            .world()
            .get::<Children>(console_entity)
            .and_then(|children| children.first().copied());
        app.update();
        let first_child_again = app
            .world()
            .get::<Children>(console_entity)
            .and_then(|children| children.first().copied());
        assert_eq!(first_child, first_child_again);
    }

    #[test]
    fn open_console_without_trace_shows_empty_placeholder() {
        let mut app = App::new();
        let mut feedback = WorkshopFeedback::default();
        feedback.set_console_open(true);
        app.insert_non_send(Host::new(
            crate::scenario_source::LocalScenarios::new(None),
            "zh-Hans".to_owned(),
            false,
        ))
        .insert_resource(Editor::default())
        .init_resource::<PreviewStatus>()
        .insert_resource(feedback)
        .add_systems(Update, update);
        app.world_mut().spawn(Console);

        app.update();

        let texts = console_texts(app.world_mut());
        assert_eq!(texts, ["暂无试玩记录"]);
    }
}
