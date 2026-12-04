# 前端与后端

桌面应用在同一进程运行。前端与后端以 Rust 类型和模块边界通信。前端由 Bevy 实现。后端包括纯 Rust 模拟核心，以及为组合根提供 Luau 与存档能力（规划：`task 004`）的适配器。Bevy 的渲染子应用属于呈现管线。

```text
crates/
├── historia-bevy/     # 启动入口、Bevy UI、workshop、scenario_source、session_host、desktop_smoke 与 storage 适配器（规划：task 004）
├── historia-core/     # 纯 Rust 领域会话、时钟、事件、命令与阶段
├── historia-luau/     # 剧本目录加载、语言路由（locale）、mlua 宿主、工坊模块（workshop）、覆盖率验证与脚本 API 类型声明
└── xtask/            # Cargo 开发调度器
scenarios/            # 随项目交付的剧本源码与数据
```

| 路径 | 示例 |
| --- | --- |
| UI → 模拟 | 按钮提交 `Choose` 意图与当前选择实例 ID，`session_host` 把有效意图交给 `Session`。 |
| 模拟 → UI | 宿主返回已提交的领域快照、时间线新增条目与可用操作。UI 根据 ID 更新视图。 |
| 模拟 ↔ Luau | `Session` 通过规则接口输入事件与只读字段，获取待验证的命令。 |
| 存读档（规划：`task 004`） | UI 发起请求，宿主调用 `storage` 保存或加载 DTO。恢复成功才切换会话。 |

`historia-bevy::ui` 通过 `session_host` 走同一入口；规划中的 `storage` 模块（`task 004`）只使用 Rust 与 SQLite API。无窗口测试直接驱动核心和脚本适配器。未来如果需要第二个 CLI 或图形前端，提取共用宿主和存档适配器，复用相同的领域入口。[分层和依赖方向](layering.md)
