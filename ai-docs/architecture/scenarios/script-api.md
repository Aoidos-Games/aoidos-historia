# 脚本协议

| 方向 | 首版协议 |
| --- | --- |
| Rust → Luau | `ScheduledEvent`、`ChoiceMade`，携带事件 ID、模拟分钟、来源和本次规则所需的只读字段 |
| Luau → Rust | `SetFact`、`AdjustRelationship`、`ScheduleEvent`、`OfferChoice`、`RecordMoment`、`EndSession`，以及 `api_version = 2` 的 `DrawEvent` |

事实使用剧本声明的布尔、约定范围内的整数或稳定 ID。命令解码后由 Rust 逐项检查，包括目标 ID、时间边界、允许的状态转移和数量。提交语义见[模拟与状态机](../simulation/transactions.md)。Rust 协议是字段与类型的权威来源，随脚本 API 交付 `.d.luau`。首版通过契约测试对齐声明和运行时，声明规模扩大后再考虑生成器。

入口返回 `(event: HistoriaEvent, context: HistoriaContext) -> { HistoriaCommand }`。事件通过 `kind` 区分，含 `event`、`minute` 和可选 `source`，`ChoiceMade` 额外携带 `choice` 和 `option`。`source` 指安排本事件的事件 ID，初始排程没有来源。只读上下文包含 `protagonist`、`facts` 和 `relationships`。

| `kind` | 命令字段 |
| --- | --- |
| `SetFact` | `fact`、`value` |
| `AdjustRelationship` | `person`、`delta` |
| `ScheduleEvent` | `event`、`minute` |
| `DrawEvent` | `pool`，引用 `world.toml` 中的随机池 |
| `OfferChoice` | `choice`，可用选项来自世界定义 |
| `RecordMoment`、`EndSession` | `key`，引用包的默认词表 |

持久叙事状态通过事实和领域命令显式表达。宿主实现约束和 VM 的生命周期见[Luau 规范](../../standards/luau.md)。

`Command` 契约测试对每个 Rust 变体穷尽匹配，并将其标签与字段名和 `historia.d.luau` 逐项比较。`tests/luau/fixtures/positive/script-api.luau` 同时由 Luau 分析器检查，并由实际 VM 执行和解码，以覆盖共享的 API 示例。校验入口要求存在权威声明，不回退到工具链占位定义。

历史锚点方案让主要偏离走已声明的事件与 Luau 命令。演出映射消费已提交的事件。协议或版本变更随对应实现和契约夹具交付。[历史锚点设计](../simulation/anchors.md) · [历史场景表现](../application/historical-presentation.md)
