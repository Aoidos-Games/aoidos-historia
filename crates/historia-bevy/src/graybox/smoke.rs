//! 用可控步长穿过区域两次，并等待窗口的 GPU 图像回读。

use aoidos_foundation::{FORWARD, Vec3};
use bevy::{
    prelude::*,
    render::view::screenshot::{Screenshot, ScreenshotCaptured},
};

use super::{
    room::{Controls, Player},
    story::Story,
    view::StoryFeedback,
};

const FORWARD_STEPS: u32 = 40;
const REVERSE_STEPS: u32 = 20;
const CAPTURE_FRAME: u32 = FORWARD_STEPS + REVERSE_STEPS + 5;

#[derive(Default, Resource)]
pub(super) struct Run {
    frames: u32,
}

pub(super) fn controls(mut run: ResMut<Run>, mut controls: ResMut<Controls>) {
    let local_motion = match run.frames {
        frame if frame < FORWARD_STEPS => FORWARD,
        frame if frame < FORWARD_STEPS + REVERSE_STEPS => -FORWARD,
        _ => Vec3::ZERO,
    };
    *controls = Controls {
        local_motion,
        seconds: 0.1,
        ..default()
    };
    run.frames += 1;
}

pub(super) fn finish(
    mut commands: Commands,
    run: Res<Run>,
    clock: Res<Time<Real>>,
    player: Res<Player>,
    story: Res<Story>,
    hud: Single<&Text, With<StoryFeedback>>,
    mut exit: MessageWriter<AppExit>,
) {
    if clock.elapsed_secs() > 30.0 {
        eprintln!("Graybox smoke: timed out waiting for the rendered window.");
        exit.write(AppExit::error());
    } else if run.frames == FORWARD_STEPS && (player.center_m.z + 6.52).abs() > 0.001 {
        eprintln!(
            "Graybox smoke: expected wall contact at z = -6.52 m, got {} m.",
            player.center_m.z
        );
        exit.write(AppExit::error());
    } else if run.frames == CAPTURE_FRAME {
        if story.arrival_moment().is_none() || hud.0 != story.feedback() {
            eprintln!("Graybox smoke: the HUD did not display the single committed arrival event.");
            exit.write(AppExit::error());
            return;
        }
        commands
            .spawn(Screenshot::primary_window())
            .observe(captured);
    }
}

fn captured(event: On<ScreenshotCaptured>, mut exit: MessageWriter<AppExit>) {
    let width = event.image.width();
    let height = event.image.height();
    // 返回路线结束时青色标记位于画面下半部中央，HUD 位于更下方。
    let shows_zone = (height / 2..height * 4 / 5).step_by(4).any(|y| {
        (width * 2 / 5..width * 3 / 5).step_by(4).any(|x| {
            event.image.get_color_at(x, y).is_ok_and(|pixel| {
                let pixel = pixel.to_srgba();
                pixel.red < 0.35 && pixel.green > 0.6 && pixel.blue > 0.6
            })
        })
    });
    if shows_zone {
        println!(
            "Graybox smoke: wall collision, one arrival timeline entry, and window render verified."
        );
        exit.write(AppExit::Success);
    } else {
        eprintln!("Graybox smoke: window capture did not show the cyan arrival zone.");
        exit.write(AppExit::error());
    }
}
