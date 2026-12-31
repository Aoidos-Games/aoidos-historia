# 线程与并行

## 原则

一次会话只有一个提交者。事件按分钟和入队序号执行，同一事件的命令依次生效，下一回调读取前一回调已提交到本意图的结果。条件同时命中时按声明顺序入队，随机池按既定候选顺序抽票。失败、读档和重新选择不得改变后续轨迹。见[时钟和事件](../simulation/clock-and-events.md)与[事件触发](../simulation/event-triggers.md)。

先在同机固定输入测量热点，再改变算法和线程归属。主线程需要及时处理窗口事件与绘制请求，不能等待后台 I/O 或轮询直到任务完成。把工作移到另一个线程可以降低主线程占用，模拟吞吐量和响应时延须各自测量。

## 已实现

### Bevy 0.20.1

桌面打开 `multi_threaded`，`DefaultPlugins` 采用默认任务池和[流水线渲染](https://github.com/bevyengine/bevy/blob/a0577b5c6a7b208719dd761c5c6a7a539e472a97/crates/bevy_internal/src/default_plugins.rs#L50-L59)。[任务池插件](https://github.com/bevyengine/bevy/blob/a0577b5c6a7b208719dd761c5c6a7a539e472a97/crates/bevy_app/src/task_pool_plugin.rs#L71-L256)以[可用并行度](https://github.com/bevyengine/bevy/blob/a0577b5c6a7b208719dd761c5c6a7a539e472a97/crates/bevy_tasks/src/lib.rs#L124-L135)为起点。标准库的 [`available_parallelism`](https://doc.rust-lang.org/std/thread/fn.available_parallelism.html) 估计当前进程可用的逻辑并行度，可能受运行环境限制。Bevy 查询失败时取 1，默认总预算下限为 1，上限为 `usize::MAX`。

IO、AsyncCompute 依次取总预算的 25%，四舍五入并受剩余预算限制，各自再截到 1 至 4。Compute 取剩余量，至少 1。各池下限可导致小核数设备的线程数超过预算。以下为源码推算。

| 可用并行度 | IO | AsyncCompute | Compute |
| ---: | ---: | ---: | ---: |
| 2 | 1 | 1 | 1 |
| 8 | 2 | 2 | 4 |
| 16 | 4 | 4 | 8 |
| 32 | 4 | 4 | 24 |

`TaskPoolPlugin` 的 `TaskPoolOptions::with_num_threads` 可固定预算，也可分别配置池策略。主线程和[流水线的渲染线程](https://github.com/bevyengine/bevy/blob/a0577b5c6a7b208719dd761c5c6a7a539e472a97/crates/bevy_render/src/pipelined_rendering.rs#L177-L198)另计。其他库也可能创建线程，表内数字只描述三个池。

[ECS 多线程执行器](https://github.com/bevyengine/bevy/blob/a0577b5c6a7b208719dd761c5c6a7a539e472a97/crates/bevy_ecs/src/schedule/executor/multi_threaded.rs#L528-L562)同时考虑资源访问、显式顺序、独占与非 `Send` 系统。独占系统须独占执行，非 `Send` 系统[回到主线程](https://github.com/bevyengine/bevy/blob/a0577b5c6a7b208719dd761c5c6a7a539e472a97/crates/bevy_ecs/src/schedule/executor/multi_threaded.rs#L665-L680)。派发、同步与缓存竞争有成本。增加工作线程不会自动拆分一次串行求值。`Update` 的顺序审查见 [Bevy 规范](../../standards/bevy.md#系统顺序消息与异步调度)。

### 当前归属

| 所有者 | 职责与限制 |
| --- | --- |
| 主线程上的 `Host` | 以 `NonSend` 注册，持有活动会话、`Script` 和带内部可变性的诊断状态。`tick` 提交到期分钟，每帧最多 8 个意图。选择、快进、预览推进、进场与读档后的 VM 装配、读档后的领域检查点校验与恢复、保存前的检查点复制也占用主线程。 |
| 单次后台任务 | 扫描和校验包、准备预览包、校验工坊来源、查询槽位、读取 SQLite 与保存（含恢复槽写入）。发布前核对所属会话或草稿。启动时配置读取仍同步。 |
| `historia-core` | 单线程使用[撤销日志](../simulation/transactions.md#撤销日志)处理意图，按顺序应用事件与命令。事件执行后按[条件索引](../simulation/event-triggers.md#条件索引)筛选规则，跳过已触发项，按原条件短路求值。抽票先合计合格候选权重再定位目标。 |
| `historia-luau` | `mlua 0.12.3` 只启用 `luau`，每台 VM 以 `Rc<Cell<_>>` 维护中断预算。`Script` 不能跨线程移动，[上游同步实现](https://github.com/mlua-rs/mlua/blob/cbd45a79ffdcf424314eaf43b51dcb6807ef5297/src/types/sync.rs)也受 `send` 控制。入口环境每次重建，[只读子表](../scenarios/script-api.md#只读上下文)在同一 VM 内按版本复用。 |

## 研究结论

[#58 的 Linux 探索](https://github.com/Aoidos-Games/aoidos-historia/issues/58)基于 `5b89868`，8 个逻辑核、release、每项两次。长时间线复制和全量上下文装配都随输入增长，条件扫描随规则数增长。试开 `send` 增加了小夹具的单线程耗时。探索所用临时程序、系统负载和计时边界不同，后续对照统一使用[本仓规模基准](../../benchmark/scenario/simulation-scale.md)。

同一会话中命令与下一事件有因果依赖。可并发校验互相独立的包或会话。仅对条件匹配并行时，也须先收集候选再按声明顺序提交。SQLite 读写已经移出主线程，仍需关注检查点复制。`Update` 中大部分系统共同访问 `Host`，单独解除串联的收益有限。

## 已确认的路线与进度

[维护者确认的 D1–D7](https://github.com/Aoidos-Games/aoidos-historia/issues/58#issuecomment-8253583604)决定先测量、再逐项优化串行热点、最后调整线程归属。每项对照小档与中档，检查顺序、结局、快照、随机状态和恢复，记录同机至少两次 release 数据。

| 决定 | 做法 |
| --- | --- |
| D1、D7 | 已建立规模基准。小档 1 千事实、1 千规则、1 万条纪事，中档各放大十倍。先降低串行成本。 |
| D4 | 已实现意图撤销日志。错误时逆转修改，保持公开快照、检查点与存档格式。 |
| D5 | 已实现 VM 内普通表增量同步。版本失配、回滚或换会话后重建。见[基准与限制](../../benchmark/scenario/luau-context.md)。 |
| D6 | 已实现单线程条件索引。按写入键和时间边界筛选，按声明顺序提交。见[对照与恢复成本](../../benchmark/scenario/trigger-index.md)。 |
| D2、D3 | 规划在专用模拟线程内创建 VM，独占会话并依次处理意图。主线程只消费属于当前代际的结果，错误转换为可传递的诊断，工坊预览遵循同一规则。保持 `mlua/send` 关闭。 |

## 候选与待验证

- 保留现有宿主并把字节码编译前移、把活动会话移入 AsyncCompute 池、开启 `send` 或并行试跑多个独立 VM，均留待实际工作量支持时再评估。
- 结构共享的快照、按需代理表、并行匹配条件和批量推进分钟会影响接口、遍历、排序或停点。当前保留普通表与逐分钟提交。随机池可研究减少重复筛选，抽票顺序和空池行为保持不变。
- 单次入口执行占比、跨 VM 一致性、渲染与文字布局耗时、不同核数的实际线程数和多会话上限仍需单独验证。无窗口规模数据不能推算真实桌面帧率。
