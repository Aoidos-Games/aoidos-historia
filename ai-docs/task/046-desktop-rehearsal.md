# 046 — 桌面候选手动演练

- 状态：`implemented`
- 依赖：[045 — 桌面候选离线复验](045-desktop-candidate-verification.md)

## 目标与范围

承接[任务 014](014-desktop-release-delivery.md)的演练部分。允许维护者从主分支手动构建三份便携包并取得同轮交接记录。普通 PR 和推送继续只在 Ubuntu 调度。此任务不触发远端演练，不申请仓库写权限，不进行真实窗口、签名、公证、审批或发布。

## 设计与实施

- [手动演练](../standards/desktop-packaging.md#手动演练)约定交接与失败恢复。[工作流](../../.github/workflows/desktop-rehearsal.yml)限定主分支的源和工作流身份，每个作业检出同一完整提交。原生构建各自输出 ID、外层摘要、平台清单摘要和轮次，避免并行目标覆盖输出。
- [交接检查](../../.github/actions/desktop-candidate/handoff.sh)在按 ID 下载前拒绝混轮和空 ID。回读汇总清单后复核原件，核对构建时的清单摘要，输出待验收记录。失败运行即使留有暂存产物也不能交付。撤回该入口时保留本地打包和离线复验。
- [选择器](../../crates/xtask/src/test_scope.rs)将三个精确配置路径按工作流处理，保留未知文件的全量回退。普通自测覆盖路由、权限、检出与步骤关系。需要 jq 的回执用例仅在 Linux 显式运行。

## 验收与验证

- [x] 本地验证手动来源、轮次、标识、摘要、归档和回读，失败时不能写出交接记录。
- [x] 普通 CI 不调度演练。未新增窗口或热点测试入口。
- [ ] 从同一实际 GitHub 运行取得四个产物，核对来源和摘要，交由任务 014 验收。

| 环境或命令 | 预期 | 实际结果 |
| --- | --- | --- |
| Windows `cargo quality`、`cargo verify-changed --base origin/main` | 检查格式、分层、工具和受影响测试 | 分别通过 477、120 项 |
| `cargo ub-check --isolated --packages=xtask` | 纯 Rust 目标可解释执行 | 99 项通过 |
| Fedora 43 WSL `cargo test --locked -p xtask --bin xtask test_scope::` | 路由与 Bash 前置条件正确 | 42 项通过，1 项显式运行 |
| `cargo test --locked -p xtask --bin xtask rehearsal_receipts -- --ignored` | 同轮回执通过，旧轮次、空 ID、重复 ID、换行和错误摘要失败 | 使用 [Ubuntu 24.04 镜像](https://github.com/actions/runner-images/blob/main/images/ubuntu/Ubuntu2404-Readme.md)同版本 jq 1.7.1 通过 |
| actionlint 1.7.12、Bash、ShellCheck 0.11.0 | 工作流与脚本检查 | 四个工作流通过 actionlint。交接脚本和演练内八个 Bash 块通过语法检查，ShellCheck 在内联块检查 warning 及以上 |
| 隔离检出演练 | 只接受同一提交、同一轮次、原始字节 | 33 个检查点通过。使用 `133da09f` 的 Linux、Windows 实包和以占位文本代替程序的第三平台模拟样本，原生环境与上传回执由本地夹具代入。实际运行 `collect` 和 `verify-set`，覆盖混轮、缺项、摘要和来源错误 |

## 结果与剩余项

- 两名实施代理 `gpt-6-luna`（`medium`）分别负责原生 Action、路径分类与对应测试。主代理集成时把轮次变量移入校验步骤，简化文件筛选并复核输出。第一次本机模拟从临时目录调用独立工具时使用了相对路径，改用绝对路径并在独立检出按工作流原命令再跑，两次均通过。
- 三名 `gpt-6.1-terra`（`medium`）分别只读检查来源与回执、原生平台与工具链、路径路由与测试门控。未发现阻塞问题。检查不覆盖托管镜像执行和在线产物服务。
- 独立终审 `gpt-6.2-sol`（`medium`）核对完整差异，交叉核对三平台检出、脚本输出、固定汇总顺序、工具链、剧本换行和只读发布边界，未发现新增问题。91 处文档链接通过。实际托管运行、外层 ZIP 收发和原生平台验收仍待验证。
