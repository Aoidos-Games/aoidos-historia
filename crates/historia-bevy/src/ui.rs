//! 展示宿主投影，并把按钮交互交回宿主。

use bevy::input::mouse::{MouseScrollUnit, MouseWheel};
use bevy::input_focus::tab_navigation::TabIndex;
use bevy::prelude::*;
use bevy::text::EditableText;
use bevy::ui_widgets::{Activate, Button, TextInput, observe};
use historia_core::Minute;

use crate::navigation::Page;
use crate::scene_view;
use crate::session_host::{Action, Host, UiLocale};
use crate::theme::text_style;

#[derive(Component)]
pub(super) struct ViewRoot;

#[derive(Component)]
pub(super) struct ActionButton(Action);

#[derive(Component)]
pub(super) struct FastForwardField;

#[derive(Component)]
pub(super) struct ClockLabel(Minute);

#[derive(Default, Resource)]
pub(super) struct Actions(Option<Action>);

pub(super) fn camera(mut commands: Commands) {
    commands.spawn(Camera2d);
}

pub(super) fn update_clock_label(
    host: NonSend<Host>,
    mut labels: Query<(&mut ClockLabel, &mut Text)>,
) {
    if let Ok((mut cached, mut label)) = labels.single_mut()
        && host.visible_minute() != Some(cached.0)
        && let Some((minute, clock)) = host.clock_text()
    {
        cached.0 = minute;
        label.0 = clock;
    }
}

pub(super) fn scroll(
    mut wheel: MessageReader<MouseWheel>,
    mut roots: Query<(&mut ScrollPosition, &ComputedNode), With<ViewRoot>>,
) {
    for event in wheel.read() {
        let delta = match event.unit {
            MouseScrollUnit::Line => event.y * 21.0,
            MouseScrollUnit::Pixel => event.y,
        };
        for (mut position, computed) in &mut roots {
            let max = ((computed.content_size().y - computed.size().y)
                * computed.inverse_scale_factor())
            .max(0.0);
            position.y = (position.y - delta).clamp(0.0, max);
        }
    }
}

pub(super) fn input(
    mut actions: ResMut<Actions>,
    mut host: NonSendMut<Host>,
    page: Res<State<Page>>,
    mut next: ResMut<NextState<Page>>,
) {
    if let Some(action) = actions.0.take()
        && let Some(page) = host.handle(&action, *page.get())
    {
        next.set(page);
    }
}

fn enqueue(activate: On<Activate>, buttons: Query<&ActionButton>, mut actions: ResMut<Actions>) {
    if actions.0.is_none()
        && let Ok(button) = buttons.get(activate.entity)
    {
        actions.0 = Some(button.0.clone());
    }
}

fn enqueue_fast_forward(
    _activate: On<Activate>,
    fields: Query<&EditableText, With<FastForwardField>>,
    mut actions: ResMut<Actions>,
) {
    if actions.0.is_none()
        && let Ok(field) = fields.single()
    {
        actions.0 = Some(Action::AdvanceTo(field.value().to_string()));
    }
}

pub(super) fn render(
    mut commands: Commands,
    host: NonSend<Host>,
    page: Res<State<Page>>,
    mut rendered: Local<Option<(Page, u64)>>,
    mut target: Local<String>,
    roots: Query<(Entity, &ScrollPosition), With<ViewRoot>>,
    fields: Query<&EditableText, With<FastForwardField>>,
) {
    let key = (*page.get(), host.revision());
    if *rendered == Some(key) {
        return;
    }
    let same_page = rendered.is_some_and(|(page, _)| page == key.0);
    let scroll = if same_page {
        roots
            .single()
            .map_or(Vec2::ZERO, |(_, position)| position.0)
    } else {
        Vec2::ZERO
    };
    // 请求跨帧时输入框会暂时收起。重绘时沿用同页内容，离开页面即丢弃。
    if !same_page {
        target.clear();
    } else if let Ok(field) = fields.single() {
        *target = field.value().to_string();
    }
    *rendered = Some(key);
    for (entity, _) in &roots {
        commands.entity(entity).despawn();
    }
    #[cfg(feature = "workshop")]
    if key.0 == Page::Workshop {
        return;
    }
    let locale = host.ui_locale();
    let view = host.view(key.0);
    commands
        .spawn((
            ViewRoot,
            Node {
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                padding: UiRect::all(Val::Px(32.0)),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(10.0),
                overflow: Overflow::scroll_y(),
                ..default()
            },
            BackgroundColor(Color::srgb(0.17, 0.14, 0.11)),
            ScrollPosition(scroll),
        ))
        .with_children(|panel| {
            spawn_header(panel, view.title, view.clock, locale);
            spawn_controls(panel, view.controls, locale);
            if let Some((label, submit)) = view.fast_forward {
                spawn_fast_forward(panel, label, submit, std::mem::take(&mut *target), locale);
            }
            if let Some(scene) = &view.scene {
                scene_view::spawn_scene(panel, scene, locale);
            }
            spawn_body_and_actions(panel, view.lines, view.error, view.actions, locale);
        });
}

