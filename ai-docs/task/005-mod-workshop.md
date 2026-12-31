# 005 — 模组工坊与内置素材

- 状态：implemented
- 依赖：[002 — game-TBD 选择性移植与优化](002-game-tbd-migration.md)

## 目标与范围

把场景摆放与剧本作者工具接入当前宿主，让玩家在原生窗口里创建、摆放、发布和试玩模组。交付可直接游玩的双语官方模板和基本素材。官方与玩家目录经同一加载器校验，运行时执行发布目录中的实际 Luau。

## 设计与实施

- [产品愿景](../architecture/product/requirements.md)记录官方内容、创作和探索体验的演进方向。
- [工坊契约](../architecture/scenarios/workshop.md)记录生成入口、模板兼容、素材 ID、版本发布和预览返回。
- [包格式](../architecture/scenarios/package-format.md)记录场景及编辑兼容标记。

## 验收与验证

- [x] 工坊可新建草稿、从官方剧本另存以及重开模组。手写包提供标题和布局编辑，保留 Luau 和世界数据。场景可从两套布局起步，摆放、擦除或撤销内置物件。
- [x] 发布包含可执行的 Luau、世界数据、词表和布局。无效草稿、越界素材和重复发布报错，已有版本可继续使用。暂存目录不进入发现结果。
- [x] 正常会话验证两个选项和结局。预览返回保留原草稿，菜单重开重新读取文件，失败显示诊断。
- [x] `cargo quality`、`cargo luau-coverage`、`cargo ub-check`、`cargo sanitize` 与本机桌面验证已执行。

| 检查 | 实际结果 |
| --- | --- |
| macOS ARM64 `cargo quality` | 格式、Clippy、分层、Luau 静态检查及 72 项 Rust 测试通过。 |
| `cargo luau-coverage` | 门槛 85%。《晨市来客》6/6，《渡口茶棚》13/13，工具链夹具 3/3。 |
| `cargo ub-check` | Miri 通过 24 项核心与工具层测试。 |
| `cargo sanitize` | AddressSanitizer 通过核心、Luau 适配层与工具层的 56 项测试。 |
| macOS 桌面 | 默认窗口显示工坊表单、素材和固定操作栏。通过窗口发布 `my-story`，用 `cargo scenario check` 校验后以原生窗口运行到开场。官方《晨市来客》也通过原生冒烟。预览返回、布局撤销与已保存草稿失效由宿主和编辑器测试覆盖。 |
| Linux x64 与 Windows x64 | Ubuntu [全量质量检查](https://github.com/Aoidos-Games/aoidos-historia/actions/runs/47133106678)和 Windows [每日检查的工作区测试](https://github.com/Aoidos-Games/aoidos-historia/actions/runs/47133187872)通过，覆盖桌面和工坊的自动化测试。 |

## 评审与剩余项

独立分领域检查验证了发布身份冲突、缓存失效和平台路径，独立 `brooks-review` 复核了窗口滚动、手写包标题、菜单重开与预览返回、已有多行标题和同卷暂存。发现均已修复并复查。工坊的文件锁串行化编辑器发布。外部工具若在检查和重命名之间专门建立同名空目录，POSIX 上该空目录仍可能被替换，已有内容的包不会被覆盖。

素材首版为 2D 程序生成物件。后续扩充场景能力遵循 [工坊与素材库](../architecture/scenarios/workshop.md)的稳定素材 ID。[任务 038](038-local-desktop-flows.md)验证本地工坊按钮和跨页交接。Linux 和 Windows 的工坊原生窗口交互待验证。
