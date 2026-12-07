//! 工坊提供的内置场景布局。

use historia_luau::{Placement, Prefab, Scene};

/// 返回渡口模板场景。
pub fn ferry_scene() -> Scene {
    Scene {
        objects: vec![
            Placement {
                kind: Prefab::Building,
                x: 3,
                y: 2,
            },
            Placement {
                kind: Prefab::Boat,
                x: 6,
                y: 4,
            },
            Placement {
                kind: Prefab::Tree,
                x: 1,
                y: 1,
            },
            Placement {
                kind: Prefab::Tree,
                x: 6,
                y: 1,
            },
        ],
    }
}

/// 返回村落模板场景。
pub fn village_scene() -> Scene {
    Scene {
        objects: vec![
            Placement {
                kind: Prefab::Building,
                x: 2,
                y: 2,
            },
            Placement {
                kind: Prefab::Building,
                x: 5,
                y: 2,
            },
            Placement {
                kind: Prefab::Wall,
                x: 3,
                y: 4,
            },
            Placement {
                kind: Prefab::Tree,
                x: 0,
                y: 1,
            },
            Placement {
                kind: Prefab::Tree,
                x: 7,
                y: 1,
            },
        ],
    }
}
