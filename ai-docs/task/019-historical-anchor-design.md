# 019 — 历史锚点与表现设计

- 状态：`implemented`
- 依赖：[011 — 事件触发与事件链](011-event-triggers-and-chains.md)、[018 — 空间基础与第一人称灰盒](018-first-person-graybox.md)
- 来源：[历史锚点 #35](https://github.com/Aoidos-Games/aoidos-historia/issues/35) · [历史表现 #36](https://github.com/Aoidos-Games/aoidos-historia/issues/36)

## 目标与范围

明确历史锚点的时间窗口、两种失效处理、资料状态与无窗口验证边界。形成土伦首个切片的候选锚点和表现清单，说明演出、地图底图和时间图层如何消费已提交状态。

## 设计与实施

历史锚点设计记录现行规则约束、API v3 候选文件、首期测试矩阵及待决玩法。表现设计保留与灰盒和资源 ID 的接口，等待真实场景决定正式 cue、覆盖及复用方式。[历史锚点](../architecture/simulation/anchors.md) · [历史场景表现](../architecture/application/historical-presentation.md)

## 验收与验证

- [x] 文档按 Q1 至 Q11 和 G1 至 G15 说明已选择或延后事项。
- [x] 写明 cue、时间图层与临时场景模块清单，互链锚点、资源与灰盒。
- [ ] 后续拿到玩法结论、核对史料，才交付 API v3、三语切片及其重放验收。

设计页与包格式、脚本协议、排程及资产接口已对齐并核对相对链接。Issue #35 继续跟踪玩法决议、史料核对和后续实现。
