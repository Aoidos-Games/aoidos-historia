//! 可编辑剧本场景网格数据与校验。

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

/// 工作坊临时暂存子目录名，包发现阶段会忽略该目录。
pub(crate) const STAGING_DIR: &str = ".workshop";
const MAX_OBJECTS: usize = 48;
const COLUMNS: u8 = 8;
const ROWS: u8 = 6;

/// 场景中可摆放的美术占位物件。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub enum Prefab {
    Building,
    Tree,
    Wall,
    Boat,
}

/// 一个占用网格单元的场景物件。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Placement {
    pub kind: Prefab,
    pub x: u8,
    pub y: u8,
}

/// 使用 8×6 网格描述的可编辑场景。
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scene {
    #[serde(default)]
    pub objects: Vec<Placement>,
}

impl Scene {
    /// 返回渡口模板场景。
    pub fn ferry() -> Self {
        Self {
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
    pub fn village() -> Self {
        Self {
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

    /// 检查边界、占位数量与网格单元唯一性。
    pub fn validate(&self) -> Result<(), String> {
        if self.objects.len() > MAX_OBJECTS {
            return Err(format!("场景物件最多为 {MAX_OBJECTS} 个"));
        }
        let mut cells = BTreeSet::new();
        for placement in &self.objects {
            if placement.x >= COLUMNS || placement.y >= ROWS {
                return Err(format!(
                    "场景位置 ({}, {}) 超出 8×6 网格",
                    placement.x, placement.y
                ));
            }
            if !cells.insert((placement.x, placement.y)) {
                return Err(format!(
                    "场景位置 ({}, {}) 被重复占用",
                    placement.x, placement.y
                ));
            }
        }
        Ok(())
    }
}
