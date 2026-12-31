# 往事录

《往事录》（`aoidos-historia`）是一款人物经历模拟器。你在剧本中扮演一个人，选择何时介入事件、何时旁观，最后沿时间线回看自己的决定和结局。官方剧本和玩家模组共用同一套加载规则。

## 从源码开始

按[主机前置与工具供给](ai-docs/standards/dependencies.md#工具供给与主机前置)设置项目缓存。以下命令都在仓库根目录运行。

| 想做什么 | 命令 |
| --- | --- |
| 打开剧本列表 | `cargo run --locked` |
| 直接进入[《土伦，1793》](ai-docs/architecture/product/napoleon/napoleon-toulon.md) | `cargo run --locked -- --scenario scenarios/napoleon` |
| 启用[模组工坊](ai-docs/architecture/scenarios/workshop.md) | `cargo run --locked --features workshop` |
| 单独体验[第一人称灰盒](ai-docs/architecture/application/graybox.md) | `cargo run --locked --features graybox --bin aoidos-graybox` |

《土伦，1793》是拿破仑剧本的首个正式场景，目前通过叙事选项决定是否到场。列表中的《渡口茶棚》和《小镇来信》是[验证场景](ai-docs/architecture/product/demo.md)。游玩时可以[调速、暂停或跳到下一个节点](ai-docs/architecture/simulation/time-controls.md)，也可以切换语言、[保存和续玩](ai-docs/architecture/storage/lifecycle.md)。默认语言、存档位置和搜索目录见[桌面用户配置](ai-docs/architecture/application/configuration.md)。

## 安装与创作模组

将完整的剧本包放进[本机模组目录](ai-docs/architecture/scenarios/source-layout.md)，或用 `cargo run --locked -- --scenario <包目录>` 直接打开。省略 `--scene` 时使用包的 `default_scene`。在工坊里可以新建剧本或从官方模板开始，试玩时打开调试控制台查看事件和回滚诊断。

用 `cargo scenario check <包目录>` 校验整个包。下面的命令在无窗口环境中复验《小镇来信》的送信路线，并检查结局。

```sh
cargo scenario run scenarios/verification --scene letter --seed 0 --choice deliver --expect-ending ending.ferry
```

## 开发与交付

| 入口 | 内容 |
| --- | --- |
| [架构设计](ai-docs/architecture/README.md) | 会话与界面、剧本协议、存档和国际化 |
| [工程规范](ai-docs/standards/README.md) | 依赖、[Cargo 命令](ai-docs/standards/toolchain.md#cargo-入口)、[本地桌面测试](ai-docs/standards/testing.md#本地桌面流程)和 CI |
| [性能基准](ai-docs/benchmark/README.md) | 模拟耗时、线程往返、编译与 CI 缓存的复测方法和数据 |
| [任务索引](ai-docs/task-index.md) | 实施顺序、验收证据与剩余项 |
| [仓库协作指南](AGENTS.md) | 文档归属、变更与评审约定 |
| [桌面便携包](ai-docs/standards/desktop-packaging.md) | 打包、离线复核和手动演练 |
| [Apache License 2.0](LICENSE) | 仓库许可证 |

分发桌面应用时，将官方 `scenarios/` 目录放在可执行文件旁。可用 `--licenses` 查看内置 Noto Sans SC 和 TC 的许可证。
