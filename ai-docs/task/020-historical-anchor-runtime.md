# 020 — 历史锚点运行时与土伦叙事首片

- 状态：`done`
- 依赖：[011 — 事件触发与事件链](011-event-triggers-and-chains.md)、[013 — 无窗口剧本试跑](013-headless-scenario-runs.md)、[019 — 历史锚点与表现设计](019-historical-anchor-design.md)
- 来源：[历史锚点 #35](https://github.com/Aoidos-Games/aoidos-historia/issues/35)

## 目标与范围

先在无窗口验证半开窗口、可介入与缺席、两种前提失效、失败回滚和恢复。随后通过同一加载器交付三语土伦叙事首片，使用现有桌面剧本入口。[历史锚点契约](../architecture/simulation/anchors.md) · [拿破仑剧本](../architecture/product/napoleon/napoleon-toulon.md)

## 设计与实施

`historia-core` 扩展合取条件类型。`historia-luau` 读取 API v3 的锚点声明，生成窗口边界，把结局命令和状态转换放进同一模拟意图。锚点文件纳入 API v3 内容摘要，采用场景目录布局（`schema_version = 2`）的 API v1/v2 包照常加载，旧平铺 `schema_version = 1` 包报告版本迁移诊断。工坊按手写包路径保留原始锚点文件。[包格式](../architecture/scenarios/package-format.md#历史锚点) · [工坊契约](../architecture/scenarios/workshop.md)

## 验收与验证

下表保留最初交付时的命令与结果。提交 `5224f2e` 将 `scenarios/toulon-1793` 迁入 `scenarios/napoleon/scenes/toulon`，现行路径与三语复验见[任务 036](036-toulon-replay-acceptance.md)。

- [x] 开启、结算、关闭空转、恰好截止、无资格失效及系统接替均可独立复验。
- [x] 一分钟准点窗口的到场和迟到分别走介入与缺席。普通土伦窗口允许当天或次日接任，实际结算分钟各自留存。
- [x] 下一时间节点跳过纯内部窗口边界，分别停在错过委任与军议接替的纪事，以及需要玩家选择的位置。
- [x] 同一会话中失败回滚、固定种子重放及窗口内恢复均有断言。
- [x] 核对史实路线、三条主动分歧、错过窗口路线和三语内容。
- [x] 校验旧包身份兼容性及手写包试玩和重新发布。
- [x] 拒绝锚点阶段、边界与待选项互相矛盾的存档，验证同一分钟仍有边界待处理的有效存档。
- [x] 无窗口报告和工坊保留触发事件与实际结局回调。无效的首条脚本命令定位到回调的第 1 条命令。
- [x] 土伦的到场提示读取对应锚点的开放阶段。放宽剧本前提时允许参加，错过窗口的路线在截止分钟结算缺席。行为测试和覆盖率共用具名路线输入。

| 命令 | 验证范围 | 结果 |
| --- | --- | --- |
| `cargo quality` | 全仓格式、lint、剧本校验、默认与全部桌面 feature 测试 | 通过 |
| `cargo test --locked -p historia-luau --test anchor_windows` | 用虚构渡口独立复验宽窄窗口、两种失效策略、事务回滚、后续选择和存档恢复 | 通过 |
| `cargo test --locked -p historia-luau --test toulon_slice` | 史实走向、主动偏离、缺席与组合分歧的最终状态及章末对照，另验固定种子重放和土伦窗口内读档 | 通过 |
| CRLF 检出复验 | 将渡口与土伦的 13 份 TOML 转为 CRLF，实跑上述两个集成测试目标 | 20 项通过 |
| `cargo test --locked -p historia-workshop --lib` | 手写包的编辑、试玩与发布保留锚点原始字节，自动回收区分受管和未标记目录 | 通过 |
| `cargo scenario check scenarios/toulon-1793` | 使用正常包加载入口校验土伦包 | 通过 |
| `cargo luau-coverage` | 土伦首片 Luau 行覆盖率 | 56/56 |
| `aoidos-historia --scenario scenarios/toulon-1793 --language zh-Hant --smoke` | macOS 桌面正常启动，推进到第 480 分钟的委任开场，记录一条纪事 | 通过 |
| `cargo lint layering --check` | 核对跨层依赖边 | 通过 |

## 结果与剩余项

分领域检查核对了锚点生命周期、存档恢复、工坊与文档。修复覆盖坏档一致性、跨层回调诊断、土伦入场规则与路线输入重复，以及文档归属与发布证据约定。独立终审针对 21 条土伦路线复验固定时间推进与逐节点推进的检查点，并确认工坊将宿主转换与 Luau 回调的回滚轨迹分开展示。[脚本协议](../architecture/scenarios/script-api.md#锚点介入与结局回调) · [RFC 记录](019-historical-anchor-design.md)

叙事首片验收完成。第一人称到场与近实时场景见[行动规划](../architecture/simulation/player-actions.md)，土伦专用演出另由[任务 037](037-toulon-presentation.md)跟踪。后续 API v4 条件组合子、`AdjustFact` 与 schema 2 破坏性升级见[任务 025](025-api-v4-and-schema-v2.md)。[第一人称灰盒](../architecture/application/graybox.md) · [历史场景表现](../architecture/application/historical-presentation.md)
