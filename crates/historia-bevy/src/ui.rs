//! 展示宿主投影，并把按钮交互交回宿主。

use bevy::input::mouse::{MouseScrollUnit, MouseWheel};
use bevy::input_focus::tab_navigation::TabIndex;
use bevy::prelude::*;
use bevy::text::EditableText;
use bevy::ui_widgets::{Activate, Button, TextInput, observe};
use historia_core::Minute;

use crate::session_host::{Action, Host, Page};
use crate::workshop::{self, EditorRequest};

const UI_FONT: Handle<Font> = bevy::asset::uuid_handle!("f10948e8-3275-49ae-a39b-fc5e31e262b2");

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

pub(super) fn load_font(mut fonts: ResMut<Assets<Font>>) {
    let bytes = include_bytes!("../../../assets/fonts/NotoSansSC-Regular.otf");
    if let Err(error) = fonts.insert(UI_FONT.id(), Font::from_bytes(bytes.to_vec())) {
        error!("无法注册内置字体：{error}");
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
    mut request: ResMut<EditorRequest>,
    page: Res<State<Page>>,
    mut next: ResMut<NextState<Page>>,
) {
    if let Some(action) = actions.0.take() {
        if let (Page::Menu, Action::Edit(path, copy)) = (*page.get(), &action) {
            host.editor_request(&mut request, path.clone(), *copy);
        }
        host.handle(&action, *page.get(), &mut next);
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
    let target = if same_page {
        fields
            .single()
            .map_or_else(|_| String::new(), |field| field.value().to_string())
    } else {
        String::new()
    };
    *rendered = Some(key);
    for (entity, _) in &roots {
        commands.entity(entity).despawn();
    }
    if key.0 == Page::Workshop {
        return;
    }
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
            panel.spawn((
                Text::new(view.title),
                Node {
                    flex_shrink: 0.0,
                    ..default()
                },
                text_style(32.0),
                TextColor(Color::srgb(0.98, 0.88, 0.70)),
            ));
            if let Some((minute, clock)) = view.clock {
                panel.spawn((
                    ClockLabel(minute),
                    Text::new(clock),
                    text_style(17.0),
                    TextColor(Color::WHITE),
                ));
            }
            if !view.controls.is_empty() {
                panel
                    .spawn(Node {
                        flex_wrap: FlexWrap::Wrap,
                        column_gap: Val::Px(8.0),
                        row_gap: Val::Px(6.0),
                        flex_shrink: 0.0,
                        ..default()
                    })
                    .with_children(|row| {
                        for (label, action) in view.controls {
                            row.spawn((
                                Button,
                                ActionButton(action),
                                observe(enqueue),
                                button_node(),
                                button_color(),
                            ))
                            .with_child((
                                Text::new(label),
                                text_style(15.0),
                                TextColor(Color::WHITE),
                            ));
                        }
                    });
            }
            if let Some((label, submit)) = view.fast_forward {
                panel
                    .spawn(Node {
                        align_items: AlignItems::Center,
                        column_gap: Val::Px(8.0),
                        flex_shrink: 0.0,
                        ..default()
                    })
                    .with_children(|row| {
                        row.spawn((Text::new(label), text_style(15.0), TextColor(Color::WHITE)));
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
                            text_style(15.0),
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
                            text_style(15.0),
                            TextColor(Color::WHITE),
                        ));
                    });
            }
            if let Some(scene) = &view.scene {
                workshop::spawn_scene(panel, scene);
            }
            for line in view.lines {
                panel.spawn((
                    Text::new(line),
                    Node {
                        flex_shrink: 0.0,
                        ..default()
                    },
                    text_style(17.0),
                    TextColor(Color::srgb(0.93, 0.91, 0.87)),
                ));
            }
            if let Some(error) = view.error {
                panel.spawn((
                    Text::new(error),
                    Node {
                        flex_shrink: 0.0,
                        ..default()
                    },
                    text_style(17.0),
                    TextColor(Color::srgb(1.0, 0.62, 0.52)),
                ));
            }
            for (label, action) in view.actions {
                panel
                    .spawn((
                        Button,
                        ActionButton(action),
                        observe(enqueue),
                        button_node(),
                        button_color(),
                    ))
                    .with_child((Text::new(label), text_style(17.0), TextColor(Color::WHITE)));
            }
        });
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

pub(super) fn text_style(size: f32) -> TextFont {
    TextFont {
        font: FontSource::list([FontSource::Handle(UI_FONT), FontSource::sans_serif()]),
        ..TextFont::from_font_size(size)
    }
}
