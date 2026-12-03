# 脚本协议

| 方向 | 首版协议 |
| --- | --- |
| Rust → Luau | `ScheduledEvent`、`ChoiceMade`，携带事件 ID、模拟分钟、来源和本次规则所需的只读字段 |
| Luau → Rust | `SetFact`、`AdjustRelationship`、`ScheduleEvent`、`OfferChoice`、`RecordMoment`、`EndSession` |

事实使用剧本声明的布尔、约定范围内的整数或稳定 ID。命令解码后由 Rust 逐项检查，包括目标 ID、时间边界、允许的状态转移和数量。提交语义见[模拟与状态机](../simulation/transactions.md)。Rust 协议是字段与类型的权威来源，随脚本 API 交付 `.d.luau`。首版通过契约测试对齐声明和运行时，声明规模扩大后再考虑生成器。

持久叙事状态通过事实和领域命令显式表达。宿主实现约束和 VM 的生命周期见[Luau 规范](../../standards/luau.md)。
