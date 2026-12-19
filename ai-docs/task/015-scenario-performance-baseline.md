# 015 — 分阶段剧本性能基准

- 状态：done
- 依赖：[011 — 事件触发与事件链](011-event-triggers-and-chains.md)、[013 — 无窗口剧本试跑](013-headless-scenario-runs.md)

## 目标与范围

以《小镇来信》固定的送信与托人路线为输入，独立观测包读取与校验、Luau VM 装配和事件推进的耗时。借鉴的测量方式见 [game-TBD 设计对照](../research/game-tbd.md#后续参考)。

## 设计与实施

基准通过 [Cargo 工具链](../standards/toolchain.md)使用锁定的 release 构建。采样前对照事件顺序、停止分钟与结局。每次采样使用相同内容摘要、种子与选择序列，分别报告最小值、中位数和 P95。会话推进测量复用普通试跑的驱动。

## 验收与验证

- [x] 三个阶段分开采样，覆盖两种结局。报告可复验输入和各阶段样本数。
- [x] 非法样本数返回非零状态。选择、结局或事件序列与夹具不符时停止基准并给出诊断。

| 环境或命令 | 预期 | 实际结果 |
| --- | --- | --- |
| `cargo performance --samples 20` | 固定两条路线，记录各阶段原始统计 | macOS ARM64 / Rust 1.100.1，20 样本通过 |
| `cargo test --locked -p xtask` | 样本参数、统计和工具入口回归通过 | 37 项通过 |

## 结果与剩余项

已将分阶段采样数据统一迁至[《小镇来信》分阶段性能基线](../benchmark/scenario/ferry-baseline.md)，后续对比均在 `ai-docs/benchmark/` 维护。
