# 006 — CI 门禁与平台验证

- 状态：必需门禁已启用，待新版每日检查和每周冷启动的托管验证
- 依赖：001

## 目标与范围

将每日跨平台验证与三平台冷启动分开。每次 Nightly 同时调度 Ubuntu、Windows 和 macOS，其中 macOS 固定 Apple Silicon 镜像。统一的合并门禁让纯文档 PR 跳过编译，对未知改动保留全量检查。

## 设计与实施

工作流触发、平台、缓存和门禁见[持续集成规范](../standards/ci.md)。参考 Caret `ab76628d7b49` 的 `.github/workflows/nightly.yml`、`.github/actions/changed-paths/action.yml` 和 `.github/actions/caret-rust-cache/action.yml`。沿用本仓库锁定的缓存 Action 与项目本地 Cargo 目录。Caret 使用的第三方 Action 会按 workspace 路径前缀过滤缓存包，与本仓库的内置 Cargo 下载目录冲突。[上游缓存包选择](https://github.com/Swatinem/rust-cache/blob/d1527c8f67ef9af357290475d4af4b0fab8f12e0/src/workspace.ts#L36-L39)

CI 结构复用参考 Caret `3fb646b3c436` 的路径分类、工具链和缓存分工，将本仓库的分类脚本与 Rust 环境集中到两个本地 Action。工作流保留无路径过滤的 PR 触发和固定的 `Merge gate`，在作业内部判断检查范围。[Caret 路径分类](https://github.com/VibeSTEM/caret/blob/3fb646b3c43630ae9e622ecb1d0cedec8340f408/.github/actions/changed-paths/action.yml)、[Caret 工具链](https://github.com/VibeSTEM/caret/blob/3fb646b3c43630ae9e622ecb1d0cedec8340f408/.github/actions/caret-toolchain/action.yml)

## 验收与验证

- [x] PR 门禁区分纯文档、普通提交、缺失差异，以及检查失败、取消和意外跳过。主分支推送总是全量。
- [x] GitHub 已将 `Merge gate` 登记为 `main-locked` 的必需检查。
- [ ] 新版每日检查连续三次记录三平台、依赖审计、桌面冒烟与四项 Linux 诊断。核对 macOS ARM64 runner 到位情况，并记录同一运行内其他平台的结果。
- [ ] 冷启动独立定时与手动调度，复用三平台完整质量检查，跳过缓存恢复和保存。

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

已通过 GitHub API 核验 [`main-locked` 规则集](https://github.com/Aoidos-Games/aoidos-historia/rules/28655164)仅增补了 GitHub Actions 的 `Merge gate`。新版工作流待验证失败和纯文档 PR、连续两次主分支推送及三次每日调度。冷启动继续记录 runner 排队、缓存恢复、工具准备与编译耗时。此次工作流及其他议题的验证见[任务 007](007-open-issues.md)。
