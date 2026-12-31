# 持续集成

CI 复用[Cargo 工具链](toolchain.md)，共享平台来源、工具版本、锁文件与 feature 选择。流程存在、实际运行通过和完成桌面冒烟分别记录。

## 触发与检查范围

| 工作流 | 触发 | 平台与范围 |
| --- | --- | --- |
| [`ci.yml`](../../.github/workflows/ci.yml) | PR、`main` 推送 | Ubuntu 按变更选包。仅修改 Markdown 或根目录 `LICENSE` 时跳过 |
| [`weekly.yml`](../../.github/workflows/weekly.yml) | 北京时间每周一 01:23 或手动 | 三平台全仓测试。Ubuntu 另跑完整静态检查、窗口冒烟和诊断 |
| [`cold-start.yml`](../../.github/workflows/cold-start.yml) | 北京时间每周日 01:43 或手动 | 三平台从空项目缓存运行 `cargo bootstrap`、`cargo quality` 与 Git hooks 验证。可对照同一提交的缓存效果 |
| [`desktop-rehearsal.yml`](../../.github/workflows/desktop-rehearsal.yml) | 仅手动，从 `main` 运行 | 质量检查、三平台构建、同轮产物汇总与回读。生成[待验收的交接记录](desktop-packaging.md#手动演练)，下载后另验窗口、数据路径和签名状态。发布需单独授权 |

[桌面交互流程](testing.md#本地桌面流程)与[性能热点测量](../benchmark/README.md)仅在本地显式运行。

固定镜像为 `ubuntu-24.04`、`windows-2025` 和 `macos-26`，分别验证 Linux x64、Windows x64 和 macOS ARM64。记录 Rust host triple。每周全仓测试、每周诊断和冷启动的矩阵关闭 `fail-fast`，单项失败时其余作业继续。

## 普通 CI 怎样选包

`main-locked` 规则集要求通过 PR 合并，允许纯文档 PR 跳过检查。`on.push` 与 `on.pull_request` 使用同一排除规则。PR 新运行替换同一 PR 的旧运行，每次主分支推送使用独立并发组。

工作流启动后，`changes` 通过[变更路径 Action](../../.github/actions/changed-paths/action.yml)调用 `cargo test-plan --ci` 计算变更域、L1/L2 分层包列表与诊断包列表。代码与文档一起改动时按代码计算范围。空差异、基线缺失、未知路径或 `ai-docs/` 下非 Markdown 文件回退全量检查。

| 作业 | 选择与执行 |
| --- | --- |
| `format`、`lint-clippy` | 分别执行 `cargo format --changed --check` 和按包并行的 `cargo lint clippy --package <crate> --check` |
| `lint-luau` | 按需执行 `layering`、`luau`、`scenarios` 和 `negative-luau` 检查 |
| `dependency-audit`、`runner-tests`、`git-hooks` | 分别检查依赖、调度器与 Git hooks。清单或相关配置变更在 PR 和主分支都触发依赖审计 |
| `test-l1` → `test-l2` | 先测直接改动包，再测反向依赖的下游包。各阶段按包并行 |
| `main-full-tests` | 主分支的代码、依赖或调度器测试变更未获全量覆盖时，在分层测试成功或跳过后补跑 `--workspace` |
| `miri`、`sanitize-asan` | 按诊断包列表分别触发。PR 按包运行，主分支触发后运行对应诊断的全部登记目标 |

PR 的 Miri 从直接改动的 Rust 包中选出已登记的纯 Rust 目标，AddressSanitizer 从 L1、L2 的并集选取已登记目标。公共调度入口、诊断实现、元数据或全量回退会选中所有登记目标。`miri_packages`、`asan_packages` 非空时通过 `--packages` 传给[诊断命令](toolchain.md#cargo-入口)。

## 每周验证

- `full-tests` 执行 `test-rust --workspace`。与普通 CI 的桌面包检查一样，覆盖默认游戏与全部桌面 feature，包括工坊及灰盒。
- `full-lint` 检查格式、分层、Clippy、Luau、剧本包、负向夹具、依赖与 Git hooks。
- `desktop-smoke` 在 Linux 用 Xvfb 与 Mesa lavapipe 运行默认游戏构建，打开《渡口茶棚》（`verification/ferry`），校验第 5 分钟有 2 条时间线记录，并检查缺少图形适配器时的错误退出。
- `diagnostics` 对全部登记目标运行 Miri 和 AddressSanitizer，另生成 Rust 与 Luau 覆盖率报告。[覆盖率基准](testing.md#覆盖率基准)区分 Rust 的 85% 参考值和 Luau 的 85% 通过条件。真实 Luau 和 SQLite 用普通集成或已验证的 sanitizer 路径覆盖。

## 工具与权限

[桌面宿主前置 Action](../../.github/actions/linux-desktop-prereqs/action.yml)通过 `linux-apt-install` 安装 Ubuntu 桌面构建与冒烟依赖。所有 `Yuki-Nagori/yuki-kit/.github/actions/*` 与根 [Cargo.toml](../../Cargo.toml) 直接引用的工程库锁定到同一完整提交。[Dependabot](../../.github/dependabot.yml) 将这些 Action 的常规版本更新归入 `yuki-kit` 组，合并前一并核对 Cargo 依赖和上游锁定版本。

依赖审计每次获取 RustSec 公告。Dependabot 每周检查 Cargo 和 Actions 更新。私密报告入口见[安全问题报告](../../SECURITY.md)。工作流默认只读。普通 CI 的 `miri` 作业额外授予 `actions: read`，读取 `main` 最新一轮每周工作流的状态与链接。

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
