//! 以米制包围盒描述灰盒地面、静态墙面和叙事区域。

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use aoidos_foundation::{Aabb, Quat, Vec3, slide_xz, view_rotation};
use bevy::{math::Vec2, prelude::Resource};

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) struct TriggerId(&'static str);

pub(super) const ARRIVAL_TRIGGER: TriggerId = TriggerId("historia:graybox/arrival-trigger");

pub(super) struct Trigger {
    id: TriggerId,
    pub bounds: Aabb,
}

pub(super) const FLOOR_SIZE_M: f32 = 14.4;
pub(super) const WALL_COUNT: usize = 4;
const HALF_BODY_M: Vec3 = Vec3::new(0.28, 0.9, 0.28);
const EYE_HEIGHT_M: f32 = 1.65;
const WALK_M_PER_SECOND: f32 = 4.0;
const RAD_PER_PIXEL: f32 = 0.0025;
const PITCH_LIMIT_RAD: f32 = FRAC_PI_2 - 0.01;

#[derive(Resource)]
pub(super) struct Room {
    pub solids: [Aabb; WALL_COUNT + 2],
    pub arrival: Trigger,
}

impl Default for Room {
    fn default() -> Self {
        let rectangle = |x, y, z, width, height, length| {
            Aabb::from_center_size(Vec3::new(x, y, z), Vec3::new(width, height, length))
        };
        Self {
            solids: [
                rectangle(0.0, 1.5, -7.0, FLOOR_SIZE_M, 3.0, 0.4),
                rectangle(0.0, 1.5, 7.0, FLOOR_SIZE_M, 3.0, 0.4),
                rectangle(-7.0, 1.5, 0.0, 0.4, 3.0, FLOOR_SIZE_M),
                rectangle(7.0, 1.5, 0.0, 0.4, 3.0, FLOOR_SIZE_M),
                rectangle(-2.8, 0.55, 0.3, 1.3, 1.1, 2.0),
                rectangle(3.0, 0.9, -1.0, 1.6, 1.8, 1.8),
            ],
            arrival: Trigger {
                id: ARRIVAL_TRIGGER,
                bounds: rectangle(0.0, 1.0, -3.25, 2.5, 2.0, 2.5),
            },
        }
    }
}

impl Room {
    pub fn trigger_crossed(&self, start_m: Vec3, end_m: Vec3) -> Option<TriggerId> {
        // 碰撞扫掠先走 X 再走 Z。检测受墙面约束后的两段路径，含端点与区域边界。
        let turn_m = Vec3::new(end_m.x, start_m.y, start_m.z);
        let zone = self.arrival.bounds;
        (zone.intersects_axis_segment(start_m, turn_m)
            || zone.intersects_axis_segment(turn_m, end_m))
        .then_some(self.arrival.id)
    }
}

#[derive(Default, Resource)]
pub(super) struct Controls {
    pub local_motion: Vec3,
    pub look_pixels: Vec2,
    pub seconds: f32,
}

#[derive(Resource)]
pub(super) struct Player {
    pub center_m: Vec3,
    yaw_rad: f32,
    pitch_rad: f32,
}

impl Default for Player {
    fn default() -> Self {
        Self {
            center_m: Vec3::new(0.0, HALF_BODY_M.y, 5.0),
            yaw_rad: 0.0,
            pitch_rad: -0.12,
        }
    }
}

impl Player {
    pub fn step(&mut self, controls: &Controls, room: &Room) {
        self.yaw_rad =
            (self.yaw_rad - controls.look_pixels.x * RAD_PER_PIXEL + PI).rem_euclid(TAU) - PI;
        self.pitch_rad = (self.pitch_rad - controls.look_pixels.y * RAD_PER_PIXEL)
            .clamp(-PITCH_LIMIT_RAD, PITCH_LIMIT_RAD);
        let motion_m = view_rotation(self.yaw_rad, 0.0)
            * controls.local_motion.clamp_length_max(1.0)
            * (WALK_M_PER_SECOND * controls.seconds);
        // 只有 XZ 位移进入扫掠，俯仰不会抬高脚底或让移动钻入地面。
        self.center_m = slide_xz(self.center_m, HALF_BODY_M, motion_m, &room.solids);
    }

    pub fn eye_pose(&self) -> (Vec3, Quat) {
        let eye_m = Vec3::new(self.center_m.x, EYE_HEIGHT_M, self.center_m.z);
        (eye_m, view_rotation(self.yaw_rad, self.pitch_rad))
    }
}
