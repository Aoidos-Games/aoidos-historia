//! 桌面应用跨页面导航状态与菜单打开工坊的单向路径请求。

#[cfg(feature = "workshop")]
use std::path::PathBuf;

#[cfg(feature = "workshop")]
use historia_core::Id;

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub(crate) enum Page {
    #[default]
    Menu,
    Loading,
    InSession,
    #[cfg(feature = "workshop")]
    Workshop,
}

/// 菜单发往工坊的单向打开请求。`scene` 指定要编辑的叙事场景，为空时打开包的 `default_scene`。
#[cfg(feature = "workshop")]
#[derive(Default)]
pub(crate) struct WorkshopOpenRequest {
    pub catalog: Option<PathBuf>,
    pub official_catalog: Option<PathBuf>,
    pub open: Option<PathBuf>,
    pub scene: Option<Id>,
    pub copy: bool,
    pub fresh: bool,
}