fn spawn_header(
    panel: &mut ChildSpawnerCommands,
    title: String,
    clock: Option<(Minute, String)>,
    locale: UiLocale,
) {
    panel.spawn((
        Text::new(title),
        Node {
            flex_shrink: 0.0,
            ..default()
        },
        text_style(32.0, locale),
        TextColor(Color::srgb(0.98, 0.88, 0.70)),
    ));
    if let Some((minute, clock)) = clock {
        panel.spawn((
            ClockLabel(minute),
            Text::new(clock),
            text_style(17.0, locale),
            TextColor(Color::WHITE),
        ));
    }
}

fn spawn_controls(
    panel: &mut ChildSpawnerCommands,
    controls: Vec<(String, Action)>,
    locale: UiLocale,
) {
    if controls.is_empty() {
        return;
    }
    panel
        .spawn(Node {
            flex_wrap: FlexWrap::Wrap,
            column_gap: Val::Px(8.0),
            row_gap: Val::Px(6.0),
            flex_shrink: 0.0,
            ..default()
        })
        .with_children(|row| {
            for (label, action) in controls {
                row.spawn((
                    Button,
                    ActionButton(action),
                    observe(enqueue),
                    button_node(),
                    button_color(),
                ))
                .with_child((
                    Text::new(label),
                    text_style(15.0, locale),
                    TextColor(Color::WHITE),
                ));
            }
        });
}

fn spawn_fast_forward(
    panel: &mut ChildSpawnerCommands,
    label: String,
    submit: String,
    target: String,
    locale: UiLocale,
) {
    panel
        .spawn(Node {
            align_items: AlignItems::Center,
            column_gap: Val::Px(8.0),
            flex_shrink: 0.0,
            ..default()
        })
        .with_children(|row| {
            row.spawn((
                Text::new(label),
                text_style(15.0, locale),
                TextColor(Color::WHITE),
            ));
            let mut input = EditableText::new(target);
            input.max_characters = Some(10);
            row.spawn((
                FastForwardField,
                TextInput,
                TabIndex(0),
                input,
                Node {
                    width: Val::Px(124.0),
                    min_height: Val::Px(34.0),
                    padding: UiRect::all(Val::Px(6.0)),
                    ..default()
                },
                BackgroundColor(Color::srgb(0.23, 0.29, 0.27)),
                text_style(15.0, locale),
                TextColor(Color::WHITE),
            ));
            row.spawn((
                Button,
                observe(enqueue_fast_forward),
                button_node(),
                button_color(),
            ))
            .with_child((
                Text::new(submit),
                text_style(15.0, locale),
                TextColor(Color::WHITE),
            ));
        });
}

fn spawn_body_and_actions(
    panel: &mut ChildSpawnerCommands,
    lines: Vec<String>,
    error: Option<String>,
    actions: Vec<(String, Action)>,
    locale: UiLocale,
) {
    for line in lines {
        panel.spawn((
            Text::new(line),
            Node {
                flex_shrink: 0.0,
                ..default()
            },
            text_style(17.0, locale),
            TextColor(Color::srgb(0.93, 0.91, 0.87)),
        ));
    }
    if let Some(error) = error {
        panel.spawn((
            Text::new(error),
            Node {
                flex_shrink: 0.0,
                ..default()
            },
            text_style(17.0, locale),
            TextColor(Color::srgb(1.0, 0.62, 0.52)),
        ));
    }
    for (label, action) in actions {
        panel
            .spawn((
                Button,
                ActionButton(action),
                observe(enqueue),
                button_node(),
                button_color(),
            ))
            .with_child((
                Text::new(label),
                text_style(17.0, locale),
                TextColor(Color::WHITE),
            ));
    }
}

fn button_node() -> Node {
    Node {
        align_self: AlignSelf::FlexStart,
        flex_shrink: 0.0,
        padding: UiRect::axes(Val::Px(12.0), Val::Px(7.0)),
        ..default()
    }
}

fn button_color() -> BackgroundColor {
    BackgroundColor(Color::srgb(0.36, 0.26, 0.18))
}

#[cfg(test)]
mod tests {
    #[cfg(feature = "workshop")]
    use std::path::PathBuf;

    use super::*;
    #[cfg(feature = "workshop")]
    use crate::desktop_host;
    #[cfg(feature = "workshop")]
    use crate::handoff::{PreviewStatus, WorkshopCommand, WorkshopFeedback, WorkshopOpen};
    #[cfg(feature = "workshop")]
    use crate::navigation::WorkshopOpenRequest;
    use crate::scenario_source::LocalScenarios;

