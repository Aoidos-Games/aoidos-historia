# 持续集成

CI 复用[Cargo 工具链](toolchain.md)，共享平台来源、工具版本、锁文件与 feature 选择。流程存在、实际运行通过和完成桌面冒烟分别记录。

| 触发 | 当前检查 | 后续扩展 |
| --- | --- | --- |
| PR、主分支 | Ubuntu x64 运行 `cargo bootstrap`、`cargo quality` 和 Git hooks 验证。明确识别的纯文档 PR 走 `Merge gate`，主分支推送始终全量检查。 | 按 [Cargo 影响范围](toolchain.md#cargo-入口)缩短 PR 检查。 |
| Nightly 与手动触发 | 每天北京时间 01:23 调度。Ubuntu x64 运行全量质量，Windows x64 和 macOS ARM64 运行 `cargo test --locked --workspace`。Linux x64 并行运行 Miri、AddressSanitizer、Rust 覆盖率和 Luau 覆盖率，分别上传两种报告。 | 补充代表性窗口冒烟、原生边界 sanitizer、模拟和加载基准。 |
| 冷启动与手动触发 | 每周日北京时间 01:43 调度。Ubuntu x64、Windows x64 和 macOS ARM64 从空项目缓存运行全量质量与 Git hooks 验证。 | 以同一提交的冷启动作为缓存效果对照。 |
| 桌面打包 | 各目标平台构建，验证打开应用和发现内置剧本，产物包含必要许可及资源 | 单独演练打包，复查独立于 checkout 的启动与数据路径。 |

- 固定镜像为 `ubuntu-24.04`、`windows-2025` 和 `macos-26`。macOS 只验证 Apple Silicon ARM64，记录 Rust host triple 便于区分镜像供给与编译问题。定时触发与 runner 到位的时间须分别观察。[GitHub 托管镜像](https://github.com/actions/runner-images#available-images)
- PR 只有在合并预览与事件基线一致、差异非空且所有变动都位于 `ai-docs/` 下的 Markdown 时才跳过构建。空差异、基线不匹配、差异读取失败、夹具、配置和未知路径走全量。`Merge gate` 在纯文档分流成功或全量检查成功时通过。全量检查失败、取消或意外跳过时门禁不通过。首次托管成功后，在 `main` 规则集中选取 `Merge gate` 为必需检查。[GitHub 必需检查](https://docs.github.com/en/pull-requests/how-tos/merge-and-close-pull-requests/troubleshooting-required-status-checks)
- Workflow 默认只读权限，发布等确需写入的任务单独授权。PR 只恢复共享缓存，可信 `main` 运行负责发布缓存。Cargo 下载按平台、Rust 版本和 `Cargo.lock` 分键，工具安装按镜像、Rust 版本和工具锁分键，覆盖率工具单独分键。冷启动跳过缓存读写。
- Ubuntu 的常规全量检查试点依赖编译缓存。编译缓存只归档 Cargo 的 `target/debug` 依赖产物目录，保存前按 workspace 成员清理一方构建与测试产物。与下载和工具安装缓存各自分键，发布前检查构建是否成功及清理是否完成。
- 覆盖率按[85% 基准与统计口径](testing.md#覆盖率基准)生成报告。性能用固定夹具、环境和构建配置产出可比较结果，记录原始统计。Miri 优先验证纯 Rust 目标，真实 Luau 和 SQLite 用普通集成或已验证的 sanitizer 路径覆盖。
