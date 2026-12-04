# 分级依赖规范

依赖从使用者指向提供者。每条 workspace 依赖边必须指向**严格更低**的等级，并出现在本页允许清单里。同级、反向和自依赖一律拒绝。沿路径等级严格下降，因此 workspace 依赖图构成有向无环图。模块职责见[架构分层](../architecture/foundation/layering.md)。

## Workspace 分级

| 等级 | 成员 | 允许直接依赖的 workspace 成员 | 外部能力边界 |
| --- | --- | --- | --- |
| L1 模拟领域 | `historia-core` | 无 | 模拟用标准库，可选 `serde` 用于快照 DTO 编解码。输入、模拟、领域状态机和命令协议均可无窗口运行。 |
| L2 剧本适配 | `historia-luau` | `historia-core` | TOML、包内容校验、Luau VM、规则解码。引擎、渲染、桌面和 SQLite 留在上层。 |
| L3 桌面组合 | `historia-bevy` | `historia-core`、`historia-luau` | Bevy UI 与输入、宿主装配、模组工坊和 SQLite 存档适配器。 |
| L4 工程工具 | `xtask` | `historia-luau`，限复用包检查与脚本 API 工具 | 允许进程与工具供给、Cargo 元数据和质量验证。运行时 crate 无指向工具层的边。 |

```mermaid
flowchart TD
    Bevy["L3 historia-bevy"] --> Core["L1 historia-core"]
    Bevy --> Luau["L2 historia-luau"]
    Luau --> Core
    Tool["L4 xtask"] --> Luau
```

## 模块内边界

- **`historia-core`**：`session::schedule` 与 `session` 持有领域私有运行时类型，不反向依赖 `session::checkpoint` 的持久化 DTO；`checkpoint` 单向依赖运行时模块并做显式转换。声明引用与事实赋值校验收敛在 `model::DeclarationView`。
- **`historia-luau`**：根部导出 `Scene`/`Prefab`/`Placement` 与不透明错误包装（不泄漏 `mlua` 或 `toml` 第三方错误类型）。`scene` 纯粹承载场景网格模型；包加载通过单一 `PackageLayout` 统一受管文件清单，脚本宿主接收已校验源码与领域数据；`workshop` 子模块（`template`/`serializer`/`staging`/`source`）单向依赖 `package`、`scene` 与 `script`，生产代码禁止引用 `fixtures/` 测试夹具。
- **`historia-bevy`**：`ui` 只通过宿主接口提交动作、观察视图，与 `workshop` 共同向下依赖纯 UI 叶模块 `theme`、`scene_view`（无 `ui -> workshop` 横向边）。`navigation` 保持纯页面导航与路径打开请求（不依赖 `Scenario`）；跨页面状态交接收敛于 `handoff` 的单向窄资源；`session_host` 持有会话并驱动界面投影；`storage` 由宿主调用，接口保持无 Bevy、无 Luau。
- **`xtask`**：`metadata` 统一封装 `cargo metadata` 调用与纯 JSON 解析（供 `layering`、`diagnostics`、`test_scope` 复用），`test_scope` 负责变更路径发现与测试范围规划（供 `checks` 调用），二者均不反向依赖上层编排；质量检查执行与覆盖率/诊断编排留在 `checks` 与 `diagnostics`。
- **依赖倒置与测试**：低层需要高层提供的能力时，由低层定义最小接口，高层实现并由组合根注入。集成测试注册在负责该契约的 crate，测试桩、真实 VM 与 SQLite 适配器无需反向引入运行时层。

## 新增依赖与持续检查

1. 先定位调用者和拥有行为的层。只改变源码组织时在现有 crate 内拆模块。存在独立消费者、不同生命周期、编译资源或真实隔离需求时再考虑新 crate。
2. 新增边经历[依赖准入](dependencies.md)。同一变更同步 Cargo 声明、本页允许边和 lint 规则。新增的低向边也必须显式登记。分层规则覆盖普通、构建、开发、目标特定和可选依赖，将它们视为同一张有向图检查，避免 feature 或平台把反向依赖藏进另一条路径。
3. `cargo lint --check` 用 `cargo metadata --locked --no-deps --format-version 1` 获取声明边，按 workspace 包路径和真实包名解析重命名依赖。无路径的同名依赖还用全 feature 的 Cargo 解析图核对实际包 ID，覆盖 `[patch]` 将依赖重定向到成员的情况。逐边检查等级和允许边，未知成员或违规边报告源 crate、目标 crate、等级及依赖种类。人工评审核对同一 crate 的模块边界、同级循环依赖和第三方类型泄漏。
