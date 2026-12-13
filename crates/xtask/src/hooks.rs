//! 复用 `aoidos-xtask::hooks` 为当前 Git 仓库安装本机 Rust hooks。

use crate::Result;
use crate::paths::Project;

const XTASK_PACKAGE: &str = "xtask";
const HOOK_BINARY: &str = "historia-git-hook";

pub(crate) fn install(project: &Project) -> Result {
    aoidos_xtask::hooks::install(project.kit(), XTASK_PACKAGE, HOOK_BINARY, true)
}

/// 仅编译 Git hook 可执行文件，供本地增量验证复核构建边界。
pub(crate) fn check_build(project: &Project) -> Result {
    aoidos_xtask::hooks::check_build(project.kit(), XTASK_PACKAGE, HOOK_BINARY, true)
}
