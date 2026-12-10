# 022 — 接入组织基础库 `aoidos-kit` 并清理本地 L1 副本

- 状态：`in-progress`
- 依赖：[016](016-reusable-engine-boundaries.md)、[018](018-first-person-graybox.md)、[021](021-platform-abstraction-crate.md)

## 目标与范围

将 `aoidos-platform` 与 `aoidos-foundation` 切换为从组织级基础库仓库 `Aoidos-Games/aoidos-kit` 通过 `[workspace.dependencies]` 锁定提交消费，删除 `aoidos-historia` 内的本地副本以收口单一权威源，并同步 `deny.toml`、`xtask` 分层检查、架构/规范文档与统一独立评审流程。

## 设计与实施

- 根 `Cargo.toml` 声明 `[workspace.dependencies]` 锁定 `Aoidos-Games/aoidos-kit` 提交 `ba95774e2f8976809588247ec21d27d06805709a`（`aoidos-platform`、`aoidos-foundation`、`aoidos-xtask`）。
- `crates/xtask` 复用 `aoidos-xtask::{command, metadata, hooks}`、`aoidos-xtask::paths::normalize_path` 与 `aoidos-platform::remove_file_if_exists`。
- `deny.toml` 在 `[sources]` 放行 `allow-org = { github = ["Aoidos-Games"] }`。
- 移除 `crates/aoidos-platform` 与 `crates/aoidos-foundation`，同步 `crates/xtask/src/layering.rs` 与 `test_scope/tests.rs`、`ai-docs/architecture/foundation/layering.md`、`ai-docs/standards/layering.md`。
- 同步 `AGENTS.md` 与 `ai-docs/standards/validation-and-review.md` 的三阶段独立评审流程。

## 验收与验证

- [x] `cargo tree --locked -p historia-bevy --all-features -i glam` 仅解析单一版本 `glam 0.33.12`。
- [x] `cargo tree --locked -p historia-bevy -e normal,build --target all` 排除 `aoidos-foundation`、`historia-workshop`、`bevy_pbr`（由 `cargo lint layering --check` 实测通过）。
- [x] `cargo fmt --all -- --check`、`cargo lint layering --check`、`cargo clippy --locked -p historia-core -p historia-luau -p historia-workshop -p xtask --all-targets -- -D warnings` 与 `cargo test --locked -p historia-core -p historia-luau -p historia-workshop -p xtask` 全部通过。
- [ ] PR CI 全部通过（含三平台构建、`cargo-deny` 审计与桌面冒烟）。

| 环境或命令 | 预期 | 实际结果 |
| --- | --- | --- |
| `cargo tree --locked -p historia-bevy --all-features -i glam` | 仅解析单一 `glam v0.33.12` | 通过（`aoidos-foundation` 与 `bevy_math v0.20.1` 共享同一实例） |
| `cargo fmt --all -- --check` & `cargo lint layering --check` | 退出码 0 | 通过 |
| `cargo clippy --locked -p historia-core -p historia-luau -p historia-workshop -p xtask --all-targets -- -D warnings` | 0 warnings | 通过 |
| `cargo test --locked -p historia-core -p historia-luau -p historia-workshop -p xtask` | 全量通过 | 通过（`historia-core` 42、`xtask` 72 及 `historia-luau` / `historia-workshop` 全部通过） |

## 结果与剩余项

独立只读终审（未参与实现）核对全部 Cargo 清单、`Cargo.lock`、`deny.toml`、`crates/xtask` 委派、Miri 门控、CI 路由与文档链接，无阻塞问题；已采纳文档补充建议（在分层文档中补齐 `aoidos-xtask` 消费说明）。待 PR CI 全绿后合入。
