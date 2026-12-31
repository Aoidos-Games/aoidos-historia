# 分层和依赖方向

## 当前工作区

| 工作区 crate | 职责 | 对外边界 |
| --- | --- | --- |
| `historia-core` | 人物状态、时钟、事件队列、选择、结局、模拟规则及领域记录类型 | 会话入口、规则接口、领域事件和命令 |
| `historia-luau` | 剧本清单、初始数据和本地化内容的加载与校验，语言路由与 Luau 宿主解码 | 剧本装载、包校验和规则实现 |
| `historia-workshop` | 模板生成、草稿编辑、来源校验与暂存发布 | 独立创作工具 API |
| `historia-bevy` | Bevy 应用与界面、会话宿主装配、本地目录适配、界面本地化及存档适配器 | 游戏桌面入口，按构建 feature 提供工坊和独立灰盒 |
| `xtask` | 聚合质量检查、校验剧本、测量会话推进 | 可独立运行的开发命令 |

根 [Cargo.toml](../../../Cargo.toml) 按提交锁定两组基础库。`Aoidos-Games/aoidos-kit` 提供跨平台适配 `aoidos-platform` 和世界空间数学 `aoidos-foundation`。`xtask` 使用 `Yuki-Nagori/yuki-kit` 的 `yuki-platform` 和 `yuki-xtask` 调度工程任务并供给工具。规模基准使用 `yuki-perf`，直接组合 `historia-core` 的意图和检查点与 `historia-luau` 的 VM。剧本、工坊和桌面层的测试从 `yuki-platform` 复用暂存目录，产品代码仍通过 `aoidos-platform` 访问平台能力。

`historia-core` 定义规则求值接口，由 `historia-luau` 实现。Bevy 插件把输入转为领域意图，并把已提交的状态投影到界面。存档通过 Rust DTO 读写，SQLite 细节放在 `historia-bevy` 的 `storage` 模块内。

### 模块边界

| 层 | 首批模块与接口 | 验证边界 |
| --- | --- | --- |
| Core | `session` 执行意图，`schedule` 维护离散事件，规则接口接收领域事件并返回领域命令。`Session` 是运行时权威状态。 | 直接用 Rust 假规则驱动模拟，比较状态、事件顺序和时间线。 |
| Scenario | `package` 把文件校验成剧本定义，`scene` 表达场景网格，`script` 把 Luau 返回值解码成领域命令，`locale` 处理语言标签与回退，`verification` 提供无窗口试跑和覆盖率。 | 对同一测试包执行目录加载、校验和真实 Luau 回调。 |
| Workshop | 工坊通过公开的包 API 校验草稿和来源，管理模板、序列化与发布。桌面仅在启用工坊时装配创作界面。 | 工坊独立验证发布、来源变更与旧模板兼容。试玩复用正式会话。 |
| App | `session_host` 可直接装配剧本与会话，管理目录、时钟和存档流程。Bevy 适配系统接收输入和窗口时钟，将宿主的页面转移同步到 ECS。界面绘制消费宿主投影，SQLite 读写版本化 DTO。 | 宿主可由无窗口测试直接驱动，桌面冒烟覆盖原生窗口。 |

应用间协调放在组合根。各 API 写清数据所有权、输入输出、错误与有效期。允许的直接依赖与 lint 规则见[分级依赖规范](../../standards/layering.md)。

## 可复用引擎路线

《往事录》的长期方向是 3A 第一人称体验。呈现可继续使用 Bevy，自有工具负责创作工作流。按能力的实际消费者和变更原因演进，模拟、规则、脚本与游戏宿主通过纯 Rust API 交换意图和数据。Bevy 适配负责 ECS、输入和呈现，可随引擎替换。

`aoidos-*` 用于可复用的引擎或框架，`historia-*` 用于《往事录》的规则、叙事与装配。下面是候选依赖方向。候选名称、拆分粒度和允许的实际依赖边以新增 crate 时的契约为准。

```mermaid
flowchart TD
    App["historia-app · 薄装配"] --> Game["historia-* · 规则和叙事"]
    App --> Adapter["aoidos-bevy-* · 桥接、UI、输入"]
    Adapter --> Sim["aoidos-sim · 时钟、排程、RNG、命令"]
    Game --> Script["aoidos-script · Luau 沙箱和宿主接口"]
    Game --> Sim
    Script --> Sim
    Sim --> Foundation["aoidos-foundation · 数学、ID、诊断"]
    Adapter --> Foundation
    Authoring["独立工具 · 工程命令、编辑发布"] --> Script
    Authoring -.-> Foundation
    App -.-> Optional["按需求引入 · 3D 呈现、音频、物理适配"]
    Optional -.-> Foundation
```

先在现有 crate 内收敛 API。出现第二个消费者、独立生命周期或需要编译和链接隔离时，再将成熟边界升为 crate。工坊已有链接隔离需求，灰盒需要独立于 Bevy 的空间约定与数学接口。游戏规则与叙事是否拆成两包、Bevy 桥接与 UI 是否分包，以及存档能力归属，随实际调用者决定。独立灰盒提供第一批 PBR 验证。音频和物理适配由产品需求触发。[坐标系与单位](coordinates.md)

### 独立仓库备忘

- 可复用 crate 通过公开 Rust API 集成，清单自带版本、edition、许可证和描述，lint 由 crate 或未来引擎工作区维护。发布前填写目标仓库与文档等元数据。独立前使用仓库内路径依赖。独立后的 git、registry 与版本节奏待定。[新增依赖与持续检查](../../standards/layering.md#新增依赖与持续检查)
- 当前仓库采用 SHA-256。拆仓时在镜像上验证提交、分支与标签迁移。新本地仓库用 `git init --object-format=sha256`，新 GitHub 仓库在创建时选择 SHA-256。[GitHub SHA-256 支持](https://github.blog/changelog/2026-12-03-sha-256-git-repositories-are-now-in-public-preview/)
- `git filter-repo` 的 SHA-256 迁移尚无本仓库实测结论。优先在镜像验证该工具。若未通过，再验证由 Git 的 `fast-export` 与 `fast-import` 加路径过滤构成的迁移流程。对候选结果核对对象格式、`git fsck`、必要引用和历史路径，并从独立 checkout 构建引擎与游戏。[上游议题](https://github.com/newren/git-filter-repo/issues/559) · [上游草稿](https://github.com/newren/git-filter-repo/pull/736)
