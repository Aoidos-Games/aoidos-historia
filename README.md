# 往事录

《往事录》（`aoidos-historia`）是一款人物经历模拟器。选择官方剧本或玩家模组，在其中扮演人物、推进时间、经历事件、作出选择，最后回看这段人生如何展开。官方剧本和模组使用同一套加载规则。

按[依赖供给规范](ai-docs/standards/dependencies.md#工具供给与主机前置)设置项目缓存后，从仓库根运行 `cargo run --locked`。正式内容是拿破仑剧本里的场景《土伦，1793》。验证剧本另有《渡口茶棚》和《小镇来信》两个场景，与正式场景出现在同一个列表里。[验证剧本](ai-docs/architecture/product/demo.md) · [拿破仑剧本](ai-docs/architecture/product/napoleon/napoleon-toulon.md)。游玩中可以调速、暂停、切换语言和保存槽位。

创作时运行 `cargo run --locked --features workshop`。点击「模组工坊」可新建剧本或从官方模板创作，试玩时可打开内置调试控制台查看事件和回滚诊断。

默认语言、存档位置与玩家剧本目录可按[桌面用户配置](ai-docs/architecture/application/configuration.md)设置。空间与剧情触发实验可用 `cargo run --locked --features graybox --bin aoidos-graybox` 启动。[第一人称灰盒](ai-docs/architecture/application/graybox.md)

玩家把完整模组目录放进[本机的模组目录](ai-docs/architecture/scenarios/source-layout.md)即可安装。命令行可用 `cargo run --locked -- --scenario <包目录>` 直接游玩，或用 `cargo scenario check <包目录>` 校验。作者可用 `cargo scenario run scenarios/verification --scene letter --seed 0 --choice deliver --expect-ending ending.ferry` 无窗口复验送信路线。省略 `--scene` 时打开该包的 `default_scene`。分发桌面应用时，将官方 `scenarios/` 目录放在可执行文件旁。内置 Noto Sans SC 和 TC 的许可证可通过 `--licenses` 查看。[工坊与素材库](ai-docs/architecture/scenarios/workshop.md)

| 入口 | 内容 |
| --- | --- |
| [架构设计](ai-docs/architecture/README.md) | 模拟循环、剧本包、存档与国际化 |
| [工程规范](ai-docs/standards/README.md) | 依赖、Cargo、静态检查与 CI |
| [任务索引](ai-docs/task-index.md) | 实施顺序和各阶段验收标准 |
| [仓库协作指南](AGENTS.md) | 在仓库中工作时的文档入口和变更约定 |
| [Apache License 2.0](LICENSE) | 仓库许可证 |
