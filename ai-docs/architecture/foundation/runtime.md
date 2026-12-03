# 宿主装配

应用是桌面组合根。它装配独立的领域会话、剧本适配器和存档适配器。工具端可以单独装配包校验器与脚本宿主。

```mermaid
flowchart LR
    Pack[剧本包] --> Loader[剧本校验]
    Loader -->|已校验剧本| Host[会话宿主]
    App[Bevy 界面] -->|玩家意图| Host
    Host -->|领域意图| Core[Rust 模拟]
    Core -->|事件和只读上下文| Script[Luau 规则接口]
    Script -->|候选命令| Core
    Core -->|已提交快照与时间线| Host
    Host -->|界面投影| App
    Host <-->|版本化数据| Save[SQLite 存档适配器]
```

加载成功后，应用投影会话快照。输入组件提交意图给宿主，宿主调用领域入口。会话 ID 或代际标识随后台工作携带，只有仍属于当前会话的结果可以发布。应用装配细节遵循[Bevy 规范](../../standards/bevy.md)。
