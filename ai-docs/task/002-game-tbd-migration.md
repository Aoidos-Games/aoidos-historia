# 002 — game-TBD 选择性移植与优化

- 状态：macOS、Linux 和 Windows 的编译与自动化测试已通过；窗口冒烟已验证 macOS 与 Linux（见[任务 007](007-open-issues.md#结果与剩余项)），Windows 窗口冒烟待验证
- 依赖：[001 — Caret Rust 脚本层](001-caret-rust-toolchain.md)

## 目标

以 [game-TBD 的固定版本和原文件](../research/game-tbd.md)为依据，挑选对人物经历模拟仍有用的行为和实现。让最小桌面应用从目录加载剧本并处理真实 Luau 回调，从第一批迁入的 crate 起沿用 001 的格式、lint、测试和分层检查。

## 移植与优化

| 候选能力 | 在《往事录》中的做法 |
| --- | --- |
| 剧本清单、入口和包内引用校验 | 把可借鉴的清单校验、错误定位和测试样例接入 `historia-luau`。内置和外部包共用一个加载器，错误隔离到单个包。 |
| 脚本命令队列与载入失败诊断 | 将有用的命令边界和诊断行为适配为 Luau 回调、只读上下文及 Rust 端校验。每个领域事件产生一批待校验命令，整条意图通过后按[模拟提交协议](../architecture/simulation/transactions.md)一次提交。 |
| 时间推进和事件触发 | 保留定时触发与选择影响后续的意图，用 `historia-core` 的整数模拟分钟、确定性排程和会话意图实现。 |
| 桌面装配与源项目测试 | 核对 Bevy 0.20 API，按[前后端边界](../architecture/foundation/frontend-backend.md)建立最小窗口。迁入有价值的验证用例，覆盖成功、非法包和脚本失败回滚。 |

以可观察行为和回归用例验证移植结果。旧模型、贴图、物理、按帧 Lua Actor 及其跨线程往返保留在原项目。构建和验证统一使用 001 的 Cargo 入口。后续将这些能力装配成完整双语 Demo，再接入 SQLite 续玩。

## 验收

- [x] 每一项实际移植验收对应可观察行为或回归用例。
- [x] 小型剧本夹具经同一个加载器、真实 Luau 与 Rust 命令入口处理排程事件。无效包有诊断。同一次推进里，若第一个事件写入事实和时间线、第二个事件返回非法命令，事实、时间线和事件队列都保留推进前的状态。
- [x] 用相同输入验证事件顺序。记录脚本调用次数、跨边界字段与 Bevy feature 变化，性能收益以可复验数据为准。
- [x] 001 的质量入口和[分级检查](../standards/layering.md)覆盖新增 crate，三平台记录编译与 Bevy feature 结果；macOS（本机）与 Linux（[任务 007](007-open-issues.md#结果与剩余项)）已验证可打开最小窗口。
- [ ] Windows 目标机从终端打开最小窗口并记录冒烟结果。
- [x] 用嵌入 Luau VM 扩展第一方脚本的[覆盖率范围](../standards/testing.md#覆盖率基准)，将已接入的产品脚本纳入 85% 门槛。

## 验证

| 环境或命令 | 实际结果 |
| --- | --- |
| macOS ARM64 `cargo quality` | 工作区通过 57 项测试。包括路径与版本诊断、取消后丢弃迟到结果、重新开局读取修改和失败后使用上次校验通过的内容。 |
| `cargo scenario check scenarios/tea-at-the-ferry` | 使用与桌面相同的目录校验器和嵌入 VM，成功校验《渡口茶棚》。不兼容的测试包报告 `scenario.toml` 与 `schema_version`。 |
| `tests/rust/scenario_migration.rs` | 《渡口茶棚》的完整单次走法调用 4 次规则，依次处理到达、同分钟谈话、选择和收尾。相同输入的回调序列和快照一致，两种选择产生不同结局。回滚夹具的第二次回调返回未声明事实，保留原有快照、时间线与队列，再推进到第一个事件可成功。 |
| `cargo luau-coverage` | 工具链夹具 3/3 行，《渡口茶棚》嵌入 VM 为 13/13 行，两者达到 85% 门槛。报告在 `target/luau-coverage/`。 |
| `cargo coverage` | Rust 工作区 52.73%。核心 87.39%，Luau 适配层 91.14%，桌面 48.09%，工具层 21.16%。报告在 `target/rust-coverage/`。 |
| `cargo ub-check`、`cargo sanitize` | Miri 通过 24 项。AddressSanitizer 通过核心、嵌入 Luau 和工具层的 48 项测试。macOS 全桌面插桩的尝试遇到 Apple 链接器的初始化指针报错，桌面由正常质量入口和窗口冒烟验证。 |
| `cargo run --locked -- --smoke` | macOS ARM64 的 Bevy 窗口启动，加载《渡口茶棚》并在模拟第 5 分钟产生 2 条时间线记录。运行成功，Apple 链接器仍有紧凑展开表大小提示，winit 在关窗时记录销毁顺序告警。 |
| 三平台依赖图 | 通过锁定的 Cargo 目标图核对 macOS ARM64、Linux x64 与 Windows x64 的 Bevy feature。Linux 单独启用 X11。 |
| Linux x64 与 Windows x64 | Ubuntu [主分支 CI](https://github.com/Aoidos-Games/aoidos-historia/actions/runs/47126604188)的全量质量检查通过，Windows [每日检查](https://github.com/Aoidos-Games/aoidos-historia/actions/runs/47133187872)的锁定工作区测试通过。两者编译了桌面与 Luau C++。窗口冒烟见上方 macOS 记录及[后续验证](007-open-issues.md)。 |

## 结果与剩余项

Rust → Luau 传递 `kind`、`event`、`minute`、可选 `source`，选择事件额外传 `choice` 和 `option`。上下文只读，包含 `protagonist`、`facts` 和 `relationships`。Luau → Rust 只返回[脚本协议](../architecture/scenarios/script-api.md)中的命令。候选状态由核心校验并一次提交。

桌面通过目录适配器选择内置与玩家目录，加载器处理路径边界、版本和引用。Bevy 仅拆入窗口、UI 按钮、文字及对应平台的 feature，依赖配置见[依赖管理](../standards/dependencies.md#版本基线与引入顺序)。记录以功能与调用次数为准，尚未测量与旧引擎的性能差异。

独立复核检查了排程和回滚、Luau 边界、平台目录适配与窗口交互。已补上列表滚动、有界后台加载、重新开局重读和有效缓存回退。`brooks-review` 最终复核确认默认词表的选择键校验、后台路径状态判定和重新开局与扫描共用的身份检查均已修复。
