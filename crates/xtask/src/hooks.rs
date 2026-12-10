//! 复用 `aoidos-xtask::hooks` 为当前 Git 仓库安装本机 Rust hooks。

use crate::Result;
use crate::paths::Project;

const XTASK_PACKAGE: &str = "xtask";
const HOOK_BINARY: &str = "historia-git-hook";

fn kit_project(project: &Project) -> Result<aoidos_xtask::paths::Project> {
    aoidos_xtask::paths::Project::from_root(project.root().to_path_buf()).require_local_toolchain()
}

pub(crate) fn install(project: &Project) -> Result {
    let kit = kit_project(project)?;
    aoidos_xtask::hooks::install(&kit, XTASK_PACKAGE, HOOK_BINARY, true)
}

/// 仅编译 Git hook 可执行文件，供本地增量验证复核构建边界。
pub(crate) fn check_build(project: &Project) -> Result {
    let kit = kit_project(project)?;
    aoidos_xtask::hooks::check_build(&kit, XTASK_PACKAGE, HOOK_BINARY, true)
}
