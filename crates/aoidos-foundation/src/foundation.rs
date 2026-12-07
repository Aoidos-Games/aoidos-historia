//! 以米和弧度表达右手世界空间，局部前方为 -Z。

pub use glam::{Quat, Vec3};

/// 世界空间的上方。
pub const UP: Vec3 = Vec3::Y;

/// 无旋转时的局部前方。
pub const FORWARD: Vec3 = Vec3::NEG_Z;

/// 使用 YXZ 顺序生成单位四元数。偏航绕 +Y，俯仰绕局部 +X，单位为弧度。
pub fn view_rotation(yaw_rad: f32, pitch_rad: f32) -> Quat {
    Quat::from_euler(glam::EulerRot::YXZ, yaw_rad, pitch_rad, 0.0)
}

/// 以米为单位的轴对齐包围盒。
#[derive(Clone, Copy, Debug)]
pub struct Aabb {
    min: Vec3,
    max: Vec3,
}

impl Aabb {
    /// 由中心和各轴完整尺寸构造包围盒。调用者提供有限坐标和非负尺寸。
    pub fn from_center_size(center_m: Vec3, size_m: Vec3) -> Self {
        let half_size_m = size_m * 0.5;
        Self {
            min: center_m - half_size_m,
            max: center_m + half_size_m,
        }
    }

    /// 返回中心坐标，单位为米。
    pub fn center(self) -> Vec3 {
        (self.min + self.max) * 0.5
    }

    /// 返回各轴完整尺寸，单位为米。
    pub fn size(self) -> Vec3 {
        self.max - self.min
    }

    /// 检查轴对齐线段是否与闭包围盒相交。两端点最多在一个坐标轴上不同。
    pub fn intersects_axis_segment(self, start_m: Vec3, end_m: Vec3) -> bool {
        start_m.min(end_m).cmple(self.max).all() && start_m.max(end_m).cmpge(self.min).all()
    }
}

/// 移动轴对齐物体的中心，先扫掠 X 再扫掠 Z，保留原高度。
/// 调用者提供有限坐标、非负半尺寸和未穿入静态包围盒的初始位置。
pub fn slide_xz(center_m: Vec3, half_size_m: Vec3, displacement_m: Vec3, solids: &[Aabb]) -> Vec3 {
    let mut center_m = center_m;
    center_m.x = sweep_axis(center_m, half_size_m, displacement_m.x, solids, 0, 2);
    center_m.z = sweep_axis(center_m, half_size_m, displacement_m.z, solids, 2, 0);
    center_m
}

fn sweep_axis(
    center_m: Vec3,
    half_size_m: Vec3,
    displacement_m: f32,
    solids: &[Aabb],
    axis: usize,
    across: usize,
) -> f32 {
    let origin_m = center_m[axis];
    let mut target_m = origin_m + displacement_m;
    for solid in solids {
        // 用物体半尺寸扩张静态盒，扫掠物体中心点。
        let min = solid.min - half_size_m;
        let max = solid.max + half_size_m;
        if center_m.y <= min.y
            || center_m.y >= max.y
            || center_m[across] <= min[across]
            || center_m[across] >= max[across]
        {
            continue;
        }
        if displacement_m > 0.0 && origin_m <= min[axis] {
            target_m = target_m.min(min[axis]);
        } else if displacement_m < 0.0 && origin_m >= max[axis] {
            target_m = target_m.max(max[axis]);
        }
    }
    target_m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sweeping_hits_thin_wall_and_allows_sliding_along_it() {
        let wall = Aabb::from_center_size(Vec3::new(2.0, 1.0, 0.0), Vec3::new(0.2, 2.0, 5.0));
        let start_m = Vec3::new(0.0, 1.0, 0.0);
        let half_size_m = Vec3::new(0.25, 1.0, 0.25);
        let contact_m = slide_xz(start_m, half_size_m, Vec3::new(5.0, 4.0, -1.0), &[wall]);
        assert!(contact_m.abs_diff_eq(Vec3::new(1.65, 1.0, -1.0), 1e-6));
        assert_eq!(
            slide_xz(contact_m, half_size_m, Vec3::X, &[wall]),
            contact_m
        );
        assert_eq!(
            slide_xz(contact_m, half_size_m, Vec3::NEG_X, &[wall]),
            contact_m - Vec3::X
        );
    }
}
