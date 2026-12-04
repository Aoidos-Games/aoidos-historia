# 持续集成

CI 复用[Cargo 工具链](toolchain.md)，共享平台来源、工具版本、锁文件与 feature 选择。流程存在、实际运行通过和完成桌面冒烟分别记录。

工作流定义触发条件和作业依赖。检出后，[路径分类 Action](../../.github/actions/changed-paths/action.yml)计算是否需要全量检查和依赖审计，[Rust 工具链 Action](../../.github/actions/project-toolchain/action.yml)负责恢复共享下载缓存、安装锁定 Rust 和记录宿主平台。缓存发布条件由调用作业控制。PR 由工作流入口统一触发，纯文档分流在工作流内部完成，以便每个 PR 都能得到合并门禁结果。

| 触发 | 当前检查 | 后续扩展 |
| --- | --- | --- |
| PR、主分支 | Ubuntu x64 运行 `cargo bootstrap`、`cargo quality` 和 Git hooks 验证。PR 变更 Cargo 清单、锁文件或审计配置和入口时运行依赖审计。明确识别的纯文档 PR 走 `Merge gate`，每次主分支推送运行全量质量检查。 | 按 [Cargo 影响范围](toolchain.md#cargo-入口)缩短 PR 检查。 |
| Nightly 与手动触发 | 每天北京时间 01:23 同时调度 Ubuntu 全量质量、Windows 和 macOS ARM64 锁定测试，以及 Linux 依赖审计、桌面冒烟、Miri、AddressSanitizer 和两种覆盖率。手动触发运行同一组检查。 | 补充原生边界 sanitizer、模拟和加载基准。 |
| 冷启动与手动触发 | 每周日北京时间 01:43 调度。Ubuntu x64、Windows x64 和 macOS ARM64 从空项目缓存运行全量质量与 Git hooks 验证。 | 以同一提交的冷启动作为缓存效果对照。 |
| 桌面打包 | 各目标平台构建，验证打开应用和发现内置剧本，产物包含必要许可及资源 | 单独演练打包，复查独立于 checkout 的启动与数据路径。 |

- 固定镜像为 `ubuntu-24.04`、`windows-2025` 和 `macos-26`。macOS 验证 Apple Silicon ARM64。Nightly 的三个质量任务使用同一矩阵，各自呈现结果。矩阵关闭 `fail-fast`，单个平台运行失败时其余作业继续。记录 Rust host triple，并分别记录调度与 runner 到位时间。[GitHub 托管镜像](https://github.com/actions/runner-images#available-images)
- PR 只有在合并预览与事件基线一致、差异非空且所有变动都位于 `ai-docs/` 下的 Markdown 时才跳过构建。空差异、基线不匹配、差异读取失败、夹具、配置和未知路径走全量。质量检查或应运行的审计失败、取消或意外跳过时，`Merge gate` 拒绝放行。`main-locked` 要求 GitHub Actions 的 `Merge gate`。PR 的新运行替换同一 PR 的旧运行，每次主分支推送使用独立并发组。[GitHub 必需检查](https://docs.github.com/en/pull-requests/how-tos/merge-and-close-pull-requests/troubleshooting-required-status-checks)
- Linux 桌面冒烟用 Xvfb 与 Mesa lavapipe 运行内置《渡口茶棚》，校验第 5 分钟有 2 条时间线记录，并检查缺少图形适配器时的错误退出。
- 审计复用 [Cargo 工具链](toolchain.md#cargo-入口)，每次获取 RustSec 公告。Dependabot 每周检查 Cargo 和 Actions 更新。私密报告入口见[安全问题报告](../../SECURITY.md)。
- Workflow 默认只读权限，发布等确需写入的任务单独授权。PR 只恢复共享缓存，可信 `main` 运行负责发布缓存。Cargo 下载按平台、Rust 版本和 `Cargo.lock` 分键，工具安装按镜像、Rust 版本和工具锁分键，覆盖率工具单独分键。冷启动跳过缓存读写。
- Ubuntu 的常规全量检查试点依赖编译缓存。编译缓存只归档 Cargo 的 `target/debug` 依赖产物目录，保存前按 workspace 成员清理一方构建与测试产物。与下载和工具安装缓存各自分键，发布前检查构建是否成功及清理是否完成。
- 覆盖率按[85% 基准与统计口径](testing.md#覆盖率基准)生成报告。性能用固定夹具、环境和构建配置产出可比较结果，记录原始统计。Miri 优先验证纯 Rust 目标，真实 Luau 和 SQLite 用普通集成或已验证的 sanitizer 路径覆盖。
