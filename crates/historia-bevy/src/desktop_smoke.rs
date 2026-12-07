//! 需要可操作启动提示的桌面入口通过此模块识别图形适配器错误。

use std::any::Any;
use std::panic::{self, AssertUnwindSafe};
use std::sync::Arc;
use std::thread;

pub(super) fn initialize(context: &str, build_plugins: impl FnOnce()) -> bool {
    // Bevy 0.20 在装配 RenderPlugin 时同步查找适配器，无适配器时以 panic 报告。
    // 仅在本次插件装配期间改写该错误，其他线程和其他 panic 仍执行原有处理。
    let startup_thread = thread::current().id();
    let previous = Arc::new(panic::take_hook());
    let handler = Arc::clone(&previous);
    panic::set_hook(Box::new(move |info| {
        if thread::current().id() != startup_thread || !missing_adapter(info.payload()) {
            handler(info);
        }
    }));

    let result = panic::catch_unwind(AssertUnwindSafe(build_plugins));
    panic::set_hook(Box::new(move |info| previous(info)));
    match result {
        Ok(()) => true,
        Err(payload) if missing_adapter(payload.as_ref()) => {
            let detail = "no compatible graphics adapter. Install a graphics driver or a software Vulkan driver (Mesa lavapipe on Linux).";
            if tracing::event_enabled!(tracing::Level::ERROR, context, message) {
                tracing::error!(context, "{context}: {detail}");
            } else {
                // 启动诊断也是 CLI 失败输出，日志尚未装配或被过滤时仍须在 stderr 可见。
                eprintln!("{context}: {detail}");
            }
            false
        }
        Err(payload) => panic::resume_unwind(payload),
    }
}

fn missing_adapter(payload: &(dyn Any + Send)) -> bool {
    payload
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
        .is_some_and(|message| message.starts_with("Unable to find a GPU!"))
}
