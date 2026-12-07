//! 将基础库坐标映射为 Bevy 相机、网格和 HUD。

use aoidos_foundation::{Aabb, Quat, Vec3};
use bevy::prelude::*;

use super::{
    room::{FLOOR_SIZE_M, Player, Room, WALL_COUNT},
    story::Story,
};

#[derive(Component)]
pub(super) struct FirstPersonCamera;

#[derive(Component)]
pub(super) struct StoryFeedback;

pub(super) fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    room: Res<Room>,
    player: Res<Player>,
    story: Res<Story>,
) {
    commands.spawn((
        Mesh3d(meshes.add(Plane3d::default().mesh().size(FLOOR_SIZE_M, FLOOR_SIZE_M))),
        MeshMaterial3d(materials.add(Color::srgb(0.32, 0.39, 0.47))),
    ));

    let walls = materials.add(Color::srgb(0.45, 0.52, 0.58));
    let obstacles = materials.add(Color::srgb(0.64, 0.43, 0.26));
    for (index, bounds) in room.solids.iter().copied().enumerate() {
        let material = if index < WALL_COUNT {
            &walls
        } else {
            &obstacles
        };
        let (mesh, transform) = box_mesh(bounds);
        commands.spawn((
            Mesh3d(meshes.add(mesh)),
            MeshMaterial3d(material.clone()),
            transform,
        ));
    }

    let zone = room.arrival.bounds;
    let (marker, transform) = box_mesh(Aabb::from_center_size(
        Vec3::new(zone.center().x, 0.025, zone.center().z),
        Vec3::new(zone.size().x, 0.05, zone.size().z),
    ));
    commands.spawn((
        Mesh3d(meshes.add(marker)),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgb(0.16, 0.82, 0.87),
            unlit: true,
            ..default()
        })),
        transform,
    ));

    commands.spawn((
        DirectionalLight::default(),
        Transform::from_rotation(Quat::from_rotation_x(-1.0) * Quat::from_rotation_y(0.55)),
    ));
    let (eye_m, rotation) = player.eye_pose();
    commands.spawn((
        Camera3d::default(),
        FirstPersonCamera,
        camera_transform(eye_m, rotation),
    ));

    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: px(18),
                bottom: px(18),
                right: px(18),
                padding: UiRect::all(px(14)),
                row_gap: px(4),
                flex_direction: FlexDirection::Column,
                ..default()
            },
            BackgroundColor(Color::srgba(0.07, 0.11, 0.16, 0.9)),
        ))
        .with_children(|hud| {
            hud.spawn((
                StoryFeedback,
                Text::new(story.feedback()),
                TextFont::from_font_size(21.0),
                TextColor(Color::srgb(0.67, 0.94, 0.94)),
            ));
            hud.spawn((
                Text::new("Click to lock mouse   |   WASD to walk   |   Esc to release"),
                TextFont::from_font_size(15.0),
                TextColor(Color::srgb(0.85, 0.88, 0.91)),
            ));
        });
}

fn box_mesh(bounds: Aabb) -> (Cuboid, Transform) {
    (
        Cuboid {
            half_size: bounds.size() * 0.5,
        },
        Transform::from_translation(bounds.center()),
    )
}

fn camera_transform(translation: Vec3, rotation: Quat) -> Transform {
    Transform::from_translation(translation).with_rotation(rotation)
}

pub(super) fn sync(
    player: Res<Player>,
    story: Res<Story>,
    mut camera: Single<&mut Transform, With<FirstPersonCamera>>,
    mut feedback: Single<&mut Text, With<StoryFeedback>>,
) {
    if player.is_changed() {
        let (eye_m, rotation) = player.eye_pose();
        **camera = camera_transform(eye_m, rotation);
    }
    if story.is_changed() {
        feedback.0 = story.feedback();
    }
}

#[cfg(test)]
mod tests {
    use aoidos_foundation::{FORWARD, UP, view_rotation};

    use super::*;

    #[test]
    fn projects_foundation_pose_into_bevy_camera_axes() {
        let translation = Vec3::new(2.0, 1.65, -4.0);
        let pitch = 0.25;
        let yaw = std::f32::consts::FRAC_PI_2;
        let rotation = view_rotation(yaw, pitch);
        let transform = camera_transform(translation, rotation);

        assert_eq!(transform.translation, translation);
        assert_eq!(transform.rotation, rotation);
        assert_eq!(
            *camera_transform(translation, Quat::IDENTITY).forward(),
            FORWARD
        );
        assert_eq!(*camera_transform(translation, Quat::IDENTITY).up(), UP);
        let expected = Vec3::new(-pitch.cos(), pitch.sin(), 0.0);
        assert!((*transform.forward()).abs_diff_eq(expected, 1e-6));
    }
}
