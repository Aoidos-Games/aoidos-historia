//! 桌面应用跨页面导航状态与工坊交接请求。

use std::path::PathBuf;
use std::sync::Arc;

use bevy::prelude::*;
use historia_luau::Scenario;

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq, States)]
pub(crate) enum Page {
    #[default]
    Menu,
    Loading,
    InSession,
    Workshop,
}

#[derive(Default, Resource)]
pub(crate) struct EditorRequest {
    pub catalog: Option<PathBuf>,
    pub official_catalog: Option<PathBuf>,
    pub open: Option<PathBuf>,
    pub copy: bool,
    pub fresh: bool,
    pub(crate) prepared_preview: Option<Arc<Scenario>>,
    pub(crate) preview_active: bool,
    pub(crate) console_open: bool,
    pub(crate) trace_lines: Vec<String>,
    pub rescan: bool,
    pub diagnostic: Option<String>,
}
