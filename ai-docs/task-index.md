# 任务索引

按编号实施，开始任务前完成其依赖。新增任务按[模板](task/_template.md)登记。

| 编号 | 任务 | 状态 | 依赖 | 交付 |
| --- | --- | --- | --- | --- |
| 001 | [Caret Rust 脚本层](task/001-caret-rust-toolchain.md) | 进行中，待托管 CI | 无 | 项目内工具供给、质量入口、三平台 CI 和 Nightly 诊断 |
| 002 | [game-TBD 选择性移植与优化](task/002-game-tbd-migration.md) | 规划 | 001 | 可复用的剧本加载与脚本边界，以及按新分层组织的最小桌面骨架 |
| 003 | [离散模拟、Luau 剧本和双语 Demo](task/003-simulation-and-scenarios.md) | 规划 | 002 | 可游玩的《小镇来信》，以第二个包验证扩展能力 |
| 004 | [SQLite 存档与续玩](task/004-save-and-resume.md) | 规划 | 003 | 手动存读档、时间线与恢复验证 |
