# 包格式

内置与用户剧本共享目录格式、加载器与校验流程。运行一次经历时激活一个剧本包，已安装的其他包可单独新开。首版以目录作为分发单位。

```text
town-letter/
├── scenario.toml
├── world.toml
├── main.luau
├── scene.toml
└── locales/
    ├── zh-Hans.toml
    └── en.toml
```

| 文件 | 内容 |
| --- | --- |
| `scenario.toml` | 稳定包 ID、内容版本、`schema_version`、`api_version`、默认语言、显示键和入口文件相对路径 |
| `world.toml` | 人物与初始事实、关系、事件定义、选项 ID、初始排程及其本地化引用 |
| `main.luau` | 规则入口函数。接受事件与只读上下文，返回有序命令数组 |
| `scene.toml` | 可选的场景布局。每个 `[[objects]]` 指定一个内置素材 `kind` 和整数坐标 `x`、`y` |
| `locales/` | 按[本地化契约](../i18n/message-catalogs.md)维护的剧本词条 |

`scenario.toml` 使用 `id`、`version`、`schema_version`、`api_version`、`default_locale`、`title_key` 和 `entry`。`world.toml` 使用 `protagonist` 与 `people` 声明人物，`events` 声明事件 ID，`[facts]` 记录初始值，`[relationships]` 记录主角对人物的初始关系，`[choices]` 把选择 ID 映射到可用选项，`[[schedule]]` 按 `event` 和 `minute` 描述初始排程。词表文件使用 `[messages]` 表。默认词表必须包含标题的 `title_key`、每个选择的 `choice.<ID>` 和每个选项的 `option.<ID>`。

`schema_version` 版本化数据格式，`api_version` 版本化宿主与脚本的交互，内容版本识别作者发布。包 ID 和局部 ID 使用稳定 ASCII 标识。语言文件名与 `default_locale` 按[语言选择与回退](../i18n/language-resolution.md)规范化，并保留所有子标签。多个文件解析到同一语言时拒绝完整包加载。工坊重新发布包时保留现有词表文件路径。包路径相对包根，由宿主规范化并确认仍在包内，报告重复 ID、无效引用、不兼容版本和路径错误。安装集合中同一包 ID 可以有多个已发布版本，同一 ID 和版本出现多份时报告冲突并停止加载该版本。存档按[兼容性规则](../storage/lifecycle.md)恢复。

清单、世界数据、入口源码、布局和每份词表都必须是 UTF-8 文件，单个文件上限为 1 MiB。超出上限的诊断携带文件路径。

布局的素材 ID 为 `Building`、`Tree`、`Wall`、`Boat`。零起点坐标范围为 `0 ≤ x < 8` 和 `0 ≤ y < 6`，每格最多一个物件。无布局或空布局的包可以照常游玩。可选的 `editor_schema` 标记工坊故事模板版本。运行时兼容仍由 `schema_version` 与 `api_version` 决定。[工坊契约](workshop.md)

## 条件规则与随机池

读取 `schema_version = 1` 的包时，宿主接受 `api_version` `1` 与 `2`。原有命令适用于两个版本。`api_version = 2` 支持在 `world.toml` 声明条件规则和随机池，并通过 [脚本协议](script-api.md)中的 `DrawEvent` 命令请求抽取。

```toml
[[conditional]]
id = "neighbor-trust"
event = "neighbor_offer"
conditions = [{ kind = "relationship_at_least", person = "neighbor", minimum = 1 }]

[[random.ferry-news]]
event = "ferry_tip"
weight = 2
conditions = [{ kind = "fact_is", fact = "carried", value = true }]

[[random.ferry-news]]
weight = 1
```

条件数组内的所有条件都需满足。`fact_is` 接受 `fact` 和同类型的 `value`，`relationship_at_least` 接受 `person` 和整数 `minimum`，`minute_at_least` 接受非负整数 `minute`。无条件候选可省略 `conditions`。随机候选省略 `event` 时为带权空结果。检查顺序、入队时机、随机性与回滚见[事件触发与事件链](../simulation/event-triggers.md)。

候选 API v3 的锚点文件、引用校验和受管内容摘要见[历史锚点设计](../simulation/anchors.md#候选数据与生命周期)。
