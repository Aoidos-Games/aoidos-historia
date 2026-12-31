# 分级依赖规范

依赖从使用者指向提供者。每条 workspace 依赖边必须指向**严格更低**的等级，并出现在本页允许清单里。同级、反向和自依赖一律拒绝。沿路径等级严格下降，因此 workspace 依赖图构成有向无环图。模块职责见[架构分层](../architecture/foundation/layering.md)。

## Workspace 分级

| 等级 | 成员 | 允许直接依赖的 workspace 成员 | 外部能力边界 |
| --- | --- | --- | --- |
| L1 模拟领域 | `historia-core` | 无 | 模拟用标准库，可选 `serde` 用于快照 DTO 编解码。输入、模拟、领域状态机和命令协议均可无窗口运行。 |
| L2 剧本适配 | `historia-luau` | `historia-core` | TOML、包内容校验、Luau VM、规则解码，消费 `aoidos-kit` 的 `aoidos-platform`。引擎、渲染、桌面和 SQLite 留在上层。 |
| L3 创作工具 | `historia-workshop` | `historia-core`、`historia-luau` | 无窗口模板生成、草稿管理、来源校验和发布，消费 `aoidos-platform`。 |
| L4 桌面组合 | `historia-bevy` | `historia-core`、`historia-luau`，可选普通依赖 `historia-workshop` | Bevy UI 与输入、宿主装配和 SQLite 存档适配器，消费 `aoidos-platform`，按 `graybox` feature 消费 `aoidos-kit` 的 `aoidos-foundation`。 |
| L5 工程工具 | `xtask` | `historia-luau` 用于包校验、脚本工具与基准，`historia-core` 用于模拟规模基准 | 进程与工具供给、Cargo 元数据和质量验证，消费 `aoidos-platform`、`yuki-platform`、`yuki-xtask` 与 `yuki-perf`。 |

```mermaid
flowchart TD
    Bevy["L4 historia-bevy"] --> Core["L1 historia-core"]
    Bevy --> Luau["L2 historia-luau"]
    Bevy -. workshop .-> Workshop["L3 historia-workshop"]
    Workshop --> Core
    Workshop --> Luau
    Luau --> Core
    Tool["L5 xtask"] --> Luau
    Tool --> Core
```

L2、L3 和 L4 可以在开发依赖中直接引入 `yuki-platform`，统一使用 [Staging 暂存目录](testing.md#目录与隔离)。`historia-core` 禁止直接依赖 `yuki-platform`，所有 `historia-*` 成员禁止直接依赖 `yuki-xtask` 或 `yuki-perf`。

## 模块内边界

- **`historia-core`**：`session::schedule` 与 `session` 持有领域私有运行时类型，不反向依赖 `session::checkpoint` 的持久化 DTO；`checkpoint` 单向依赖运行时模块并做显式转换。声明引用与事实赋值校验收敛在 `model::DeclarationView`。
- **`historia-luau`**：根部导出 `Scene`、`Prefab`、`Placement` 与不透明错误包装。`scene` 承载场景网格模型。包加载通过 `PackageLayout` 统一受管文件清单，`package::files` 负责受限读取和内容摘要。`bytecode` 持有可复用的编译产物，`script` 为每次装配创建独立的 VM。
- **`historia-workshop`**：模板、序列化、暂存和来源检查只消费公开的包、场景与脚本 API。生产模板与兼容脚本存为正式资源，历史包夹具用于测试。
- **`historia-bevy`**：`ui` 通过宿主接口提交动作、观察视图，与 `workshop` 共享 `theme`、`scene_view`。跨页面交接使用单向窄资源。宿主 API、导航数据和存档接口使用纯 Rust 类型，Bevy 系统负责采样时间、映射页面转移和同步 ECS。
- **`xtask`**：`metadata` 统一封装 `cargo metadata` 调用与纯 JSON 解析（供 `layering`、`diagnostics`、`test_scope` 复用），`test_scope` 负责变更路径发现与测试范围规划（供 `checks` 调用），二者均不反向依赖上层编排；质量检查执行与覆盖率/诊断编排留在 `checks` 与 `diagnostics`。
- **依赖倒置与测试**：低层需要高层提供的能力时，由低层定义最小接口，高层实现并由组合根注入。集成测试注册在负责该契约的 crate，测试桩、真实 VM 与 SQLite 适配器无需反向引入运行时层。

## 新增依赖与持续检查

1. 先定位调用者和拥有行为的层。只改变源码组织时在现有 crate 内拆模块。独立消费者、不同生命周期或编译和链接隔离需求可触发新 crate。按[可复用引擎路线](../architecture/foundation/layering.md#可复用引擎路线)使用 `aoidos-*` 和 `historia-*` 命名。新 `aoidos-*` crate 自带 `version`、`edition`、`license` 与 `description`，lint 可由独立的引擎工作区承载。
2. 新增边经历[依赖准入](dependencies.md)。同一变更同步 Cargo 声明、本页允许边和 lint 规则。普通、构建、开发、目标特定和可选依赖均检查。只有显式登记的 Bevy 适配成员可以直接依赖 `bevy` 或 `bevy_*`。所有 `aoidos-*` 成员均禁止直接依赖真实包名为 `historia-*` 的 crate。
3. `cargo lint layering --check` 由 `cargo lint --check` 和 `cargo quality` 复用。检查从一次 `cargo metadata --locked --all-features --format-version 1` 读取成员声明边和解析图，按真实包名应用命名规则。工作区边按包路径检查。无路径的同名依赖用解析图核对包 ID，覆盖 `[patch]` 重定向。两组[共享依赖](dependencies.md#版本基线与引入顺序)按包名检查所有来源。组内所有包必须存在且指向同一上游的同一 Git 来源。额外的提交、其他仓库、注册表和本地路径均会被拒绝。默认游戏的普通与构建依赖图排除工坊、灰盒空间基础、PBR、`yuki-xtask` 和 `yuki-perf`。新增成员和允许边均显式登记。人工评审核对同一 crate 的模块边界、同级循环依赖和第三方类型泄漏。
