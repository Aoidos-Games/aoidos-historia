# 001 — Caret Rust 脚本层

- 状态：规划
- 依赖：无

## 目标

先把 [Caret 的 Rust 调度器](../research/caret.md#rust-工具代码迁移清单)适配到最小 Cargo workspace，此时成员是 `xtask`。从终端统一下载依赖，并能运行格式化、lint、分层校验和测试。完成后，迁入的新 crate、脚本与夹具直接沿用这些入口。

## 实施顺序

1. 建立根 manifest、Rust 工具链、lockfile 和 `.cargo/config.toml`。按[依赖供给规范](../standards/dependencies.md#工具供给与主机前置)明确首次调用 Cargo 前的仓库本地目录，确保 Rustup、外层 Cargo 与 `xtask` 子进程使用同一组缓存。
2. 移植 Caret 的进程执行、路径定位、锁和工具获取。Cargo 发布的工具由 Rust 调用 `cargo install` 安装，Luau LSP 走锁定的上游发布包。统一处理缓存复用、摘要校验、缺工具、下载中断与失败状态。
3. 接入[Cargo 检查入口](../standards/toolchain.md)。实现 `cargo format --check`、`cargo lint --check`、`cargo test --locked --workspace` 与聚合 `cargo quality`。分层 lint 从第一批 manifest 开始可用。给 Luau 格式化和类型检查提供小型正负夹具，实际项目脚本随移植接入。
4. 用同一组入口做三平台最小 CI。全量 workspace 是首期基线，Caret 的增量测试选择、依赖审计、覆盖率、Miri、sanitizer、性能与打包按对应产物逐步接入，继续遵循[持续集成规范](../standards/ci.md)。

## 验收

- [ ] 从空项目缓存开始，依赖和运行工具落在 `.toolchain/`，首次运行未在宿主 Cargo 或 Rustup 缓存内产生下载。已有缓存可复用，中断或摘要错误不会发布不完整安装。
- [ ] fmt、lint 和 test 可分别运行，`cargo quality` 调用同一实现。格式错误、lint 错误、失败测试和工具缺失会返回失败，检查模式保持源码原样。
- [ ] [分级检查](../standards/layering.md)以夹具验证严格下行及允许边，拒绝同级、反向和循环依赖，覆盖开发、可选和平台专属依赖。
- [ ] 三平台可运行工具层并输出锁定的版本。后续产品覆盖率基线仍按[测试规范](../standards/testing.md#覆盖率基准)报告。

验证尚未执行。
