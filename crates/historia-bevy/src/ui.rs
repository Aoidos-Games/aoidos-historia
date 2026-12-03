//! 展示宿主投影，并把按钮交互交回宿主。

use bevy::input::mouse::{MouseScrollUnit, MouseWheel};
use bevy::prelude::*;
use bevy::ui_widgets::{Activate, Button, observe};

use crate::session_host::{Action, Host, Page};
use crate::workshop::{self, EditorRequest};

const UI_FONT: Handle<Font> = bevy::asset::uuid_handle!("f10948e8-3275-49ae-a39b-fc5e31e262b2");

#[derive(Component)]
pub(super) struct ViewRoot;

#[derive(Component)]
pub(super) struct ActionButton(Action);

#[derive(Default, Resource)]
pub(super) struct Actions(Option<Action>);

pub(super) fn camera(mut commands: Commands) {
    commands.spawn(Camera2d);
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

pub(super) fn render(
    mut commands: Commands,
    host: NonSend<Host>,
    page: Res<State<Page>>,
    mut rendered: Local<Option<(Page, u64)>>,
    roots: Query<Entity, With<ViewRoot>>,
) {
    let key = (*page.get(), host.revision());
    if *rendered == Some(key) {
        return;
    }
    *rendered = Some(key);
    for entity in &roots {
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
            ScrollPosition::default(),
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
                        Node {
                            align_self: AlignSelf::FlexStart,
                            flex_shrink: 0.0,
                            padding: UiRect::axes(Val::Px(16.0), Val::Px(8.0)),
                            ..default()
                        },
                        BackgroundColor(Color::srgb(0.36, 0.26, 0.18)),
                    ))
                    .with_child((Text::new(label), text_style(17.0), TextColor(Color::WHITE)));
            }
        });
}

pub(super) fn text_style(size: f32) -> TextFont {
    TextFont {
        font: FontSource::list([FontSource::Handle(UI_FONT), FontSource::sans_serif()]),
        ..TextFont::from_font_size(size)
    }
}
