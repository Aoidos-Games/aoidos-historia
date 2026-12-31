# 048 — CI 工具与桌面依赖缓存拆分

- 状态：`implemented`
- 依赖：[009](009-ci-split-and-selectors.md)、[026](026-yuki-kit-sccache.md)、[027](027-kit-alignment-and-scene-loading.md)

## 目标与范围

普通 Ubuntu CI 里，格式作业曾花 44 秒恢复 1.34 GB 的桌面依赖，实际检查只用 8 秒。路径选择又要从头构建 `xtask`。减少这些重复工作，保留检查范围、桌面依赖命中、编译对象池与诊断隔离。

## 设计与实施

按[缓存边界](../standards/ci.md#缓存边界)增加独立的 `ci-tools` 分组。复用已锁定的 `rust-deps-cache`，不修改上游。只有主分支推送中的路径选择作业发布这组缓存。清理工作区产物后保存第三方编译结果。若缓存缺失，仍可从源码构建。回退本次工作流及对应测试即可恢复旧的分组。

[复测报告](../benchmark/verification/ci-dependencies.md)记录实际传输、两轮独立打包、路径选择与测试。保留桌面测试的调试信息，避免把缩小归档等同于缩短构建时间。未改每周诊断、冷启动或桌面演练，未新增 CI 作业、交互测试或性能测量步骤。

## 验收与验证

- [x] 路径计算前恢复小缓存，成功计算后按事件和分支限制保存。对工具作业、矩阵中各包、桌面全量和 Clippy 逐项核对。
- [x] 只由原有的完整桌面依赖发布方共享 Cargo 下载。使用原有对象池，PR 不写共享缓存。
- [x] 工具依赖归档约 77 MB。主分支第一次生成后，后续 PR 才能确认实际复用。

| 环境或命令 | 预期 | 实际结果 |
| --- | --- | --- |
| Windows `actionlint`、`cargo test --locked -p xtask test_scope::tests::workflows`、全目标 Clippy | 语法、隔离、发布顺序 | actionlint 1.7.12、7 项工作流用例与 `xtask` 静态检查通过 |
| Windows `cargo quality`、`cargo verify-changed --base origin/main` | 工作区和变更检查 | 分别通过 496、121 次测试执行 |
| Windows `cargo ub-check --isolated --packages=xtask` | 调度器纯 Rust 测试 | 100 项通过，工作流检查未跳过 |
| Fedora 43 WSL，隔离副本 | 还原真实工作流并注入反例 | 原配置、全 CRLF 和还原后的 `test_scope::` 每次 43 项通过。显式 `debug` 正例通过。18 种错误均由新增测试检出，包括跳过恢复、无效模式、错误目录或分组、保存条件不符、顺序颠倒和丢失命中标记 |
| Windows `cargo clippy --offline --locked -p historia-luau --all-targets -- -D warnings` | 核对 009 的冷启动故障 | `2c7b7d9`、空目标目录、禁用包装器和增量编译，28.58 秒通过。沿用已下载的源码，未运行托管冷启动 |

## 结果与剩余项

- 核对已完成的 Windows 测试和普通 Ubuntu CI 日志，回填 009、026 和 027 的外部验收。026 的三平台检查与 009 的托管冷启动仍需另行确认。
- 实施子代理 `gpt-6-luna`（`medium`）起草工作流契约测试。主代理负责策略、实测与集成，合并重复断言并补充反例。
- 分领域检查 `gpt-6.1-terra`（`medium`）核对缓存边界、基线与测试。隔离副本复现了给恢复步骤加 `if: false` 或 `mode: invalid` 仍能通过的漏报。现在要求无条件恢复，模式只接受省略或 `restore`。复核工作流和演练测试共用的按行分组逻辑，未发现新增问题。
- 新增用例先按作业分组，保留 CRLF 兼容。终审前在 Windows 上用 `Stopwatch` 计量 `cargo miri test --locked --package xtask --bin xtask test_scope::tests::workflows::ci_dependency_cache_profiles_and_publication_order -- --exact`，沿用隔离环境。逐作业重复扫描版预热 17.975 秒，随后 13.120、13.840 秒。合并扫描并加强断言后预热 18.082 秒，随后 17.583、13.358 秒。两组测量都含命令启动时间，不据此推断托管环境提速。
- 终审发现前序同范围检查漏掉了 `cargo-profile`。分别给路径选择的恢复步骤和全工作区的保存步骤设置 `release`，均能通过原断言，但与实际使用的 `debug` 目录不一致。现在两端只允许省略该输入或显式使用 `debug`，隔离反例已复验。
- 独立终审 `gpt-6.2-sol`（`medium`）核对完整差异，复核修订后的恢复和保存断言、脚本、测试与归档数据，未发现新增问题。主代理复跑全仓、增量及隔离 Miri，核对 110 处相对链接和锚点。实际发布与下一条 PR 的命中待核对。
