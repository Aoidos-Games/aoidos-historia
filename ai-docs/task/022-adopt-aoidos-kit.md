# 022 — 接入组织基础库 `aoidos-kit` 并清理本地 L1 副本

- 状态：`done`
- 依赖：[016](016-reusable-engine-boundaries.md)、[018](018-first-person-graybox.md)、[021](021-platform-abstraction-crate.md)

## 目标与范围

将 `aoidos-platform` 与 `aoidos-foundation` 切换为从组织级基础库仓库 `Aoidos-Games/aoidos-kit` 通过 `[workspace.dependencies]` 锁定提交消费，删除 `aoidos-historia` 内的本地副本以收口单一权威源，并同步 `deny.toml`、`xtask` 分层检查、架构/规范文档与统一独立评审流程。

## 设计与实施

- 根 `Cargo.toml` 声明 `[workspace.dependencies]` 锁定 `Aoidos-Games/aoidos-kit` 提交 `86bb7f29b3301abad744d09600693cd7e0b4d9bc`（`aoidos-platform`、`aoidos-foundation`、`aoidos-xtask`）。
- `crates/xtask` 启用 `aoidos-xtask` 的 `download` feature 并移除直接 `sha2` 依赖，复用 `aoidos-xtask::{command, metadata, hooks, paths, tools, diagnostics, layering, report_exit}` 与 `aoidos-platform::remove_file_if_exists`，仅保留 Luau 专属工具安装、`historia-bevy -> historia-workshop` 可选普通依赖与默认桌面依赖图检查，以及本仓覆盖率/范围规划逻辑；删除已被上游完整覆盖的重复单测。
- `deny.toml` 在 `[sources]` 放行 `allow-org = { github = ["Aoidos-Games"] }`。
- 移除 `crates/aoidos-platform` 与 `crates/aoidos-foundation`，同步 `crates/xtask/src/layering.rs` 与 `test_scope/tests.rs`、`ai-docs/architecture/foundation/layering.md`、`ai-docs/standards/layering.md`、`ai-docs/standards/dependencies.md`。
- 同步 `AGENTS.md` 与 `ai-docs/standards/validation-and-review.md` 的三阶段独立评审流程。

## 验收与验证

- [x] `cargo tree --locked -p historia-bevy --all-features -i glam` 仅解析单一版本 `glam 0.33.12`。
- [x] `cargo tree --locked -p historia-bevy -e normal,build --target all` 排除 `aoidos-foundation`、`historia-workshop`、`bevy_pbr`（由 `cargo lint layering --check` 实测通过）。
- [x] 全仓 `cargo quality`（含 `fmt`、`clippy`、`luau`、`layering`、`scenarios`、全工作区单测）通过。
- [x] `cargo ub-check`（Miri）与 `cargo dependency-audit` 通过。
- [x] PR CI 全部通过（含三平台构建、`cargo-deny` 审计与桌面冒烟，PR #57 及本轮升级合入前均经 CI 复验）。

| 环境或命令 | 预期 | 实际结果 |
| --- | --- | --- |
| `cargo quality` | 退出码 0 | 通过（`fmt`、`clippy`、`luau`、`layering`、`scenarios` 及全工作区测试通过） |
| `cargo ub-check` | Miri 零错误 | 通过（`historia-core` 42、`xtask` 48 用例全部通过） |
| `cargo dependency-audit` | 公告、许可、来源通过 | 通过（`advisories ok, bans ok, licenses ok, sources ok`） |

## 评审记录

- **分领域检查**（2 个只读 `research` 子代理，宿主同款模型 / 推理强度：未知）：
  - 分层/依赖/行为等价性检查指出 2 项阻断（`format_coverage_summary` 缺少顶层格式与零命中校验、`download_and_verify` 缺少归档普通文件/符号链接复核）及 `MIRI_SPEC` 与 `MIRI_PACKAGES` 双源漂移风险；均已修复并补齐 Miri 安全单测。其余 3 项（`CargoTool::install` 策略、`report_exit` 委派、`layering::check` 复用 `check_locked`）为上游统一契约取舍，已确认可接受。
  - 测试覆盖/文档一致性检查无阻断问题，指出 `dependencies.md` 第 19 行与任务 022 记录过时及 `layering/tests.rs` 可补充 `dev, optional` 用例与断言上下文；均已同步修复。
- **最终独立评审**（未参与实现的只读 `research` 子代理，宿主同款模型 / 推理强度：未知）：完整核对 17 项变更、`Cargo.lock`、上游 `aoidos-xtask@86bb7f2` 委派契约、修复后回归及文档相对链接，通过（无阻断问题）。
