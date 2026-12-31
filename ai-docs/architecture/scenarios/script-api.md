# 脚本协议

| 方向 | 首版协议 |
| --- | --- |
| Rust → Luau | `ScheduledEvent`、`ChoiceMade`，携带事件 ID、模拟分钟、来源和本次规则所需的只读字段 |
| Luau → Rust | `SetFact`、`AdjustRelationship`、`ScheduleEvent`、`OfferChoice`、`RecordMoment`、`EndSession`，API v2 起支持的 `DrawEvent`，以及 API v4 起支持的 `AdjustFact` |

事实使用剧本声明的布尔、约定范围内的整数或稳定 ID。命令解码后由 Rust 逐项检查，包括目标 ID、时间边界、允许的状态转移和数量。提交语义见[模拟与状态机](../simulation/transactions.md)。Rust 协议是字段与类型的权威来源，随脚本 API 交付 `.d.luau`。首版通过契约测试对齐声明和运行时，声明规模扩大后再考虑生成器。

入口返回 `(event: HistoriaEvent, context: HistoriaContext) -> { HistoriaCommand }`。事件通过 `kind` 区分，含 `event`、`minute` 和可选 `source`。`ScheduledEvent.source` 指安排或触发它的事件 ID，初始排程没有来源。`ChoiceMade` 携带 `choice` 和 `option`，其 `event` 和 `source` 继承发出该选择的事件。只读上下文包含 `protagonist`、`facts` 和 `relationships`，可读取同一意图中已按序应用的变更。

| `kind` | 命令字段 |
| --- | --- |
| `SetFact` | `fact`、`value` |
| `AdjustFact` | `fact`、`delta`（API v4 起，对整数事实做溢出检查的加减；禁止修改受管锚点状态事实） |
| `AdjustRelationship` | `person`、`delta` |
| `ScheduleEvent` | `event`、`minute` |
| `DrawEvent` | `pool`，引用 `world.toml` 中的随机池 |
| `OfferChoice` | `choice`，可用选项来自世界定义 |
| `RecordMoment`、`EndSession` | `key`，引用包的默认词表 |

持久叙事状态通过事实和领域命令显式表达。宿主实现约束和 VM 的生命周期见[Luau 规范](../../standards/luau.md)。

`Command` 契约测试对每个 Rust 变体穷尽匹配，并将其标签与字段名和 `historia.d.luau` 逐项比较。`tests/luau/fixtures/positive/script-api.luau` 同时由 Luau 分析器检查，并由实际 VM 执行和解码，以覆盖共享的 API 示例。校验入口要求存在权威声明，不回退到工具链占位定义。

## 只读上下文

`context`、`facts` 和 `relationships` 都是只读普通表，支持 `pairs` 与 `rawget`。剧情不可依赖散列表的遍历顺序或引用地址。每次回调重新加载入口并创建独立环境、事件和外层上下文。

[脚本实例](../../../crates/historia-luau/src/script/context.rs)只在自己的 VM 中保留上次成功回调的两张子表。仅当[上下文版本](../simulation/transactions.md#规则上下文版本)连续时才复用。宿主在两次脚本执行之间按键写入最终值，新增关系时按完整键序重建关系表。同步失败时恢复只读并舍弃该缓存。回调、命令解码或锚点校验失败也会丢弃缓存。只执行宿主命令的事件和不带版本的直接求值不保留缓存。

大表替换前先释放旧引用，装配期间在内存压力较高时回收临时对象。若持有缓存时入口因内存不足而失败，宿主在回调前释放缓存、回收内存，使用新环境重新加载入口一次。两次共用原中断预算。仍然失败时照常报告错误并回滚，事件回调和命令解码不会重试。

## 锚点介入与结局回调

剧本用 `ScheduleEvent` 请求已声明的介入事件，由宿主检查资格并给出锚点选择。Luau 可读取 `anchor-<id>-state` 来呈现锚点的当前阶段。宿主管理窗口边界、锚点阶段的写入、锚点选择及结局回调的派发。[阶段与结算](../simulation/anchors.md#数据与生命周期)

宿主以 `ScheduledEvent` 同步调用结局。假设事件 `offer-permit` 触发结局 `approve-permit`，字段如下。

| Luau 收到的事件 | `event` | `source` |
| --- | --- | --- |
| 结局回调 | `approve-permit` | `offer-permit` |
| 回调通过 `ScheduleEvent` 安排的后续事件 | 后续事件 ID | `approve-permit` |
| 玩家答复回调通过 `OfferChoice` 发出的普通选择 | `approve-permit` | `offer-permit` |

结局回调先读取阶段更新前的锚点事实。宿主再把阶段更新与脚本命令放在同一意图中应用和提交。单次事件的 64 条命令上限包含一条宿主阶段更新，回调可返回至多 63 条命令。调试轨迹保留触发事件和结局回调，命令错误对应脚本返回数组中的原始序号。[工坊调试控制台](workshop.md#调试控制台与文件监听)
