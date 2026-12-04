# 010 — 全仓文档契约同步与规范收口

- 状态：已完成
- 依赖：002、006、009

## 目标与范围

依据对全仓 64 份 `.md` 文件的 `brooks-review` 诊断结果，消除架构规划态与实现态混写、测试放置与覆盖率口径矛盾、协作入口与评审规范分叉、工具链受检目录漏记以及跨任务验证追踪断裂，保持文档与实际代码及 GitHub Actions 状态一致。

## 设计与实施

- 工程规范收口：
  - [验证与评审](../standards/validation-and-review.md)纳入 `brooks-review` 终审约定，移除硬编码绑定的外部运行器模型标识，改为 `high` 推理强度与宿主适配约定；[AGENTS.md](../../AGENTS.md) 保留简明入口摘要并链接至权威规范。
  - [测试规范](../standards/testing.md)统一 `module/tests.rs` / `tests.rs` 独立测试文件与内联 `#[cfg(test)]` 的覆盖率统计口径，与 `crates/xtask/src/diagnostics.rs` 对齐。
  - [分级依赖规范](../standards/layering.md)标明 `historia-bevy` 中的用户设置与 SQLite `storage` 适配器处于规划阶段（`task 004`）。
  - [工具链](../standards/toolchain.md)补充 `crates/historia-luau/src/workshop/` 为受检 Luau 根目录；[依赖管理](../standards/dependencies.md)明确 `rusqlite 0.43.0` 仍属候选（待 `task 004` 引入）。
- 架构契约时态标定：
  - 更新[基础分层](../architecture/foundation/layering.md)、[前后端边界](../architecture/foundation/frontend-backend.md)、[宿主装配](../architecture/foundation/runtime.md)、[应用状态机](../architecture/application/state-machine.md)、[产品索引](../architecture/product/README.md)、[首个 Demo](../architecture/product/demo.md)、[界面投影](../architecture/application/presentation.md)、[流速与快进](../architecture/simulation/time-controls.md)、[时钟与事件](../architecture/simulation/clock-and-events.md)、[会话与阶段](../architecture/simulation/session.md)、[Luau 源码布局](../architecture/scenarios/source-layout.md)、[词表与消息](../architecture/i18n/message-catalogs.md)与[存档索引](../architecture/storage/README.md)，按[文档维护](../standards/documentation.md)显式区分已实现能力与 `task 003` / `task 004` 规划能力。
- 任务台账同步：
  - 拆分[任务 002](002-game-tbd-migration.md)的窗口冒烟验收项，记录 `task 007` 已完成的 Linux 冒烟并仅保留 Windows 待测；在[任务 009](009-ci-split-and-selectors.md)补录 `main@32e57dd` 实测结果及承接自[任务 006](006-ci-checks-and-nightly.md)的 `cold-start.yml` 托管待观察项，同步[任务索引](../task-index.md)。

## 验收与验证

- [x] 全仓所有 `.md` 相对文件路径与 `#` 锚点校验 0 错误。
- [x] 修改后的规范与架构描述逐项核对 `Cargo.toml`、`Cargo.lock`、`crates/` 及 `.github/workflows/` 源码无漂移。
- [x] 完成独立只读 `brooks-review` 复核（0 阻断 / 0 告警 / 0 建议）。

| 环境或命令 | 预期 | 实际结果 |
| --- | --- | --- |
| 相对链接与锚点校验脚本 | 全部 `.md` 文件 0 断链、0 失效锚点 | 通过（65 个 `.md` 文件、269 处相对链接与 `#` 锚点全部有效，0 错误） |
| `cargo test-plan --base origin/main` | 仅含文档变更时确认空测试计划（不触发 Rust/Luau 编译） | 通过（`code=false`、`format=false`、`rust=false`、`L1=无`、`L2=无`、`完整回退=false`，列出 23 个 `.md` 变更路径） |
| 独立 `brooks-review` 终审 | 全量差异通过复核 | 通过（100/100，0 Critical / 0 Warning / 0 Suggestion；首轮检出的 `standards/layering.md`、`runtime.md`、`state-machine.md` 与 `clock-and-events.md` 问题已修复并复核清零） |

## 结果与剩余项

全仓 65 份 `.md` 文档已完成契约同步、规划态/实现态标定与独立终审；无代码改动与遗留阻断项。待按授权合入 `main` 并清理工作分支。
