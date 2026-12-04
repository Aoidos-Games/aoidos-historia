# 任务索引

按编号实施，开始任务前完成其依赖。新增任务按[模板](task/_template.md)登记。

| 编号 | 任务 | 状态 | 依赖 | 交付 |
| --- | --- | --- | --- | --- |
| 001 | [Caret Rust 脚本层](task/001-caret-rust-toolchain.md) | 已完成 | 无 | 项目内工具供给、质量入口、Ubuntu CI 和三平台 Nightly |
| 002 | [game-TBD 选择性移植与优化](task/002-game-tbd-migration.md) | 三平台通过编译和自动测试，macOS 与 Linux 通过窗口冒烟，Windows 待测 | 001 | 可复用的剧本加载与脚本边界，以及按新分层组织的最小桌面骨架 |
| 003 | [离散模拟、Luau 剧本和双语 Demo](task/003-simulation-and-scenarios.md) | 规划 | 002 | 可游玩的《小镇来信》，以第二个包验证扩展能力 |
| 004 | [SQLite 存档与续玩](task/004-save-and-resume.md) | 规划 | 003 | 手动存读档、时间线与恢复验证 |
| 005 | [模组工坊与内置素材](task/005-mod-workshop.md) | 三平台通过编译和自动测试，macOS 通过窗口交互验证 | 002 | 同一编辑器打开官方剧本与模组，内置素材，生成 Luau、发布和试玩 |
| 006 | [CI 门禁与平台验证](task/006-ci-checks-and-nightly.md) | 已完成基础验证（演进至 009） | 001 | 稳定合并检查、纯文档分流、三平台每日检查与冷启动 |
| 007 | [开放议题修复与验证](task/007-open-issues.md) | 已完成并合入主分支（PR #11） | 002、005、006 | 首屏标题、语言回退、工坊发布、依赖审计、桌面冒烟与 Luau 契约 |
| 008 | [语言分支与繁体中文](task/008-locale-routing.md) | 已完成并合入主分支（PR #11） | 002、007 | 共享地区路由、繁体桌面文案和内置剧本词表 |
| 009 | [分域 CI 拆分与共享路径选择器](task/009-ci-split-and-selectors.md) | 已合入主分支（PR #13）并通过首次 main CI，待观察 Nightly 与冷启动 | 006、007 | `xtask test-plan` / `test-scope` / `verify-changed`，分域并行的 CI/Nightly/冷启动工作流 |
| 010 | [全仓文档契约同步与规范收口](task/010-docs-contract-sync.md) | 已完成 | 002、006、009 | 统一架构规划与实现口径、测试覆盖率口径、评审规约、Luau 目录说明与任务追踪 |
