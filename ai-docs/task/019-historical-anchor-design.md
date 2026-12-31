# 019 — 历史锚点与表现设计

- 状态：`implemented`
- 依赖：[011 — 事件触发与事件链](011-event-triggers-and-chains.md)、[018 — 空间基础与第一人称灰盒](018-first-person-graybox.md)
- 来源：[历史锚点 #35](https://github.com/Aoidos-Games/aoidos-historia/issues/35) · [历史表现 #36](https://github.com/Aoidos-Games/aoidos-historia/issues/36)

## 目标与范围

明确历史锚点的时间窗口、两种失效处理、资料状态与无窗口验证边界。形成土伦首个切片的候选锚点和表现清单，说明演出、地图底图和时间图层如何消费已提交状态。

## 设计与实施

拿破仑剧本单独记录 Q1 至 Q11 的玩法决议及史料。表现设计保留与灰盒和资源 ID 的接口，正式 cue 和场景模块随实际呈现落地。[拿破仑剧本](../architecture/product/napoleon/napoleon-toulon.md) · [历史场景表现](../architecture/application/historical-presentation.md)

| RFC 议题 | 处理与权威文档 |
| --- | --- |
| G1 条件组合与阈值 | 首片实现合取和阈值，API v4 已交付 `any` / `not` 组合子（深度上限 16）。[条件规则](../architecture/scenarios/package-format.md#条件规则与随机池) |
| G2 定时检查、G3 取消排程 | 以窗口边界事件和状态检查交付首片。[生命周期](../architecture/simulation/anchors.md#数据与生命周期) |
| G4 ID 字符、G5 ID 事实引用 | 沿用现有包 ID 和引用校验。[包格式](../architecture/scenarios/package-format.md) |
| G6 人物状态、G7 数值效果 | [人物模型](../architecture/simulation/people-and-world.md)规划由声明生成事实。API v4 已交付整数事实增减命令 `AdjustFact`。[脚本协议](../architecture/scenarios/script-api.md) |
| G8 阵营、G9 跨章节状态 | 暂不建阵营实体。采用[单局连续会话](../architecture/product/continuous-session.md)，无需章节间搬运状态。 |
| G10 日历、G11 第一人称动作 | 日历和动作适配落在呈现边界，首片使用桌面叙事入口。[呈现边界](../architecture/simulation/anchors.md#与呈现的边界) · [第一人称灰盒](../architecture/application/graybox.md) |
| G12 当前分钟、G15 声明与验证 | 沿用并验证现有 Luau 事件和命令类型。[脚本协议](../architecture/scenarios/script-api.md) |
| G13 版本门控、G14 工坊保留 | 由包加载与工坊发布契约处理。[锚点文件](../architecture/scenarios/package-format.md#历史锚点) · [工坊契约](../architecture/scenarios/workshop.md) |

## 验收与验证

- [x] 记录 Q1 至 Q11 的玩法决议与 G1 至 G15 的实施边界。
- [x] 写明 cue、时间图层与临时场景模块清单，互链锚点、资源与灰盒。
- [x] 在任务 020 跟踪实现及可复验路线。

设计页与包格式、脚本协议、排程及资产接口对齐。API v3、三语切片及重放验收见[任务 020](020-historical-anchor-runtime.md)。
