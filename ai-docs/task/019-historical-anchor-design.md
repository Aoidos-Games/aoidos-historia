# 019 — 历史锚点与表现设计

- 状态：`done`
- 依赖：[011 — 事件触发与事件链](011-event-triggers-and-chains.md)、[018 — 空间基础与第一人称灰盒](018-first-person-graybox.md)
- 来源：[历史锚点 #35](https://github.com/Aoidos-Games/aoidos-historia/issues/35) · [历史表现 #36](https://github.com/Aoidos-Games/aoidos-historia/issues/36)

## 目标与范围

明确历史锚点的时间窗口、两种失效处理、资料状态与无窗口验证边界。形成土伦首个切片的候选锚点和表现清单，说明演出、地图底图和时间图层如何消费已提交状态。

## 设计与实施

拿破仑剧本单独记录 Q1 至 Q11 的玩法决议及史料。表现设计保留与灰盒和资源 ID 的接口，正式 cue 和场景模块随实际呈现落地。[拿破仑剧本](../architecture/product/napoleon/napoleon-toulon.md) · [历史场景表现](../architecture/application/historical-presentation.md)

| RFC 议题 | 处理与权威文档 |
| --- | --- |
| G1 条件组合与阈值 | 首片实现合取和阈值，API v4 已交付 `any` / `not` 组合子（深度上限 16）。[条件规则](../architecture/scenarios/package-format.md#条件规则与随机池) |
| G2 定时检查、G3 取消排程 | 精确到时用预排的边界事件。暂不支持取消，已结算的关闭事件检查阶段后空转。[生命周期](../architecture/simulation/anchors.md#数据与生命周期) |
| G4 ID 字符、G5 ID 事实引用 | 领域 ID 只用 ASCII 字母、数字、`_` 和 `-`。`Fact::Id` 只能引用已声明的人物、事件、选择或选项，锚点阶段用整数。[包格式](../architecture/scenarios/package-format.md) |
| G6 人物状态、G7 数值效果 | [人物模型](../architecture/simulation/people-and-world.md)规划由声明生成事实。API v4 已交付整数事实增减命令 `AdjustFact`。[脚本协议](../architecture/scenarios/script-api.md) |
| G8 阵营、G9 跨章节状态 | 暂不建阵营实体。采用[单局连续会话](../architecture/product/continuous-session.md)，无需章节间搬运状态。 |
| G10 日历、G11 第一人称动作 | [历法与叙事文本](../architecture/i18n/narrative.md)归呈现与存档设计。[行动入口](../architecture/simulation/player-actions.md)由适配器提交，会话校验。首片使用桌面叙事入口。 |
| G12 当前分钟、G15 声明与验证 | 当前分钟取 `event.minute`。锚点复用既有命令，类型声明、解码和覆盖率同步验证。[脚本协议](../architecture/scenarios/script-api.md) |
| G13 版本门控、G14 工坊保留 | 锚点从 API v3 起启用。手写包经工坊编辑和发布保留原始锚点字节。[锚点文件](../architecture/scenarios/package-format.md#历史锚点) · [工坊契约](../architecture/scenarios/workshop.md) |

## 验收与验证

- [x] 记录 Q1 至 Q11 的玩法决议与 G1 至 G15 的实施边界。
- [x] 写明 cue、时间图层与临时场景模块清单，互链锚点、资源与灰盒。
- [x] 在任务 020 跟踪实现及可复验路线。

设计页与包格式、脚本协议、排程及资产接口对齐。API v3、三语切片及重放验收见[任务 020](020-historical-anchor-runtime.md)。[任务 036](036-toulon-replay-acceptance.md)复核议题验收和各项归属。[任务 037](037-toulon-presentation.md)跟踪土伦专用演出。
