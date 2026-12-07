//! 场景预览网格与内置场景素材，供运行时界面与模组工坊共用。

use bevy::picking::Pickable;
use bevy::prelude::*;
use bevy::ui::UiTransform;
use historia_luau::{Prefab, Scene};

use crate::session_host::UiLocale;

const GRID_WIDTH: u8 = 8;
const GRID_HEIGHT: u8 = 6;
const EMPTY_TILE_COLOR: Color = Color::srgb(0.20, 0.27, 0.26);

#[derive(Clone, Copy)]
pub(super) struct SceneGridStyle {
    column_gap: f32,
    tile_width: f32,
    tile_height: f32,
    placeholder_size: f32,
    flex_shrink: f32,
}

impl SceneGridStyle {
    #[cfg(feature = "workshop")]
    pub(super) const EDITOR: Self = Self {
        column_gap: 3.0,
        tile_width: 48.0,
        tile_height: 40.0,
        placeholder_size: 16.0,
        flex_shrink: 0.0,
    };

    const PREVIEW: Self = Self {
        column_gap: 2.0,
        tile_width: 32.0,
        tile_height: 28.0,
        placeholder_size: 13.0,
        flex_shrink: 1.0,
    };
}

/// 以只读预览样式渲染场景网格。
pub(super) fn spawn_scene(parent: &mut ChildSpawnerCommands, scene: &Scene, locale: UiLocale) {
    spawn_scene_grid(parent, scene, SceneGridStyle::PREVIEW, locale, |_, _| ());
}

/// 按给定样式渲染场景网格，并为每个坐标格子附加调用方提供的额外组件。
pub(super) fn spawn_scene_grid<B, F>(
    parent: &mut ChildSpawnerCommands,
    scene: &Scene,
    style: SceneGridStyle,
    locale: UiLocale,
    mut tile_extra: F,
) where
    B: Bundle,
    F: FnMut(u8, u8) -> B,
{
    for y in 0..GRID_HEIGHT {
        parent
            .spawn(Node {
                flex_direction: FlexDirection::Row,
                column_gap: Val::Px(style.column_gap),
                ..default()
            })
            .with_children(|cells| {
                for x in 0..GRID_WIDTH {
                    spawn_scene_tile(cells, scene, x, y, style, locale, tile_extra(x, y));
                }
            });
    }
}

fn spawn_scene_tile<B: Bundle>(
    cells: &mut ChildSpawnerCommands,
    scene: &Scene,
    x: u8,
    y: u8,
    style: SceneGridStyle,
    locale: UiLocale,
    extra: B,
) {
    let placement = scene.objects.iter().find(|item| item.x == x && item.y == y);
    let (background, prefab) = placement
        .map(|item| (prefab_color(item.kind), Some(item.kind)))
        .unwrap_or((EMPTY_TILE_COLOR, None));
    let node = Node {
        width: Val::Px(style.tile_width),
        height: Val::Px(style.tile_height),
        justify_content: JustifyContent::Center,
        align_items: AlignItems::Center,
        flex_shrink: style.flex_shrink,
        ..default()
    };
    cells
        .spawn((extra, node, BackgroundColor(background)))
        .with_children(|tile| {
            if let Some(prefab) = prefab {
                spawn_prefab(tile, prefab);
            } else {
                tile.spawn((
                    Text::new("·"),
                    crate::theme::text_style(style.placeholder_size, locale),
                    TextColor(Color::WHITE),
                ));
            }
        });
}

#[cfg(feature = "workshop")]
pub(super) fn prefab_name(prefab: Prefab, locale: UiLocale) -> String {
    match prefab {
        Prefab::Building => locale.label("房屋", "房屋", "House"),
        Prefab::Tree => locale.label("树木", "樹木", "Tree"),
        Prefab::Wall => locale.label("石墙", "石牆", "Wall"),
        Prefab::Boat => locale.label("渡船", "渡船", "Boat"),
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
