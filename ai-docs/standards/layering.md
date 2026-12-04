# 分级依赖规范

依赖从使用者指向提供者。每条 workspace 依赖边必须指向**严格更低**的等级，并出现在本页允许清单里。同级、反向和自依赖一律拒绝。沿路径等级严格下降，因此 workspace 依赖图构成有向无环图。模块职责见[架构分层](../architecture/foundation/layering.md)。

## Workspace 分级

| 等级 | 成员 | 允许直接依赖的 workspace 成员 | 外部能力边界 |
| --- | --- | --- | --- |
| L1 模拟领域 | `historia-core` | 无 | 首版用标准库。输入、模拟、领域状态机和命令协议均可无窗口运行。 |
| L2 剧本适配 | `historia-luau` | `historia-core` | TOML、包内容校验、Luau VM、规则解码。引擎、渲染、桌面和 SQLite 留在上层。 |
| L3 桌面组合 | `historia-bevy` | `historia-core`、`historia-luau` | Bevy UI 与输入、宿主装配、模组工坊，以及规划中的用户设置与 SQLite 存档适配器（`task 004`）。 |
| L4 工程工具 | `xtask` | `historia-luau`，限复用包检查与脚本 API 工具 | 允许进程与工具供给、Cargo 元数据和质量验证。运行时 crate 无指向工具层的边。 |

```mermaid
flowchart TD
    Bevy["L3 historia-bevy"] --> Core["L1 historia-core"]
    Bevy --> Luau["L2 historia-luau"]
    Luau --> Core
    Tool["L4 xtask"] --> Luau
```

## 模块内边界

- `historia-bevy::ui` 只通过宿主接口提交动作、观察视图和诊断。`session_host` 持有会话、装配 `historia-luau` 并驱动界面投影；规划中的 `storage` 模块（`task 004`）接入后由宿主调用，使用领域快照 DTO 和 SQLite 且接口保持无 Bevy、无 Luau。
- `historia-luau` 的包加载先做 I/O 和结构校验，脚本宿主接收已经校验的代码和领域数据。Luau 值、VM 句柄和文件布局细节留在适配层。
- 低层需要高层提供的能力时，由低层定义最小接口，高层实现并由组合根注入。例如 `historia-core` 定义规则接口，L2 实现，L3 装配。核心可以通过标准库测试桩独立验证。UI、数据库和脚本类型从边界各自转换，公共接口用领域 ID、稳定数据和结构化结果。
- 集成测试注册在负责该契约的 crate。测试桩、真实 VM 与 SQLite 适配器无需反向引入运行时层。需要跨层装配的行为覆盖放到拥有对应依赖的入口。

## 新增依赖与持续检查

1. 先定位调用者和拥有行为的层。只改变源码组织时在现有 crate 内拆模块。存在独立消费者、不同生命周期、编译资源或真实隔离需求时再考虑新 crate。
2. 新增边经历[依赖准入](dependencies.md)。同一变更同步 Cargo 声明、本页允许边和 lint 规则。新增的低向边也必须显式登记。分层规则覆盖普通、构建、开发、目标特定和可选依赖，将它们视为同一张有向图检查，避免 feature 或平台把反向依赖藏进另一条路径。
3. `cargo lint --check` 用 `cargo metadata --locked --no-deps --format-version 1` 获取声明边，按 workspace 包路径和真实包名解析重命名依赖。无路径的同名依赖还用全 feature 的 Cargo 解析图核对实际包 ID，覆盖 `[patch]` 将依赖重定向到成员的情况。逐边检查等级和允许边，未知成员或违规边报告源 crate、目标 crate、等级及依赖种类。用样例证明合法下行边通过，同级边、隐藏在开发或可选配置里的反向边及多节点环被拒绝。人工评审核对同一 crate 的模块边界和第三方类型泄漏。
