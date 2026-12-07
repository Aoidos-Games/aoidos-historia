# 持续集成

CI 复用[Cargo 工具链](toolchain.md)，共享平台来源、工具版本、锁文件与 feature 选择。流程存在、实际运行通过和完成桌面冒烟分别记录。

工作流定义触发条件和作业依赖。[变更路径 Action](../../.github/actions/changed-paths/action.yml)调用 `cargo test-plan --ci` 计算变更域、受影响包闭包与诊断开关，[Rust 工具链 Action](../../.github/actions/project-toolchain/action.yml)按作业请求恢复共享下载缓存并安装最小 Rust 工具链及所需组件，[工具缓存 Action](../../.github/actions/cargo-tool-cache/action.yml)按工具单独恢复/保存锁定外部工具，[依赖缓存 Action](../../.github/actions/rust-deps-cache/action.yml)按 profile 恢复/保存 `target/debug` 第三方依赖层并在保存前清理一方产物，[Linux APT Action](../../.github/actions/linux-apt-install/action.yml)与[桌面宿主前置 Action](../../.github/actions/linux-desktop-prereqs/action.yml)提供带重试的 Ubuntu 系统依赖安装。

| 工作流 / 触发 | 当前检查 | 后续扩展 |
| --- | --- | --- |
| `ci.yml`（PR、主分支推送） | 顶层 `paths-ignore` 跳过纯 Markdown 与根目录 `LICENSE`。`changes` 计算路径计划后并行调度 `format`（`cargo format --changed --check`）、`lint-clippy`（受影响 Rust 包）、`lint-luau`（`layering` / `luau` / `scenarios` / `negative-luau`）、`dependency-audit`（PR 与 `main` 均在清单/配置变更时运行）、`runner-tests`、`check`（受影响包 `test-rust` 及受影响时的 Git hooks）、条件 `miri` 与 `sanitize-asan`。`main` 上代码、依赖或调度检查范围未全量覆盖时，由 `main-full-tests` 补跑 `--workspace`。 | 按实际需要补充条件增量性能或打包检查。 |
| `nightly.yml`（每日与手动触发） | 每天北京时间 01:23 同时调度三平台 `full-tests`（Ubuntu / Windows / macOS ARM64 的 `test-rust --workspace`）、Ubuntu `full-lint`（`format`、`lint`、`scenarios`、`negative-luau`、`dependency-audit`、Git hooks）、`desktop-smoke` 与 `diagnostics`（Miri、AddressSanitizer、Rust 覆盖率和 Luau 覆盖率）。 | 补充原生边界、模拟和加载基准。 |
| `cold-start.yml`（每周与手动触发） | 每周日北京时间 01:43 调度。Ubuntu x64、Windows x64 和 macOS ARM64 从空项目缓存运行 `cargo bootstrap`、`cargo quality` 与 Git hooks 验证。 | 以同一提交的冷启动作为缓存效果对照。 |
| 桌面发布（规划） | 发布工作流待接入。 | 通过 [Cargo 打包入口](toolchain.md)从同一提交生成三平台便携包。对下载的归档在 checkout 外验证启动和数据路径，由维护者批准发布通过验收的同一批产物。记录源提交、版本、目标平台与归档 SHA-256。 |

- 固定镜像为 `ubuntu-24.04`、`windows-2025` 和 `macos-26`。macOS 验证 Apple Silicon ARM64。Nightly 和冷启动的三平台矩阵关闭 `fail-fast`，单个平台运行失败时其余作业继续。记录 Rust host triple。
- Rust 全量检查和选中桌面包的分域检查均覆盖默认游戏与全部桌面 feature，包括工坊及灰盒。原生桌面冒烟使用默认游戏构建。
- [CI 工作流](../../.github/workflows/ci.yml)在 `on.push` 与 `on.pull_request` 对全仓 Markdown 与根目录 `LICENSE` 使用同一排除规则，纯文档变更直接跳过 `Detect changed paths`。代码与文档一起改动时，选择器按代码计算检查范围。空差异、基线缺失、未知路径或 `ai-docs/` 下非 Markdown 文件由 `test-plan --ci` 保守回退全量检查。PR 新运行替换同一 PR 的旧运行，每次主分支推送使用独立并发组。`main-locked` 规则集要求通过 PR 合并，并允许纯文档 PR 跳过检查。
- Linux 桌面冒烟用 Xvfb 与 Mesa lavapipe 运行验证剧本的默认场景《渡口茶棚》（`verification/ferry`），校验第 5 分钟有 2 条时间线记录，并检查缺少图形适配器时的错误退出。
- 审计复用 [Cargo 工具链](toolchain.md#cargo-入口)，每次获取 RustSec 公告。Dependabot 每周检查 Cargo 和 Actions 更新。私密报告入口见[安全问题报告](../../SECURITY.md)。
- Workflow 默认只读权限（仅 `miri` 作业额外授予 `actions: read` 读取最新 `main` Nightly 摘要）。PR 只恢复共享缓存，可信 `main` 运行负责发布缓存。Cargo 下载按平台、Rust 版本和 `Cargo.lock` 分键，工具按工具名、锁定版本、Rust 版本和工具锁文件各自独立分键，依赖编译层按 `profile`（`ci-check`、`ci-clippy`、`nightly-tests`、`nightly-lint`）分键，冷启动跳过缓存读写。
- 覆盖率按[85% 基准与统计口径](testing.md#覆盖率基准)生成报告。性能用固定夹具、环境和构建配置产出可比较结果，记录原始统计。Miri 优先验证纯 Rust 目标，真实 Luau 和 SQLite 用普通集成或已验证的 sanitizer 路径覆盖。
