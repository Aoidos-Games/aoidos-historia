# 持续集成

CI 复用[Cargo 工具链](toolchain.md)，共享平台来源、工具版本、锁文件与 feature 选择。流程存在、实际运行通过和完成桌面冒烟分别记录。

工作流定义触发条件和作业依赖。[变更路径 Action](../../.github/actions/changed-paths/action.yml)调用 `cargo test-plan --ci` 计算变更域、L1/L2 分层包闭包与诊断包列表。[桌面宿主前置 Action](../../.github/actions/linux-desktop-prereqs/action.yml)通过 `linux-apt-install` 安装 Ubuntu 桌面构建与冒烟依赖。所有 `Yuki-Nagori/yuki-kit/.github/actions/*` 与根 [Cargo.toml](../../Cargo.toml) 直接引用的工程库锁定到同一完整提交。[Dependabot](../../.github/dependabot.yml) 将这些 Action 的常规版本更新归入 `yuki-kit` 组，合并前一并核对 Cargo 依赖和上游锁定版本。

| 工作流 / 触发 | 当前检查 | 后续扩展 |
| --- | --- | --- |
| `ci.yml`（PR、主分支推送） | 顶层 `paths-ignore` 跳过纯 Markdown 与根目录 `LICENSE`。`changes` 计算路径计划后并行调度 `format`（`cargo format --changed --check`）、按 crate 独立矩阵运行的 `lint-clippy`（`cargo lint clippy --package <crate> --check`）、`lint-luau`（`layering` / `luau` / `scenarios` / `negative-luau`）、`dependency-audit`（PR 与 `main` 均在清单/配置变更时运行）、`runner-tests`、按 crate 独立矩阵分阶段运行的 `test-l1`（直接改动包）→ `test-l2`（反向依赖下游包）、独立 `git-hooks`，以及条件 `miri` 与 `sanitize-asan`。`main` 上代码、依赖或调度检查范围未全量覆盖时，由 `main-full-tests` 补跑 `--workspace`。 | 性能热点和交互自动化仅在本地按需运行。 |
| [`weekly.yml`](../../.github/workflows/weekly.yml)（每周与手动触发） | 每周一北京时间 01:23 同时调度三平台 `full-tests`（Ubuntu / Windows / macOS ARM64 的 `test-rust --workspace`）、Ubuntu `full-lint`（`format`、`lint`、`scenarios`、`negative-luau`、`dependency-audit`、Git hooks）、`desktop-smoke` 与 `diagnostics`（Miri、AddressSanitizer、Rust 覆盖率和 Luau 覆盖率）。 | 补充原生边界验证。 |
| `cold-start.yml`（每周与手动触发） | 每周日北京时间 01:43 调度。Ubuntu x64、Windows x64 和 macOS ARM64 从空项目缓存运行 `cargo bootstrap`、`cargo quality` 与 Git hooks 验证。 | 以同一提交的冷启动作为缓存效果对照。 |
| [`desktop-rehearsal.yml`](../../.github/workflows/desktop-rehearsal.yml)（仅手动） | 从 `main` 依次执行全仓质量检查、三个原生目标构建、同轮产物汇总与回读，产生[待验收的交接记录](desktop-packaging.md#手动演练)。 | 下载后在 checkout 外核验真实窗口、数据路径和签名状态。经授权的发布另行实施。 |

- 固定镜像为 `ubuntu-24.04`、`windows-2025` 和 `macos-26`。macOS 验证 Apple Silicon ARM64。每周诊断和冷启动的三平台矩阵关闭 `fail-fast`，单个平台运行失败时其余作业继续。记录 Rust host triple。
- Rust 全量检查和选中桌面包的分域检查均覆盖默认游戏与全部桌面 feature，包括工坊及灰盒。原生桌面冒烟使用默认游戏构建。
- [CI 工作流](../../.github/workflows/ci.yml)在 `on.push` 与 `on.pull_request` 对全仓 Markdown 与根目录 `LICENSE` 使用同一排除规则，纯文档变更直接跳过 `Detect changed paths`。代码与文档一起改动时，选择器按代码计算检查范围。空差异、基线缺失、未知路径或 `ai-docs/` 下非 Markdown 文件由 `test-plan --ci` 保守回退全量检查。PR 新运行替换同一 PR 的旧运行，每次主分支推送使用独立并发组。`main-locked` 规则集要求通过 PR 合并，并允许纯文档 PR 跳过检查。
- PR 的 Miri 从直接改动的 Rust 包中选出已登记的纯 Rust 目标。AddressSanitizer 从 L1、L2 的并集中选择已登记目标。公共调度入口、诊断实现、元数据或全量回退会选中所有登记目标。`miri_packages`、`asan_packages` 非空时分别启动对应作业，并通过 `--packages` 传给[诊断命令](toolchain.md#cargo-入口)。主分支推送沿用触发条件，启动后运行该诊断的全部目标。每周诊断始终运行全部目标。
- Linux 桌面冒烟用 Xvfb 与 Mesa lavapipe 运行验证剧本的默认场景《渡口茶棚》（`verification/ferry`），校验第 5 分钟有 2 条时间线记录，并检查缺少图形适配器时的错误退出。
- 审计复用 [Cargo 工具链](toolchain.md#cargo-入口)，每次获取 RustSec 公告。Dependabot 每周检查 Cargo 和 Actions 更新。私密报告入口见[安全问题报告](../../SECURITY.md)。
- Workflow 默认只读。仅 `miri` 作业额外授予 `actions: read` 读取最新 `main` 每周诊断摘要。
- 覆盖率按[85% 基准与统计口径](testing.md#覆盖率基准)生成报告。性能用固定夹具、环境和构建配置产出可比较结果，记录原始统计。Miri 优先验证纯 Rust 目标，真实 Luau 和 SQLite 用普通集成或已验证的 sanitizer 路径覆盖。

## 缓存边界

PR 只恢复共享缓存。仅 `main` 上的推送、定时和手动运行可以保存，精确命中跳过上传。[冷启动](../../.github/workflows/cold-start.yml)和桌面演练跳过共享缓存读写。

- `project-toolchain` 按平台、工具链和 `Cargo.lock` 恢复下载。`rust-deps-cache` 按任务隔离第三方编译产物，保存前清除工作区包。普通 CI 由 `changes` 在计算计划前恢复 `ci-tools`，主分支推送成功计算计划后由同一作业发布。格式、Luau 检查、依赖审计、钩子、调度器测试和非桌面单包测试只读取这组依赖。Miri 与 ASan 仅用它构建调用诊断的 `xtask`，诊断目标保持隔离。
- 普通 CI 的 Bevy 单包和全工作区测试使用 `ci-check`。全量计划中的 Bevy 作业或主分支全量补跑负责发布这组缓存及共享 Cargo 下载。Clippy 继续使用 `ci-clippy`。每周工作流沿用原有分组。见[两类依赖的复测](../benchmark/verification/ci-dependencies.md)。
- `cargo-tool-cache` 管理 Kit 安装的 `cargo-deny` 与 `cargo-llvm-cov`。Miri 用 `cargo provision --miri --cache-info` 查询隔离路径和键，准备成功后交给 `path-cache` 保存。
- [脚本工具缓存](../../.github/actions/luau-tool-cache/action.yml)按宿主、工具名及[锁定清单](../../crates/xtask/src/tools/lock.rs)的摘要分键。它用 `path-cache` 保存 `.toolchain/tools/<工具名>` 下的成品。安装或 Luau 覆盖率成功且存在 `.complete` 时才允许保存。恢复后仍按[工具供给约定](dependencies.md#工具供给与主机前置)校验。

## Rust 编译缓存

[CI](../../.github/workflows/ci.yml) 的 `runner-tests`、`test-l1`、`test-l2`、`main-full-tests` 和每周三平台 `full-tests` 在恢复第三方依赖后启用 `rust-sccache`。其余作业及本地 Cargo 配置不设置包装器。`project-toolchain` 的 `compiler-cache` 保持关闭。

| 测试范围 | `selection` | 共享池 | 本地对象上限 |
| --- | --- | --- | --- |
| 调度器自测、非桌面单包 | `xtask` 或矩阵包名 | `headless` | 128 MiB |
| 桌面单包、全工作区 | `historia-bevy` 或 `workspace` | `desktop` | 256 MiB |

Kit 在 runner 临时目录校验 sccache 0.23.0 归档的 SHA-256，校验失败即停止。它设置 `RUSTC_WRAPPER` 和 `CARGO_INCREMENTAL=0`。同平台、架构、工具版本、工具链、构建配置、池与容量内，优先恢复同作业同选包的快照，再回退到同池其他快照。精确键还区分 Git 树和静态库策略。

测试成功后向 `mode: save` 回传 `key` 和 `cache-hit`，输出统计、停止服务，仅发布非空对象缓存。摘要中的 `exact`、`fallback`、`cold` 表示快照恢复情况。实际复用看 Rust 的命中与未命中次数，Cargo 跳过的编译、不可缓存调用和链接另计。复测条件见[本地对照](../benchmark/verification/rust-sccache.md)。

## 损坏缓存的恢复

GitHub 缓存键不可覆盖。若 sccache 发布包的摘要不符，作业在启用包装器前失败。若脚本工具损坏，`xtask` 可以重新安装，但精确命中时不会回写修复后的文件。重复遇到同一问题时，在作业的恢复日志中确认实际命中的键（包括回退命中），由维护者在仓库的 Actions → Caches 中删除对应条目后重跑。保留摘要校验，由下一次符合发布条件的成功运行补齐缓存。
