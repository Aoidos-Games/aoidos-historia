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
| 主线程上的 `Host` | 以 `NonSend` 注册。接收按键、累计前台时间、发出请求并更新界面投影。 |
| `historia-simulation` | 开局加载剧本、读档或接收试玩包，装配并独占活动会话和 VM。按序执行意图、生成纪事窗口、复制确认保存的检查点。 |
| 单次后台任务 | 扫描和校验包、准备预览包、校验工坊来源、查询槽位和保存（含恢复槽写入）。发布前核对所属会话或草稿。启动时配置读取仍同步。 |
| `historia-core` | 单线程使用[撤销日志](../simulation/transactions.md#撤销日志)处理意图，按顺序应用事件与命令。事件执行后按[条件索引](../simulation/event-triggers.md#条件索引)筛选规则，跳过已触发项，按原条件短路求值。抽票先合计合格候选权重再定位目标。 |
| `historia-luau` | `mlua 0.12.3` 只启用 `luau`，每台 VM 以 `Rc<Cell<_>>` 维护中断预算。`Script` 不能跨线程移动，[上游同步实现](https://github.com/mlua-rs/mlua/blob/cbd45a79ffdcf424314eaf43b51dcb6807ef5297/src/types/sync.rs)也受 `send` 控制。入口环境每次重建，[只读子表](../scenarios/script-api.md#只读上下文)在同一 VM 内按版本复用。 |

### 宿主操作

[`Host.operation`](../../../crates/historia-bevy/src/session_host/operation.rs) 独占一次加载或存档操作。它与页面、前台计时、当前会话和模拟请求分别管理。每帧先处理界面动作，再尝试接收模拟结果和宿主操作结果。接收端限定结果类型，主线程不等待。

| 状态 | 允许的输入与完成条件 |
| --- | --- |
| `Idle` | 菜单可扫描目录、开始游戏或读档。活动会话按已发布投影处理操作。 |
| `Loading` | 可取消。只在成功时发布目录或新的会话。失败回到菜单或原工坊草稿。 |
| `Discarding` | 已取消并返回原页。保留接收端到原任务返回或断开，丢弃结果和错误。同帧的取消优先，旧结果不能清除后来的诊断。 |
| `Inspecting` | 在后台检查槽位。检查成功且模拟仍可用时进入确认。 |
| `Confirming` | 允许取消或确认。[恢复槽位](../storage/lifecycle.md#版本与显式恢复)须先选方式，再确认。轮询发现模拟断开时撤回仍在等待的确认。 |
| `Writing` | 确认后才索取本代检查点，等待写入结果。同帧先收到确认再发现断开时，未取得检查点就不能写盘。即使模拟断开也要接收回执。成功时一起发布槽位与可选归档路径。 |

检查、确认和写入期间停止累计前台时间，屏蔽退出、推进和重复保存。失败时释放工作位，保留本次会话的投影。写入任务意外退出时提示重新检查槽位，不能仅凭通道断开推断磁盘提交结果。

### 会话代际与发布

每次[启动](../../../crates/historia-bevy/src/session_host/launch.rs)都新建一对容量为一的通道，专属于这代会话。工作线程完成装配后发送初始投影。界面发布前先检查加载请求是否已取消。普通开局可回退到上次验证成功的包并显示警告。读档按保存的身份与摘要精确匹配，恢复成功后暂停。试玩装配失败或取消时回到原草稿。冒烟模式在首个故事节点提交后才报告就绪。

[模拟通道](../../../crates/historia-bevy/src/session_host/simulation.rs)与目录、启动、存档的单次后台请求分开管理。`Host` 每帧尝试接收一次模拟结果。界面只读上次已发布的阶段、分钟、下一事件分钟和纪事窗口。窗口含最近 7 条记录，结局按每页 24 条请求历史。完整的事实、关系和时间线留在模拟线程。

| 状态 | 允许的操作及转移 |
| --- | --- |
| 空闲 | 接收一次手动意图、时钟批次或翻页。确认保存后由后台任务向当前会话索取完整检查点。 |
| 时钟推进中 | [继续累计前台时间](../simulation/time-controls.md)。保留首个推进、快进或检查存档请求，成功返回后按新投影再次验证。若已进入选择或结局则丢弃旧的推进操作。失败时暂停并放弃延后操作。 |
| 手动推进或翻页中 | 忽略重复提交。保持可见的语言切换和退出入口，运行阶段仍可暂停和调速。结果到达后重开操作入口。 |
| 断开 | 保留最后投影，停钟并显示诊断，允许切换语言和退出。新会话使用独立通道。 |

退出会话时主线程直接丢弃旧端点。新线程创建成功后才接收上一代的线程句柄，在装配前等待上一代退出，主线程不等待。创建失败时保留原句柄供重试。活动会话的 VM 创建、求值与释放都发生在[模拟线程](../../../crates/historia-bevy/src/session_host/simulation/worker.rs)。脚本错误提取阶段和技术细节后再传回，按发布时的语言生成提示。工坊逐意图标记尝试与回滚，最多带回 95 行轨迹，控制台保留首行种子。

## 研究结论

[#58 的 Linux 探索](https://github.com/Aoidos-Games/aoidos-historia/issues/58)基于 `5b89868`，8 个逻辑核、release、每项两次。长时间线复制和全量上下文装配都随输入增长，条件扫描随规则数增长。试开 `send` 增加了小夹具的单线程耗时。探索所用临时程序、系统负载和计时边界不同，后续对照统一使用[本仓规模基准](../../benchmark/scenario/simulation-scale.md)。

同一会话中命令与下一事件有因果依赖。可并发校验互相独立的包或会话。仅对条件匹配并行时，也须先收集候选再按声明顺序提交。SQLite 读写和检查点复制都移出主线程，保存仍需按纪事规模复制。`Update` 中大部分系统共同访问 `Host`，单独解除串联的收益有限。

## 已确认的路线与进度

[维护者确认的 D1–D7](https://github.com/Aoidos-Games/aoidos-historia/issues/58#issuecomment-8253583604)决定先测量、再逐项优化串行热点、最后调整线程归属。每项对照小档与中档，检查顺序、结局、快照、随机状态和恢复，记录同机至少两次 release 数据。

| 决定 | 做法 |
| --- | --- |
| D1、D7 | 已建立规模基准。小档 1 千事实、1 千规则、1 万条纪事，中档各放大十倍。先降低串行成本。 |
| D4 | 已实现意图撤销日志。错误时逆转修改，保持公开快照、检查点与存档格式。 |
| D5 | 已实现 VM 内普通表增量同步。版本失配、回滚或换会话后重建。见[基准与限制](../../benchmark/scenario/luau-context.md)。 |
| D6 | 已实现单线程条件索引。按写入键和时间边界筛选，按声明顺序提交。见[对照与恢复成本](../../benchmark/scenario/trigger-index.md)。 |
| D2、D3 | 已实现独占会话的专用模拟线程。保持 `mlua/send` 关闭。见[界面提交与意图往返对照](../../benchmark/scenario/simulation-thread.md)。 |

## 候选与待验证

- 在包加载时预先编译字节码、把活动会话移入 AsyncCompute 池、开启 `send` 或并行试跑多个独立 VM，均留待实际工作量支持时再评估。
- 结构共享的快照、按需代理表、并行匹配条件和批量推进分钟会影响接口、遍历、排序或停点。当前保留普通表与逐分钟提交。随机池可研究减少重复筛选，抽票顺序和空池行为保持不变。
- 单次入口执行占比、跨 VM 一致性、渲染与文字布局耗时、不同核数的实际线程数和多会话上限仍需单独验证。无窗口规模数据不能推算真实桌面帧率。
