# 前端与后端

桌面应用在同一进程运行。前端与后端以 Rust 类型和模块边界通信。前端由 Bevy 实现。后端包括纯 Rust 模拟核心，以及为组合根提供 Luau 与存档能力的适配器。Bevy 的渲染子应用属于呈现管线。

```text
crates/
├── historia-bevy/      # Bevy 界面与系统、会话宿主、桌面目录和存档
├── historia-core/      # 纯 Rust 领域会话、时钟、事件、命令与阶段
├── historia-luau/      # 剧本加载、语言路由、Luau 宿主与脚本 API 声明
├── historia-workshop/  # 工坊创作、验证与发布
└── xtask/             # Cargo 开发调度器
scenarios/             # 随项目交付的剧本源码与数据
```

| 路径 | 示例 |
| --- | --- |
| UI → 模拟 | 按钮提交 `Choose` 意图与当前选择实例 ID，`session_host` 把有效意图交给 `Session`。 |
| 模拟 → UI | 宿主通过[当前会话的通道](concurrency.md#会话代际与发布)返回已提交的阶段、时钟、纪事窗口与可用操作。UI 根据 ID 更新视图。 |
| 模拟 ↔ Luau | `Session` 通过规则接口输入事件与只读字段，获取待验证的命令。 |
| 存读档 | UI 发起请求，宿主调用 `storage` 保存或加载 DTO。恢复成功才切换会话。 |

`historia-bevy::ui` 通过 `session_host` 走同一入口。`storage` 模块使用 Rust 与 SQLite API。宿主测试可直接提交动作和时间样本，无窗口剧本试跑直接驱动核心和脚本适配器。[分层和依赖方向](layering.md)
