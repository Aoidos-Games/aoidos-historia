# 040 — 意图原子提交与撤销日志

- 状态：`done`
- 依赖：011、039

## 目标与范围

落实 [#58 D4](https://github.com/Aoidos-Games/aoidos-historia/issues/58#issuecomment-8253583604)。消除每个意图开始时随事实和历史增长的整份复制。遵循[意图与提交](../architecture/simulation/transactions.md)，保留公开接口、事件顺序、检查点和 SQLite 格式。

## 设计与实施

由意图独占状态并维护撤销日志。记录发生变动的事实、关系、队列和条件标记。时间线只追加，失败时回到原长度。阶段、来源、序号和随机状态一起提交或恢复。

## 验收与验证

- [x] 同一意图可以观察先前命令的效果。提交、拒绝、规则错误及展开时的行为与旧实现一致。
- [x] 检查点恢复、种子、事件轨迹和结局一致。
- [x] 本地用同机同输入各跑两轮 release，对比两档与短历史。

| 环境或命令 | 预期 | 实际结果 |
| --- | --- | --- |
| `cargo test --locked -p historia-core --all-features --lib` | 先检验原会话逻辑，再换日志实现 | 两侧各 51 项通过。覆盖同键多次写回、缺省与显式零、选择来源、委派后序号耗尽、规则展开、完整检查点及失败重试轨迹 |
| `cargo clippy --locked -p historia-core --all-targets --all-features -- -D warnings`、`cargo ub-check --isolated --packages=historia-core` | 无告警，纯 Rust 通过 Miri | Clippy 通过，Miri 50 项通过，含展开与回滚 |
| `cargo quality`、`cargo verify-changed --base origin/main` | 全仓及受影响下游正常 | 各 388 次测试执行通过，含早期无随机状态的存档与完整检查点还原 |
| Windows 本地显式 `--ignored` | 验证规模夹具和真实桌面系统 | VM 3 项和全功能无窗口桌面流程 2 项通过。没有修改 CI |
| Windows 两档各两轮、Fedora 43 WSL 两档复核 | 新旧输入及检查点一致 | [实测报告](../benchmark/scenario/intent-undo.md)记录单意图 P95、最大值、长短历史与后台负载。中档推进中位数下降约 50%–52%，连续八意图仍超过预算 |
| 旧提交 `aa81c957` 的 SQLite 槽位 | 无格式切换即可继续 | 6 个旧槽位的原始检查点、续玩事件与命令、终态序列化结果一致，读取前后文件字节未变 |
| 相对链接、锚点与 `git diff HEAD --check` | 文件和链接有效 | 84 处相对链接和锚点通过，无空白错误 |

### 存档对照方法

从 `aa81c957` 提取核心、Luau 与桌面存档模块，在隔离目录按产品 feature 构建本地验证程序。`verification/letter` 种子 0 走 `deliver` 和 `ask-neighbor` 两线，分别在第 480 分钟待选、第 750 分钟抽签后及第 960 分钟追加排程后保存。用新核心和同一存档适配器读回六个 SQLite 文件，先与从头重走的同一停点比较，再重建 VM 继续到 1080 分钟。分别得到 `ending.ferry` 与 `ending.ford`。验证程序与测试存档只留在本地构建目录。

## 结果与剩余项

保留检查点的显式快照复制。暂不优化 Luau 上下文和规则筛选。回滚新增排程时会扫描剩余队列，尚未对大批失败写入计时。

两名 `gpt-6-luna`（`medium`）分别处理排程记录与行为回归，主代理负责意图事务、集成、对照及复验。两名 `gpt-6.1-terra`（`medium`）分别只读核对回滚与存档、性能证据与测试。前者未发现行为问题，后者指出意图与提交页仍沿用旧实现措辞，已改为事务内应用和整步回滚。独立终审 `gpt-6.2-sol`（`medium`）核对完整差异，在前序检查未逐项列出的公开接口注释和四个相关架构页发现残余旧措辞。已改为事务与回滚，复跑格式、核心测试、Clippy 与 rustdoc，复核通过。
