# 001 — Caret Rust 脚本层

- 状态：done
- 依赖：无

## 目标

先把 [Caret 的 Rust 调度器](../research/caret.md#rust-工具代码迁移清单)适配到最小 Cargo workspace，此时成员是 `xtask`。从终端统一下载依赖，并能运行格式化、lint、分层校验和测试。完成后，迁入的新 crate、脚本与夹具直接沿用这些入口。

## 实施顺序

1. 建立根 manifest、Rust 工具链、lockfile 和 `.cargo/config.toml`。按[依赖供给规范](../standards/dependencies.md#工具供给与主机前置)明确首次调用 Cargo 前的仓库本地目录，确保 Rustup、外层 Cargo 与 `xtask` 子进程使用同一组缓存。
2. 移植 Caret 的进程执行、路径定位、锁和工具获取。Cargo 发布的工具由 Rust 调用 `cargo install` 安装，Luau LSP 走锁定的上游发布包。统一处理缓存复用、摘要校验、缺工具、下载中断与失败状态。
3. 接入[Cargo 检查入口](../standards/toolchain.md)。实现 `cargo format --check`、`cargo lint --check`、`cargo test --locked --workspace` 与聚合 `cargo quality`。分层 lint 从第一批 manifest 开始可用。给 Luau 格式化和类型检查提供小型正负夹具，实际项目脚本随移植接入。
4. Ubuntu CI 与 Nightly 共用检查入口。Nightly 从冷缓存运行三平台验证，并在 Linux 并行运行 Miri、AddressSanitizer、Rust 覆盖率和 Luau 覆盖率。增量检查、依赖审计、性能与打包依照[持续集成规范](../standards/ci.md)随对应产物接入。

## 验收

- [x] 从空项目缓存开始，Rust、Cargo 下载和运行工具落在 `.toolchain/`。已有缓存可复用，中断或摘要错误不会发布不完整安装。
- [x] fmt、lint 和 test 可分别运行，`cargo quality` 调用同一实现。格式错误、lint 错误、失败测试和工具缺失会返回失败，检查模式保持源码原样。Rust 和 Luau 的源码警告均使检查失败。
- [x] [分级检查](../standards/layering.md)以夹具验证严格下行及允许边，拒绝同级、反向和循环依赖，覆盖开发、构建、可选和平台专属依赖。
- [x] Nightly 配置 Miri、AddressSanitizer 和两种语言各自的行覆盖率检查。Luau 85% 门槛目前覆盖真实 VM 执行的正向工具链夹具。
- [x] Ubuntu x64 的 PR 和 `main` 检查，以及 Ubuntu x64、Windows x64 和 macOS ARM64 的 Nightly 检查，共用锁定工具链和全量入口。运行结果见下表工作流记录。

## 验证

| 环境或命令 | 实际结果 |
| --- | --- |
| macOS ARM64 初次供给、离线复跑 | `.toolchain/` 从空目录建立 Rust/Cargo 缓存并安装锁定的 StyLua `2.6.0`、Luau LSP `1.70.1`。宿主 Cargo 与 Rustup 下载目录未发现新增或改动。离线复跑命中已验证安装。 |
| 中断、摘要错误与并发恢复 | 失败返回原始退出状态或摘要诊断，暂存内容未发布。两个重试进程只有一个重装，另一进程复用重新校验的安装。强制结束调度器后，残留下载进程的晚到写入仍留在旧暂存目录。 |
| `cargo format --check`、`cargo lint --check`、`cargo test --locked --workspace`、`cargo quality` | 本机全量检查通过，Luau 格式、类型和未使用变量三种负向夹具返回预期诊断。 |
| 含中文和空格的临时工作区 | 正向检查通过。格式错误、Luau 警告、Rust 测试失败、缺工具和未知选项均返回非零状态。检查保留源文件和锁文件。 |
| 分层检查 | 10 项单测通过。真实 Cargo workspace 覆盖允许边、别名、反向边、可选目标依赖、环，以及 `[patch]` 引入的反向边。 |
| `cargo ub-check`、`cargo sanitize` | macOS ARM64 本地分别通过 14 项和 19 项测试，并验证 Miri 离线重用项目 sysroot。 |
| `cargo coverage`、`cargo luau-coverage` | 生成独立行覆盖率报告。Luau 正向夹具覆盖 3/3 行，临时工作区的 4/8 行用例触发 85% 门槛并保留报告。Rust 工具层覆盖 291/1305 行（22.30%，比基准低 62.70 个百分点）。 |
| Rust Git hooks | 本地安装两个 hook 并用 Git 调用。临时工作区验证 `main` 拒绝提交、工作分支和分离 HEAD 可提交，格式失败阻止推送。 |
| `actionlint`、ShellCheck、三平台 ZIP | 工作流静态检查通过。下载的三平台 Luau LSP 和 Luau CLI ZIP 与锁定摘要一致。 |
| GitHub Actions | 调整工作流分工前，[PR #2 的 Ubuntu 和 Windows 作业](https://github.com/Aoidos-Games/aoidos-historia/actions/runs/47105319296)已通过。调整后的结果见 [Ubuntu CI](https://github.com/Aoidos-Games/aoidos-historia/actions/workflows/ci.yml)和[三平台 Nightly](https://github.com/Aoidos-Games/aoidos-historia/actions/workflows/nightly.yml)。 |

## 结果与剩余项

独立评审核对了命令与工具供给、分层、动态诊断与工作流缓存。已修复进程超时后的后代回收、中断重试与残留写入竞争，以及 `[patch]` 解析绕过分层检查的问题。`brooks-review` 最终复核发现的 `pre-commit` 回归覆盖缺口已通过 CI 验证步骤补齐。最终复核通过本地聚合检查和工作流静态检查。

已配置 Ubuntu PR 和 `main` 检查，以及三平台 Nightly 的定期与手动入口。产品剧本尚未接入，Luau 的产品覆盖率随 [task-002](002-game-tbd-migration.md)接入真实宿主测试。
