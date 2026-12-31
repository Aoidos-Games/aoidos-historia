//! 为桌面主进程安装原生崩溃日志。常规日志仍由 Bevy 管理。

use std::io::{self, Write};

use aoidos_platform::{cache_dir, crash::install_crash_handler};

use crate::APP_DIRECTORY;

#[cfg(test)]
mod tests;

pub(super) fn install() {
    let directory = cache_dir(APP_DIRECTORY).map(|path| path.join("crashes"));
    // 平台入口只接受 UTF-8。无法表示的原生路径交由临时目录回退，避免有损转换。
    if let Some(path) = directory.as_deref().and_then(|path| path.to_str()) {
        match install_crash_handler(path, APP_DIRECTORY) {
            Ok(_) => return,
            Err(error) => {
                // stderr 也可能不可写，不能因此中断回退或启动。
                let _ = writeln!(
                    io::stderr().lock(),
                    "无法在 {path} 创建崩溃日志，将尝试系统临时目录。{error}"
                );
            }
        }
    }
    if let Err(error) = install_crash_handler("", APP_DIRECTORY) {
        let _ = writeln!(
            io::stderr().lock(),
            "无法安装崩溃日志处理器，将继续启动。{error}"
        );
    }
}
