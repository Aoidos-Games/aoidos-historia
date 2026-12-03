# 往事录

《往事录》（`aoidos-historia`）是一款人物经历模拟器。选择官方剧本或玩家模组，在其中扮演人物、推进时间、经历事件、作出选择，最后回看这段人生如何展开。官方剧本和模组使用同一套加载规则。

按[依赖供给规范](ai-docs/standards/dependencies.md#工具供给与主机前置)设置项目缓存后，从仓库根运行 `cargo run --locked`。剧本列表可游玩《渡口茶棚》和《晨市来客》。点击「模组工坊」新建，或从官方模板创作。编辑故事和布局后发布，工坊会自动生成 `main.luau`，并可用正式会话试玩。

玩家把完整模组目录放进[本机的模组目录](ai-docs/architecture/scenarios/source-layout.md)即可安装。命令行可用 `cargo run --locked -- --scenario <包目录>` 直接游玩，或用 `cargo scenario check <包目录>` 校验。分发桌面应用时，将官方 `scenarios/` 目录放在可执行文件旁。字体许可证可通过 `--licenses` 查看。[工坊与素材库](ai-docs/architecture/scenarios/workshop.md)

| 入口 | 内容 |
| --- | --- |
| [架构设计](ai-docs/architecture/README.md) | 模拟循环、剧本包、存档与国际化 |
| [工程规范](ai-docs/standards/README.md) | 依赖、Cargo、静态检查与 CI |
| [任务索引](ai-docs/task-index.md) | 实施顺序和各阶段验收标准 |
| [仓库协作指南](AGENTS.md) | 在仓库中工作时的文档入口和变更约定 |
| [Apache License 2.0](LICENSE) | 仓库许可证 |