    #[test]
    fn changing_language_reprojects_the_main_view_with_the_matching_font() {
        let mut app = App::new();
        app.insert_resource(State::new(Page::InSession))
            .insert_non_send(Host::new(
                LocalScenarios::new(None),
                "zh-Hans".to_owned(),
                false,
            ))
            .add_systems(Update, render);

        for (language, locale) in [
            ("zh-Hans", UiLocale::SimplifiedChinese),
            ("zh-Hant", UiLocale::TraditionalChinese),
            ("en", UiLocale::English),
        ] {
            app.world_mut()
                .non_send_mut::<Host>()
                .handle(&Action::Language(language), Page::InSession);
            app.update();

            let world = app.world_mut();
            let mut styles = world.query::<&TextFont>();
            let mut styles = styles.iter(world).peekable();
            assert!(styles.peek().is_some(), "{language} should render text");
            let expected = crate::theme::text_style(17.0, locale).font;
            assert!(
                styles.all(|style| style.font == expected),
                "{language} should only use the matching font stack"
            );
        }
    }

    #[cfg(feature = "workshop")]
    #[test]
    fn menu_edit_action_populates_editor_request_and_transitions_to_workshop()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut app = App::new();
        let source = LocalScenarios::new(None);
        let target = PathBuf::from("scenarios/verification");
        let mut feedback = WorkshopFeedback::default();
        feedback.set_diagnostic("旧诊断");
        app.insert_resource(Actions(Some(Action::Edit {
            root: Some(target.clone()),
            scene: Some(historia_core::Id::new("letter")?),
            copy: true,
        })))
        .init_resource::<WorkshopOpen>()
        .init_resource::<WorkshopCommand>()
        .init_resource::<PreviewStatus>()
        .insert_resource(feedback)
        .insert_resource(State::new(Page::Menu))
        .insert_resource(NextState::<Page>::Unchanged)
        .insert_non_send(Host::new(source, "zh-Hans".to_owned(), false))
        .add_systems(Update, (input, desktop_host::editor_updates).chain());

        app.update();

        assert!(app.world().resource::<Actions>().0.is_none());
        let request = app.world().resource::<WorkshopOpen>();
        assert!(request.fresh);
        assert!(request.copy);
        assert_eq!(request.open.as_ref(), Some(&target));
        assert_eq!(
            request.scene.as_ref().map(historia_core::Id::as_str),
            Some("letter")
        );
        assert!(
            app.world()
                .resource::<WorkshopFeedback>()
                .diagnostic()
                .is_none()
        );
        assert!(matches!(
            *app.world().resource::<NextState<Page>>(),
            NextState::Pending(Page::Workshop)
        ));
        Ok(())
    }

    #[cfg(feature = "workshop")]
    #[test]
    fn edit_action_outside_menu_does_not_overwrite_editor_request() {
        let mut app = App::new();
        let existing = PathBuf::from("scenarios/kept");
        let mut feedback = WorkshopFeedback::default();
        feedback.set_diagnostic("保留诊断");
        app.insert_resource(Actions(Some(Action::Edit {
            root: Some(PathBuf::from("scenarios/ignored")),
            scene: None,
            copy: true,
        })))
        .insert_resource(WorkshopOpen(WorkshopOpenRequest {
            open: Some(existing.clone()),
            ..default()
        }))
        .init_resource::<WorkshopCommand>()
        .init_resource::<PreviewStatus>()
        .insert_resource(feedback)
        .insert_resource(State::new(Page::InSession))
        .insert_resource(NextState::<Page>::Unchanged)
        .insert_non_send(Host::new(LocalScenarios::new(None), "en".to_owned(), false))
        .add_systems(Update, (input, desktop_host::editor_updates).chain());

        app.update();

        let request = app.world().resource::<WorkshopOpen>();
        assert_eq!(request.open.as_ref(), Some(&existing));
        assert_eq!(
            app.world().resource::<WorkshopFeedback>().diagnostic(),
            Some("保留诊断")
        );
        assert!(!request.fresh);
        assert!(matches!(
            *app.world().resource::<NextState<Page>>(),
            NextState::Unchanged
        ));
    }

    #[test]
    fn update_clock_label_leaves_cached_text_untouched_when_no_session_is_active() {
        let mut app = App::new();
        app.insert_non_send(Host::new(
            LocalScenarios::new(None),
            "zh-Hans".to_owned(),
            false,
        ))
        .add_systems(Update, update_clock_label);
        let label = app
            .world_mut()
            .spawn((ClockLabel(Minute(0)), Text::new("初始时钟")))
            .id();

        app.update();

        assert_eq!(
            app.world().get::<Text>(label).map(|text| text.0.as_str()),
            Some("初始时钟")
        );
    }
}
