//! 跨页面工坊与会话宿主之间的单向窄交接资源。

use std::sync::Arc;

use bevy::prelude::*;
use historia_luau::Scenario;

use crate::navigation::WorkshopOpenRequest;

/// 工坊页面接收的打开请求。
#[derive(Default, Deref, DerefMut, Resource)]
pub(crate) struct WorkshopOpen(pub(crate) WorkshopOpenRequest);

/// 工坊发往会话宿主的单向命令。
#[derive(Default, Resource)]
pub(crate) struct WorkshopCommand {
    pub(crate) prepared_preview: Option<Arc<Scenario>>,
    pub(crate) rescan: bool,
}

/// 会话宿主投影给工坊的单向试玩状态。
#[derive(Default, Resource)]
pub(crate) struct PreviewStatus {
    pub(crate) active: bool,
    pub(crate) trace_lines: Vec<String>,
}

/// 工坊与试玩态共享的调试控制台开关与诊断信息，通过明确方法读写。
#[derive(Default, Resource)]
pub(crate) struct WorkshopFeedback {
    console_open: bool,
    diagnostic: Option<String>,
}

impl WorkshopFeedback {
    pub(crate) fn console_open(&self) -> bool {
        self.console_open
    }

    pub(crate) fn set_console_open(&mut self, open: bool) {
        self.console_open = open;
    }

    pub(crate) fn toggle_console(&mut self) {
        self.console_open = !self.console_open;
    }

    pub(crate) fn diagnostic(&self) -> Option<&str> {
        self.diagnostic.as_deref()
    }

    pub(crate) fn set_diagnostic(&mut self, diagnostic: impl Into<String>) {
        self.diagnostic = Some(diagnostic.into());
    }

    pub(crate) fn replace_diagnostic(&mut self, diagnostic: Option<String>) {
        self.diagnostic = diagnostic;
    }

    pub(crate) fn clear_diagnostic(&mut self) {
        self.diagnostic = None;
    }

    pub(crate) fn reset(&mut self) {
        self.console_open = false;
        self.diagnostic = None;
    }
}
