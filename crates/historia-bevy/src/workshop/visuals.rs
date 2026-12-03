//! 编辑器与运行时预览共用的内置场景素材。

use bevy::picking::Pickable;
use bevy::prelude::*;
use bevy::ui::UiTransform;
use historia_luau::workshop::Prefab;

pub(super) fn prefab_name(prefab: Prefab) -> &'static str {
    match prefab {
        Prefab::Building => "房屋 / House",
        Prefab::Tree => "树木 / Tree",
        Prefab::Wall => "石墙 / Wall",
        Prefab::Boat => "渡船 / Boat",
    }
}

pub(super) fn spawn_prefab(parent: &mut ChildSpawnerCommands, prefab: Prefab) {
    parent
        .spawn((
            Node {
                width: Val::Px(20.0),
                height: Val::Px(20.0),
                ..default()
            },
            Pickable::IGNORE,
        ))
        .with_children(|pieces| match prefab {
            Prefab::Building => {
                piece(
                    pieces,
                    [3., 8., 14., 11.],
                    Color::srgb(0.89, 0.72, 0.48),
                    0.,
                    1.,
                );
                piece(
                    pieces,
                    [5., 4., 10., 10.],
                    Color::srgb(0.49, 0.19, 0.13),
                    45.,
                    1.,
                );
                piece(
                    pieces,
                    [3., 11., 14., 8.],
                    Color::srgb(0.89, 0.72, 0.48),
                    0.,
                    0.,
                );
                piece(
                    pieces,
                    [8., 13., 4., 6.],
                    Color::srgb(0.40, 0.25, 0.13),
                    0.,
                    1.,
                );
            }
            Prefab::Tree => {
                piece(
                    pieces,
                    [8., 11., 4., 8.],
                    Color::srgb(0.55, 0.37, 0.22),
                    0.,
                    1.,
                );
                piece(
                    pieces,
                    [3., 2., 14., 13.],
                    Color::srgb(0.45, 0.71, 0.33),
                    0.,
                    6.,
                );
                piece(
                    pieces,
                    [4., 4., 8., 8.],
                    Color::srgb(0.59, 0.80, 0.39),
                    0.,
                    4.,
                );
            }
            Prefab::Wall => {
                let stone = Color::srgb(0.78, 0.78, 0.69);
                piece(pieces, [1., 7., 8., 5.], stone, 0., 1.);
                piece(pieces, [10., 7., 9., 5.], stone, 0., 1.);
                piece(pieces, [1., 13., 5., 5.], stone, 0., 1.);
                piece(pieces, [7., 13., 8., 5.], stone, 0., 1.);
                piece(pieces, [16., 13., 3., 5.], stone, 0., 1.);
            }
            Prefab::Boat => {
                piece(
                    pieces,
                    [2., 12., 16., 7.],
                    Color::srgb(0.83, 0.63, 0.40),
                    0.,
                    4.,
                );
                piece(
                    pieces,
                    [9., 2., 2., 12.],
                    Color::srgb(0.35, 0.23, 0.14),
                    0.,
                    1.,
                );
                piece(
                    pieces,
                    [11., 4., 6., 7.],
                    Color::srgb(0.95, 0.88, 0.72),
                    0.,
                    2.,
                );
            }
        });
}

fn piece(
    parent: &mut ChildSpawnerCommands,
    [x, y, width, height]: [f32; 4],
    color: Color,
    angle: f32,
    radius: f32,
) {
    parent.spawn((
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(x),
            top: Val::Px(y),
            width: Val::Px(width),
            height: Val::Px(height),
            border_radius: BorderRadius::all(Val::Px(radius)),
            ..default()
        },
        BackgroundColor(color),
        UiTransform::from_rotation(Rot2::degrees(angle)),
        Pickable::IGNORE,
    ));
}

pub(super) fn prefab_color(prefab: Prefab) -> Color {
    match prefab {
        Prefab::Building => Color::srgb(0.60, 0.36, 0.22),
        Prefab::Tree => Color::srgb(0.23, 0.46, 0.28),
        Prefab::Wall => Color::srgb(0.49, 0.52, 0.48),
        Prefab::Boat => Color::srgb(0.25, 0.47, 0.63),
    }
}
