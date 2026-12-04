# game-TBD 旧设计对照

参考版本为 `game-TBD` 的 `6561242685ecd2e4f532c7587c773e0fadd81498`，本地克隆配置的远端为 `git@github.com:Yuki-Nagori/game-TBD.git`。源仓库的运行时代码基于 Bevy 0.18 和 Lua 5.5。

| 原文件 | 保留的设计及适配方式 |
| --- | --- |
| `docs/mod-system.md`、`docs/lua-api.md`、`game/config.toml` | 参考清单、入口、定时事件与选择影响后续故事的思路。引擎通过结构化事件和命令与 Luau 交互，具体历史背景归剧本。 |
| `engine/src/lua_api/runtime.rs`、`engine/src/plugins/lua_command_plugin.rs` | 参考脚本和宿主通过命令队列交互。旧代码的帧驱动同步 `recv`、实体位置镜像与 rkyv 通信随旧体系保留，往事录从离散事件开始。 |
| `engine/src/plugins/hot_reload_plugin.rs`、`engine/src/asset_manager.rs` | 参考变更诊断和清单验证。适配为先验证整包、后发布的新加载流程，失败保留可用内容。 |
| `docs/engine-design.md` 的存档和 `PLAN.md` 的存档条目 | 原案规划 SQLite 主存档和 Fjall 事件日志，当时存档仍未实现。新项目采用一个 SQLite 槽位保存事务快照与时间线，复用思路无需迁移数据与数据库。 |
| `xmake.lua`、`engine/tests/` | 参考本地构建、样例与测试夹具。代码验证以 Cargo workspace 和 Caret 式 Rust runner 为入口。 |
| `PLAN.md` 的蝴蝶效应与垂直切片、`docs/mod-api.md` 的历史事件干预 | 定时事件可介入或旁观，人物先前的行动改变后续和结局。旧项目将完整事件链和生平回顾列为规划。《往事录》用现有排程和事实表达这一玩法，在[事件触发与事件链](../task/011-event-triggers-and-chains.md)中纳入范例。 |
| `engine/src/plugins/debug_console_plugin.rs`、`docs/debug-console.md` | 旧项目已有日志筛选、实体查看和手动重载。把查看器的思路用到[工坊调试控制台](../task/012-workshop-debug-console.md)，查看剧本事件、命令和校验诊断。 |
| `game/config/scenes.lua`、`engine/src/plugins/{player_plugin,camera_plugin,scene_plugin}.rs` | 旧原型有第三人称移动、相机、碰撞和地点连接配置。场景切换系统只计算到连接点的距离。地点探索需要原型时可参考出入口表示和交互尺度，素材与运行时代码继续留在原仓库。 |

模型、贴图、旧场景、物理与角色控制留在原项目。新 Demo 使用原创剧本和占位图形。选取代码前逐文件核对来源与许可证，实际决定和验证统一记录在[选择性移植与优化任务](../task/002-game-tbd-migration.md)。

## 后续参考

| 原文件 | 可借鉴做法 |
| --- | --- |
| `PLAN.md` 的出身预设与生平回顾、`docs/mod-system.md` 的多结局 | 旧项目规划了不同出身和组合结局。可让两种出身共享同一个公共事件，初始关系与掌握的消息改变可选行动。结局可从已经记录的关键时刻回顾关系和去向。适合先用后续官方剧本验证，再判断是否需要通用的开局选择或回顾界面。 |
| `engine/tests/integration_test.rs`、`docs/testing-guide.md`、`docs/template-system.md` | 旧项目用夹具检验 Lua 与宿主的交互，另规划给创作者使用的模板和自动验证。可在《往事录》现有的覆盖率用例驱动之上提供[无窗口剧本试跑](../task/013-headless-scenario-runs.md)，让作者用固定种子和选择序列复现分支。 |
| `engine/benches/loading_bench.rs` | 旧项目用 Criterion 分别测运行时创建、入口脚本加载和配置读取。可沿用分阶段基准的方法，分别测整包校验、Luau 装配和密集事件链推进，按现有[性能验证约定](../standards/testing.md#按变更选择验证)记录同一夹具与构建配置的结果。 |
