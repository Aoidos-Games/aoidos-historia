# 006 — CI 门禁与平台验证

- 状态：已完成基础验证，分域拆分演进见[任务 009](009-ci-split-and-selectors.md)
- 依赖：001

## 目标与范围

将每日跨平台验证与三平台冷启动分开。每次 Nightly 同时调度 Ubuntu、Windows 和 macOS，其中 macOS 固定 Apple Silicon 镜像。统一的纯文档分流避免文档改动触发编译，对未知改动保留全量检查。

## 设计与实施

工作流触发、平台、缓存和分域调度见[持续集成规范](../standards/ci.md)。早期基线参考 Caret `ab76628d7b49` 的三平台 Nightly 与本地缓存；随后在 [任务 009](009-ci-split-and-selectors.md) 中参照 Caret `3fb646b3c436` 进一步拆分为共享 `test-plan` 选择器、独立领域作业与自包含工作流，与 Caret 仓库一样采用顶层 `paths` 过滤跳过纯文档运行，不再在 `main-locked` 保留会阻塞纯文档 PR 的固定 `Merge gate`。

## 验收与验证

- [x] PR 与 `main` 区分纯文档、普通提交、缺失差异与异常结果，主分支推送使用独立并发组而不互相取消。
- [x] 三平台每日检查与 `Desktop smoke (Linux x64)`、`dependency-audit`、Miri、AddressSanitizer、Rust/Luau 覆盖率在同一次运行中全部通过（[Nightly 47241382599](https://github.com/Aoidos-Games/aoidos-historia/actions/runs/47241382599)）。
- [x] 冷启动独立定时与手动调度，复用三平台完整质量检查，跳过缓存恢复和保存；具体托管验证随 [任务 009](009-ci-split-and-selectors.md) 持续跟踪。

| 环境或命令 | 预期 | 实际结果 |
| --- | --- | --- |
| [`c09dd44` main CI](https://github.com/Aoidos-Games/aoidos-historia/actions/runs/47126604188) | 记录同提交的 Ubuntu 基线 | 通过。工具准备 36 秒，Clippy 1 分 7 秒，测试构建 2 分 16 秒。 |
| [旧版三平台 Nightly](https://github.com/Aoidos-Games/aoidos-historia/actions/runs/47126680199) | 记录冷启动与排队基线 | Ubuntu 和 Windows 通过。macOS 等待 runner 约 15 分钟后取消。 |
| [PR CI](https://github.com/Aoidos-Games/aoidos-historia/actions/runs/47132220821)及 [`27bb8dc` main CI](https://github.com/Aoidos-Games/aoidos-historia/actions/runs/47133106678) | 首次验证托管合并门禁 | GitHub Actions 的 `Merge gate` 通过。 |
| [`27bb8dc` Nightly](https://github.com/Aoidos-Games/aoidos-historia/actions/runs/47133187872) | 核对 `macos-26` runner 供给 | Ubuntu、Windows、Miri、ASan 和两种覆盖率通过，macOS 等待约 15 分钟后取消。 |
| `actionlint`、工作流条件检查 | 检查语法、矩阵、调度、诊断接线与缓存条件 | 四份工作流静态检查通过。234 项步骤条件验证通过，Linux 诊断定义与旧版一致。 |
| `actionlint`、Nightly 工作流结构比对 | 核对单一日程、手动触发、三平台矩阵、独立诊断和缓存行为 | 五份工作流静态检查通过。解析 YAML 确认定时和手动触发使用同一矩阵，审计、冒烟与诊断没有平台条件或作业依赖。 |
| Caret 式本地 Action 重构 | 验证路径分类、门禁及工具链缓存接线 | `actionlint`、`bash -n`、ShellCheck、26 项路径分流、512 项门禁状态和缓存键及调用方校验均通过。`cargo quality` 通过 93 项测试。 |
| `cargo quality`、`cargo test --locked --workspace` | 本机验证全量入口与锁定测试入口 | macOS ARM64 均通过。每次执行 72 项 Rust 测试。 |
| 工作流 Bash 脚本与临时 Git 夹具 | 覆盖空差异、混合改动、跨界重命名、浅检出的纯文档分流与异常结果 | 分流通过。门禁脚本的 96 种事件、输出和作业状态组合通过。 |
| 临时 Cargo workspace | 清理一方库、可执行文件和集成测试产物，保留第三方依赖 | 执行工作流清理脚本，只还原配置中的归档目录。Cargo 1.100.1 重编一方 crate，并复用了第三方依赖产物。 |

## 结果与剩余项

分领域检查复核了 PR 门禁、三平台调度与 Linux 诊断。独立 `brooks-review` 终审复核了完整差异及 Cargo 1.100.1 的构建目录，未发现阻断项。缓存试点用现有 Action 按目录保存，验证了工作区清理、从归档恢复和重新解包依赖后的复用。

合并三平台调度后，分领域检查和独立 `brooks-review` 复核了矩阵输入、失败传播、诊断作业及相关文档。本地 Action 重构的终审另对比了路径分流和缓存行为，未发现阻断项。

历史阶段（PR #4 时期）曾通过 GitHub API 核验 [`main-locked` 规则集](https://github.com/Aoidos-Games/aoidos-historia/rules/28655164)的 `Merge gate` 接线，并待验证失败/纯文档 PR、连续主分支推送与三次每日调度。此后在 PR #11 完成了新 Nightly（`47241382599`）全量通过，并在[任务 009](009-ci-split-and-selectors.md) 将工作流切换为与 Caret 一致的顶层 `paths` 过滤与分域拆分方案（取消 `Merge gate`，规则集保持不绑定必需状态名）。此次基础工作流与早期议题的验证见[任务 007](007-open-issues.md)。
