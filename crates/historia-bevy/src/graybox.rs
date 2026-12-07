//! 第一人称灰盒入口，将世界区域的进入动作转换为离散会话意图。

mod desktop_smoke;
#[path = "graybox/room.rs"]
mod room;
#[path = "graybox/smoke.rs"]
mod smoke;
#[path = "graybox/story.rs"]
mod story;
#[path = "graybox/view.rs"]
mod view;

use std::{env, process::ExitCode};

use aoidos_foundation::Vec3;
use bevy::{
    input::mouse::AccumulatedMouseMotion,
    log::LogPlugin,
    prelude::*,
    window::{CursorGrabMode, CursorOptions, ExitCondition, PrimaryWindow},
};

use room::{Controls, Player, Room};
use story::Story;

const USAGE: &str = "aoidos-graybox [--smoke]";

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let smoke = match args.as_slice() {
        [] => false,
        [flag] if flag == "--smoke" => true,
        [flag] if flag == "--help" || flag == "-h" => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        _ => {
            eprintln!("Invalid graybox arguments. {USAGE}");
            return ExitCode::FAILURE;
        }
    };

    let story = match Story::new() {
        Ok(story) => story,
        Err(error) => {
            eprintln!("Graybox session initialization failed. {error}");
            return ExitCode::FAILURE;
        }
    };

    match run(story, smoke) {
        AppExit::Success => ExitCode::SUCCESS,
        AppExit::Error(code) => ExitCode::from(code.get()),
    }
}

fn run(story: Story, smoke: bool) -> AppExit {
    let mut app = App::new();
    let plugins = DefaultPlugins
        .set(LogPlugin {
            level: tracing::Level::INFO,
            ..default()
        })
        .set(WindowPlugin {
            primary_window: Some(Window {
                title: "Aoidos Historia | Graybox".to_owned(),
                resolution: (960, 600).into(),
                ..default()
            }),
            exit_condition: if smoke {
                ExitCondition::DontExit
            } else {
                ExitCondition::OnAllClosed
            },
            close_when_requested: !smoke,
            ..default()
        });
    if !desktop_smoke::initialize("Graybox", || {
        app.add_plugins(plugins);
    }) {
        return AppExit::error();
    }

    app.insert_resource(ClearColor(Color::srgb(0.11, 0.16, 0.23)))
        .insert_resource(story)
        .init_resource::<Room>()
        .init_resource::<Player>()
        .init_resource::<Controls>()
        .add_systems(Startup, view::setup)
        // 摄像机和 HUD 在同一帧读取移动后的坐标与已提交的会话快照。
        .add_systems(Update, (step, view::sync).chain());
    if smoke {
        // 冒烟输入替代真实设备，区域检测和 HUD 仍使用正常窗口的更新路径。
        app.init_resource::<smoke::Run>()
            .add_systems(Update, smoke::controls.before(step))
            .add_systems(Update, smoke::finish.after(view::sync));
    } else {
        app.add_systems(Update, sample_controls.before(step));
    }
    app.run()
}

fn sample_controls(
    time: Res<Time>,
    keyboard: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    mouse: Res<AccumulatedMouseMotion>,
    window: Single<(&Window, &mut CursorOptions), With<PrimaryWindow>>,
    mut controls: ResMut<Controls>,
) {
    let (window, mut cursor) = window.into_inner();
    *controls = Controls::default();
    if !window.focused || keyboard.just_pressed(KeyCode::Escape) {
        if cursor.grab_mode != CursorGrabMode::None {
            cursor.grab_mode = CursorGrabMode::None;
            cursor.visible = true;
        }
        return;
    }
    if cursor.grab_mode == CursorGrabMode::None {
        if buttons.just_pressed(MouseButton::Left) {
            cursor.grab_mode = CursorGrabMode::Locked;
            cursor.visible = false;
        }
        return;
    }

    let axis = |positive, negative| {
        f32::from(u8::from(keyboard.pressed(positive)))
            - f32::from(u8::from(keyboard.pressed(negative)))
    };
    *controls = Controls {
        local_motion: Vec3::new(
            axis(KeyCode::KeyD, KeyCode::KeyA),
            0.0,
            axis(KeyCode::KeyS, KeyCode::KeyW),
        ),
        look_pixels: mouse.delta,
        // 限制长帧的位移，恢复运行时避免镜头突跳。
        seconds: time.delta_secs().min(0.1),
    };
}

