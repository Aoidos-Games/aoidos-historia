//! 桌面应用跨页面导航状态与菜单打开工坊的单向路径请求。

use std::path::PathBuf;

use bevy::prelude::*;

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq, States)]
pub(crate) enum Page {
    #[default]
    Menu,
    Loading,
    InSession,
    Workshop,
}

/// 菜单发往工坊的单向打开请求，仅携带目录与打开模式路径参数。
#[derive(Default, Resource)]
pub(crate) struct WorkshopOpenRequest {
    pub catalog: Option<PathBuf>,
    pub official_catalog: Option<PathBuf>,
    pub open: Option<PathBuf>,
    pub copy: bool,
    pub fresh: bool,
}
