# 026 — 同步 yuki-kit 与 Rust 编译缓存

- 状态：`implemented`
- 依赖：[009](009-ci-split-and-selectors.md)、[022](022-adopt-aoidos-kit.md)

## 目标与范围

把 Historia 直接引用的工程库和共享 Actions 从 `91ad9467` 升至 [yuki-kit 062d71e5](https://github.com/Yuki-Nagori/yuki-kit/tree/062d71e5af5fd088141829ed5a54e9a0571c85ff)，与上游对齐 Rust 1.101.0。参考 [Caret](../research/caret.md)，在已有依赖缓存之外复用 Rust 对象，保留原有测试命令、默认桌面与全 feature 覆盖。

## 设计与实施

- [依赖管理](../standards/dependencies.md)记录工具链与 feature。Cargo 保留 `aoidos-kit` 的已发布提交 `c873ef88`。它的 `aoidos-platform` 仍锁定旧版 `yuki-platform`，只有工程工具直接使用新版。上游合并后的锁文件统一与复验见[任务 027](027-kit-alignment-and-scene-loading.md)。
- 按[持续集成](../standards/ci.md)为五处 Rust 测试作业选择容量与池，使用共享的 Ubuntu 安装和 Miri 路径缓存。选择器和回归用例改用实际的 `weekly.yml` 文件名。保留本地 Cargo 默认行为和无缓存冷启动。
- 处理[前次审计](../benchmark/verification/ci-and-tests.md#后续处理)发现的脚本工具缓存失配。Historia 安装目录包含宿主或归档摘要，`.complete` 存储二进制摘要，因此用本仓的 `luau-tool-cache` 适配共享 `path-cache`。Kit 安装的 Cargo 工具继续用 `cargo-tool-cache`。
- Windows x64 的两个 `PathBuf` 与两个 `Id` 使 `PackageError::DuplicateVersion` 触发 Clippy 大错误类型检查。用 `Box<str>` 保存验证后的不可变标识，构造参数、展示、比较和存档格式保持不变。实测 `Id` 从 24 减至 16 字节，`PackageError` 从 136 减至 120 字节。输入字符串有多余容量时，转换可能重新分配。
- 回退缓存时成对移除恢复与保存步骤，原有 Cargo 测试与第三方依赖缓存可独立运行。回退工具版本时一并还原清单、锁文件、工具链和 Action 引用。

## 验收与验证

- [x] 直接依赖和 Action 版本一致，工作区通过质量检查，默认游戏不引入工程工具。
- [x] 依赖恢复后启用包装器，测试成功后才执行保存。PR、非主分支、精确命中或无对象时不上传。冷启动不启用缓存。
- [x] 独立构建目录能复用真实 Rust 对象，损坏的工具归档在启用前被拒绝。

| Windows x64 | 结果 |
| --- | --- |
| 锁定依赖与工具准备 | `cargo fetch` 仅改变 yuki 相关条目，`cargo bootstrap` 通过 |
| `cargo tree --locked` | 检查 `normal,build --target all` 和 `yuki-xtask` feature。默认与灰盒仅经 `aoidos-platform` 使用旧版 `yuki-platform`，均未引入 `yuki-xtask` |
| 工具链对照 | Rust 1.100.1、1.101.0 均复现同一错误类型的 62 条 Clippy 诊断，调整标识后 1.100.1 的 `historia-luau` 全目标 Clippy 通过 |
| 检查点兼容性 | 临时工程用 `d2b92d1` 生成会话检查点，新版恢复再序列化后 305 字节逐字节相同，旧版可回读。6 类非法 ID 均返回原诊断 |
| `cargo quality`、`cargo verify-changed` | 均通过，终审补测后每次共 330 次 Rust 测试执行，含默认与全 feature 桌面测试。最初一次土伦夹具临时目录报 Windows 错误 5，单独连跑 16 轮和全仓复验均未复现 |
| `cargo provision --miri`、`cargo ub-check --isolated --quick` | 隔离工具链与缓存信息可用，终审补测后核心 42 项、调度器 51 项通过 |
| `cargo dependency-audit` | 公告、禁止项、许可证与来源均通过。保留重复依赖警告，包括上述两个来源的 `yuki-platform` |
| `cargo luau-coverage` | 工具链夹具 3/3，土伦 56/56、渡口 13/13、来信 16/16 |
| 工作流检查 | `actionlint` 通过。按锁定的 Action 清单验证 17 个作业涉及的 78 处组合 Action 调用，核对 5 组 Rust、7 组脚本工具和 Miri 的恢复与保存顺序。7 组实际 `cargo test-plan --ci` 输入符合预期 |
| 缓存脚本 | 用 Git Bash 检查三种脚本工具的键、二进制摘要与各 9 种路径发布条件。Kit 自测在临时目录保留 MSVC 输出文件，配置和包装器测试通过。损坏的 sccache 包被拒绝，未写包装器环境变量。详见[复测报告](../benchmark/verification/rust-sccache.md) |
| 实际编译命中 | 两次对照结果一致。新目标目录复测 `xtask` 命中 Rust 45/53、C/C++ 74/74。保留第三方产物的工作区命中 Rust 7/7。空对象目录收尾时未发出上传标记 |

## 结果与剩余项

- 工作流批量迁移由 `gpt-6-luna`（`medium`）实施。主代理集成时纠正 Ubuntu 安装 Action 的仓库名，复核所有共享 Action 的来源与版本。
- 三项独立只读检查均由 `gpt-6.1-terra`（`medium`）执行。依赖与兼容性检查未见阻断项，另用基线代码复核存档。CI 与运行成本检查指出不可变坏快照无法自动覆盖，补充了[失效恢复方法](../standards/ci.md#损坏缓存的恢复)，保留上游校验失败即停止的策略。测试与文档检查指出缺少池、容量和每周 Luau CLI 分支的 PR 回归，已补断言和 Unix 键生成测试。
- 独立终审由 `gpt-6.2-sol`（`medium`）检查完整差异。终审指出前序检查后新增的用例遗漏 Linux 发行版字段和每周 CLI 缓存步骤。已用固定的 Ubuntu 24.04 字段执行 Linux 分支，核对每周诊断的恢复、执行与成功保存顺序。临时工程改用 Windows Git Bash 后，Clippy、4 项回归测试通过，8 种故意破坏的配置均被检出。实际 Luau CLI 覆盖率仍由每周诊断执行。
- 终审代理再次只读核对修复后的完整差异、调用清单和复测日志，两项缺口均已关闭，未发现新增问题。`git diff --check` 和 98 个文档相对链接及锚点检查通过。
- 与[任务 027](027-kit-alignment-and-scene-loading.md) 一同提交。[Ubuntu 主分支作业](https://github.com/Aoidos-Games/aoidos-historia/actions/runs/52961103907)从空对象池生成了两组快照。后续运行已验证[恢复与实际命中](../benchmark/verification/ci-dependencies.md#托管作业的开销)。Linux AddressSanitizer 的记录见任务 027。三平台托管验证仍未齐全。