fn step(
    controls: Res<Controls>,
    room: Res<Room>,
    mut player: ResMut<Player>,
    mut story: ResMut<Story>,
) {
    let start_m = player.center_m;
    if controls.local_motion != Vec3::ZERO || controls.look_pixels != Vec2::ZERO {
        player.step(&controls, &room);
    }
    if story.waiting()
        && let Some(trigger) = room.trigger_crossed(start_m, player.center_m)
    {
        story.enter(trigger);
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used)]

    use aoidos_foundation::FORWARD;
    use historia_core::Minute;

    use super::*;

    #[test]
    fn walking_into_the_zone_commits_one_arrival_and_updates_the_hud() {
        let (mut app, hud) = test_app();

        app.update();
        assert!(app.world().resource::<Story>().waiting());
        walk(&mut app, FORWARD, 10);
        assert!(
            app.world().resource::<Story>().waiting(),
            "movement before the zone"
        );

        walk(&mut app, FORWARD, 10);
        assert!(in_zone(&app), "first crossing ends inside the zone");
        assert_arrival(&app, hud);
        walk(&mut app, Vec3::ZERO, 2);
        assert_arrival(&app, hud);

        walk(&mut app, FORWARD, 20);
        assert!(!in_zone(&app), "player walks beyond the zone");
        assert!(
            (app.world().resource::<Player>().center_m.z + 6.52).abs() < 0.001,
            "north wall stops the player without tunneling"
        );
        walk(&mut app, -FORWARD, 9);
        assert!(in_zone(&app), "reverse path reenters the zone");
        assert_arrival(&app, hud);
    }

    #[test]
    fn crossing_the_zone_corner_between_frames_still_commits_the_arrival() {
        let (mut app, hud) = test_app();
        app.world_mut().resource_mut::<Player>().center_m = Vec3::new(-1.35, 0.9, -2.20);
        app.update();
        assert!(
            !in_zone(&app),
            "the player starts beyond the cyan zone's left edge"
        );
        assert!(app.world().resource::<Story>().waiting());

        walk(&mut app, Vec3::new(1.0, 0.0, 1.0), 1);

        assert!(
            !in_zone(&app),
            "the step ends beyond the cyan zone's front edge"
        );
        assert_arrival(&app, hud);
    }

    #[test]
    fn mouse_yaw_turns_walking_without_changing_eye_height() {
        let mut player = Player::default();
        let (initial_eye_m, initial_rotation) = player.eye_pose();
        player.step(
            &Controls {
                local_motion: FORWARD,
                look_pixels: Vec2::new(std::f32::consts::FRAC_PI_2 / 0.0025, -200.0),
                seconds: 0.1,
            },
            &Room::default(),
        );
        let (eye_m, rotation) = player.eye_pose();
        assert!(eye_m.abs_diff_eq(initial_eye_m + Vec3::new(0.4, 0.0, 0.0), 1e-6));
        let initial_pitch_rad = (initial_rotation * FORWARD).y.asin();
        let expected_y = (initial_pitch_rad + 0.5).sin();
        assert!(((rotation * FORWARD).y - expected_y).abs() < 1e-6);
    }

    fn walk(app: &mut App, local_motion: Vec3, frames: u32) {
        *app.world_mut().resource_mut::<Controls>() = Controls {
            local_motion,
            seconds: 0.1,
            ..default()
        };
        for _ in 0..frames {
            app.update();
        }
    }

    fn test_app() -> (App, Entity) {
        let mut app = App::new();
        app.insert_resource(Story::new().expect("initialize graybox story"))
            .init_resource::<Room>()
            .init_resource::<Player>()
            .init_resource::<Controls>()
            .add_systems(Update, (step, view::sync).chain());
        app.world_mut()
            .spawn((view::FirstPersonCamera, Transform::default()));
        let hud = app
            .world_mut()
            .spawn((view::StoryFeedback, Text::default()))
            .id();
        (app, hud)
    }

    fn in_zone(app: &App) -> bool {
        let world = app.world();
        let center_m = world.resource::<Player>().center_m;
        world
            .resource::<Room>()
            .trigger_crossed(center_m, center_m)
            .is_some()
    }

    fn assert_arrival(app: &App, hud: Entity) {
        let story = app.world().resource::<Story>();
        assert!(!story.waiting());
        assert_eq!(
            story
                .arrival_moment()
                .expect("one committed arrival")
                .minute,
            Minute(1)
        );
        assert_eq!(
            app.world().get::<Text>(hud).expect("story HUD").0,
            "Minute 1 | You reached the marked area."
        );
    }
}
