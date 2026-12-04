# 分层和依赖方向

| 工作区 crate | 职责 | 对外边界 |
| --- | --- | --- |
| `historia-core` | 人物状态、时钟、事件队列、选择、结局、模拟规则及领域记录类型 | 会话入口、规则接口、领域事件和命令 |
| `historia-luau` | 剧本清单、初始数据和本地化内容的加载与校验，语言路由，工坊生成/发布与 Luau 宿主解码 | 剧本装载、包校验、工坊包操作和规则实现 |
| `historia-bevy` | Bevy 应用、界面、宿主装配、本地目录适配、模组工坊、界面本地化及存档适配器 | 桌面启动和会话交互 |
| `xtask` | 聚合质量检查、调用剧本校验 | 可独立运行的开发命令 |

`historia-core` 定义规则求值接口，由 `historia-luau` 实现。Bevy 插件把输入转为领域意图，并把已提交的状态投影到界面。存档通过 Rust DTO 读写，SQLite 细节放在 `historia-bevy` 的 `storage` 模块内。

### 模块边界

| 层 | 首批模块与接口 | 验证边界 |
| --- | --- | --- |
| Core | `session` 执行意图，`schedule` 维护离散事件，规则接口接收领域事件并返回领域命令。`Session` 是运行时权威状态。 | 直接用 Rust 假规则驱动模拟，比较状态、事件顺序和时间线。 |
| Scenario | `package` 把文件读入并校验成剧本定义，`scene` 表达场景网格模型，`script` 把 Luau 返回值解码成领域命令，`locale` 处理语言标签规范化与回退，`workshop` 维护工坊模板生成、序列化、暂存发布与来源校验，`verification` 统计脚本覆盖率。文件路径、清单和脚本类型留在该层。 | 对同一测试包跑目录加载、校验和真实 Luau 回调，无窗口或数据库。 |
| App | `ui` 提交意图并绘制视图，`scene_view` 与 `theme` 提供共享 UI 叶组件，`navigation` 与 `handoff` 负责纯导航与跨页面单向交接，`session_host` 装配剧本与会话，`workshop` 提供模组编辑与试玩，`scenario_source` 解析本地目录，`desktop_smoke` 提供冒烟诊断，`storage` 读写版本化 DTO。Bevy `Entity` 和 `Handle` 属于界面。 | 宿主与工坊流程验证目录发现、发布和加载，端到端窗口用桌面冒烟验证，存档通过临时数据库验证保存与恢复。 |

应用间协调放在组合根。各 API 写清数据所有权、输入输出、错误与有效期。允许的直接依赖与 lint 规则见[分级依赖规范](../../standards/layering.md)。
