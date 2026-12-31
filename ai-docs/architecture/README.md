# 架构索引

《往事录》是以人物经历为中心的模拟器。架构契约按板块维护。各板块的 README 用于导航，具体规则放在所属专题，不绑定具体任务编号。实现状态统一见[任务索引](../task-index.md)。

## 按问题查找

| 问题 | 阅读顺序 |
| --- | --- |
| 哪些操作会切换页面，哪些只改变剧情 | [应用状态机](application/state-machine.md) → [会话阶段](simulation/session.md#状态转移) → [流速与快进](simulation/time-controls.md) |
| 一次选择如何生效，失败时如何恢复 | [宿主装配](foundation/runtime.md) → [意图与提交](simulation/transactions.md) → [界面投影](application/presentation.md) |
| 加载、模拟或存档在后台运行时，谁能发布结果 | [宿主操作](foundation/concurrency.md#宿主操作) → [会话代际与发布](foundation/concurrency.md#会话代际与发布) → [存读档](storage/lifecycle.md) |
| 剧本与存档现在能用哪些版本 | [当前兼容范围](scenarios/version-plan.md#当前兼容范围) → [包格式](scenarios/package-format.md) → [脚本协议](scenarios/script-api.md) |
| 土伦能玩到哪里，还有哪些设计未接入 | [叙事首片](product/napoleon/napoleon-toulon.md) → [玩家行动与到场资格](simulation/player-actions.md) → [历史场景表现](application/historical-presentation.md) |

## 按板块查找

| 板块 | 内容 |
| --- | --- |
| [产品](product/README.md) | 用户体验、验证剧本与正式剧本 |
| [基础架构](foundation/README.md) | crate、模块职责、依赖方向和宿主装配 |
| [模拟](simulation/README.md) | 会话状态、时钟、事件顺序与原子提交 |
| [应用](application/README.md) | 页面生命周期与界面投影 |
| [剧本包](scenarios/README.md) | 包结构、加载流程和脚本协议 |
| [存档](storage/README.md) | 存档结构、事务和兼容性 |
| [国际化](i18n/README.md) | 翻译数据、语言选择与显示 |
