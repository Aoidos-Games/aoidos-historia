# game-TBD 旧设计对照

参考版本为本地 `game-TBD` 的 `6561242685ec`。源仓库的运行时代码基于 Bevy 0.18 和 Lua 5.5。

| 原文件 | 保留的设计及适配方式 |
| --- | --- |
| `docs/mod-system.md`、`docs/lua-api.md`、`game/config.toml` | 参考清单、入口、定时事件与选择影响后续故事的思路。引擎通过结构化事件和命令与 Luau 交互，具体历史背景归剧本。 |
| `engine/src/lua_api/runtime.rs`、`engine/src/plugins/lua_command_plugin.rs` | 参考脚本和宿主通过命令队列交互。旧代码的帧驱动同步 `recv`、实体位置镜像与 rkyv 通信随旧体系保留，往事录从离散事件开始。 |
| `engine/src/plugins/hot_reload_plugin.rs`、`engine/src/asset_manager.rs` | 参考变更诊断和清单验证。适配为先验证整包、后发布的新加载流程，失败保留可用内容。 |
| `docs/engine-design.md` 的存档和 `PLAN.md` 的存档条目 | 原案规划 SQLite 主存档和 Fjall 事件日志，当时存档仍未实现。新项目采用一个 SQLite 槽位保存事务快照与时间线，复用思路无需迁移数据与数据库。 |
| `xmake.lua`、`engine/tests/`、`.github/workflows/` | 参考触发构建、样例和检查的职责。代码验证以 Cargo workspace 和 Caret 式 Rust runner 为入口。 |

模型、贴图、旧场景、物理与角色控制留在原项目。新 Demo 使用原创剧本和占位图形。选取代码前逐文件核对来源与许可证，实际决定和验证统一记录在[选择性移植与优化任务](../task/002-game-tbd-migration.md)。
