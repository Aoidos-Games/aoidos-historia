# 任务索引

按编号实施，开始任务前完成其依赖。新增任务按[模板](task/_template.md)登记。

| 编号 | 任务 | 状态 | 依赖 | 交付 |
| --- | --- | --- | --- | --- |
| 001 | [Caret Rust 脚本层](task/001-caret-rust-toolchain.md) | 已完成 | 无 | 项目内工具供给、质量入口、Ubuntu CI 和三平台 Nightly |
| 002 | [game-TBD 选择性移植与优化](task/002-game-tbd-migration.md) | 本机已验证，待 Linux 和 Windows 实编译 | 001 | 可复用的剧本加载与脚本边界，以及按新分层组织的最小桌面骨架 |
| 003 | [离散模拟、Luau 剧本和双语 Demo](task/003-simulation-and-scenarios.md) | 规划 | 002 | 可游玩的《小镇来信》，以第二个包验证扩展能力 |
| 004 | [SQLite 存档与续玩](task/004-save-and-resume.md) | 规划 | 003 | 手动存读档、时间线与恢复验证 |
| 005 | [模组工坊与内置素材](task/005-mod-workshop.md) | 本机已验证，待 Linux 和 Windows 实编译 | 002 | 同一编辑器打开官方剧本与模组，内置素材，生成 Luau、发布和试玩 |
| 006 | [CI 门禁与平台验证](task/006-ci-checks-and-nightly.md) | 进行中 | 001 | 稳定合并检查、纯文档分流、三平台每日检查与独立冷启动 |
