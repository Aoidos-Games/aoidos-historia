# 包格式

内置与用户剧本共享目录格式、加载器与校验流程。运行一次经历时激活一个剧本包，已安装的其他包可单独新开。首版以目录作为分发单位。

```text
verification/
├── scenario.toml
└── scenes/
    ├── ferry/
    │   ├── world.toml
    │   ├── main.luau
    │   ├── scene.toml
    │   └── locales/
    │       ├── zh-Hans.toml
    │       └── en.toml
    └── letter/
        ├── world.toml
        ├── main.luau
        └── locales/
            └── zh-Hans.toml
```

每个包都要声明 `default_scene` 和至少一个 `[[scenes]]`。叙事文件放在 `scenes/<场景 ID>/`。包根不放 `world.toml` 或 `locales/`。一个包的 `api_version` 适用于其中每个场景。

| 文件 | 内容 |
| --- | --- |
| `scenario.toml` | 稳定包 ID、内容版本、`schema_version`、`api_version`、默认语言、包级显示键、`default_scene`，以及每个场景的 ID、显示键和入口 |
| `scenes/<id>/world.toml` | 该场景的人物与初始事实、关系、事件定义、选项 ID、初始排程及其本地化引用 |
| `scenes/<id>/*.luau` | 该场景的规则入口。接受事件与只读上下文，返回有序命令数组。路径必须留在 `scenes/<id>/` 内 |
| `scenes/<id>/anchors.toml` | 可选的历史锚点窗口、条件、结局和证据。由 API v3 加载 |
| `scenes/<id>/scene.toml` | 可选的 8×6 布局。每个 `[[objects]]` 指定一个内置素材 `kind` 和整数坐标 `x`、`y` |
| `scenes/<id>/locales/` | 按[本地化契约](../i18n/message-catalogs.md)维护的该场景词条 |

`scenario.toml` 使用 `id`、`version`、`schema_version`、`api_version`、`default_locale`、`title_key`、`default_scene` 和 `[[scenes]]`。每个场景声明 `id`、`title_key` 和 `entry`。包级 `title_key` 须是合法词条键；菜单标题使用各场景自己的 `title_key`。`world.toml` 使用 `protagonist` 与 `people` 声明人物，`events` 声明事件 ID，`[facts]` 记录初始值，`[relationships]` 记录主角对人物的初始关系，`[choices]` 把选择 ID 映射到可用选项，`[[schedule]]` 按 `event` 和 `minute` 描述初始排程。词表文件使用 `[messages]` 表。场景默认词表必须包含该场景标题的 `title_key`、每个选择的 `choice.<ID>` 和每个选项的 `option.<ID>`。

`schema_version` 标识包格式，当前只接受场景目录布局的版本 2。`api_version` 标识宿主与脚本的交互协议，`version` 标识作者发布的内容版本。后续变更见[下一次包与存档升级](version-plan.md)。

包 ID、场景 ID 和局部 ID 使用稳定 ASCII 标识。场景 ID 在包内唯一，`default_scene` 必须指向已声明的场景。未指定场景时加载 `default_scene`。语言文件名与 `default_locale` 按[语言选择与回退](../i18n/language-resolution.md)规范化，并保留所有子标签。多个文件解析到同一语言时拒绝该场景加载。工坊重新发布时保留场景目录内现有词表文件名。包路径相对包根，由宿主规范化并确认仍在包内，报告重复 ID、无效引用、不兼容版本和路径错误。安装集合中同一包 ID 可以有多个已发布版本。同一包 ID、版本和场景出现多份时，这些副本都从可选列表移除；同一包的其他场景仍可选择。内容摘要覆盖 `scenario.toml` 与本次加载场景的受管文件，因此同一包的两个场景摘要不同。存档按[兼容性规则](../storage/lifecycle.md)恢复。

清单、世界数据、入口源码、锚点、布局和每份词表都必须是 UTF-8 文件，单个文件上限为 1 MiB。超出上限的诊断携带文件路径。内容摘要按受管文件的原始 UTF-8 字节计算，不做换行规范化。仓库内的文本按 [LF 规则](../../standards/repository.md#仓库文件与产物)检出。外部剧本只改变行尾也会改变摘要。若要按规范化换行计算摘要，须随破坏性格式升级变更。

布局的素材 ID 为 `Building`、`Tree`、`Wall`、`Boat`。零起点坐标范围为 `0 ≤ x < 8` 和 `0 ≤ y < 6`，每格最多一个物件。无布局或空布局的场景可以照常游玩。可选的 `editor_schema` 标记工坊故事模板版本。运行时兼容仍由 `schema_version` 与 `api_version` 决定。[工坊契约](workshop.md)

## 旧包迁移

清单的 `schema_version` 低于宿主支持的版本时，命令行和桌面诊断会给出目标版本及本节的公开网址。更高版本的包应使用匹配的宿主。单独的 `api_version` 错误需要核对脚本协议。

从格式 1 迁移到格式 2 时，先复制原包，检查副本的 `scenario.toml`。旧包有两种布局。

- **已有场景目录**。清单已有 `default_scene` 和 `[[scenes]]`，入口在各自的 `scenes/<id>/` 下。保留所有场景 ID、声明、目录和原默认场景，只在副本中把 `schema_version` 改为 2，再做下方校验。
- **平铺目录**。入口由顶层 `entry` 指定。为原故事选择稳定的场景 ID，例如 `main`，把 `world.toml`、入口脚本、`locales/` 以及已有的锚点和布局文件移至 `scenes/<id>/`。在包根清单中设置 `schema_version = 2` 和 `default_scene = "main"`，移除原来的顶层 `entry`。添加 `[[scenes]]`，填写 `id = "main"`、场景标题的 `title_key` 和相对包根的 `entry = "scenes/main/main.luau"`。入口文件名与场景 ID 按实际替换。

两种布局都保留包级标题键、默认语言及与脚本匹配的 API 版本。在仓库根目录运行 `cargo scenario check <副本路径>` 校验所有场景，核对默认语言词表、入口和场景标题。可参考[验证包清单](../../../scenarios/verification/scenario.toml)。失败时保留原包，按诊断修正副本后重试。

迁移会改变内容摘要。请保留与旧存档匹配的包和程序，按[存档兼容规则](../storage/lifecycle.md#版本与显式恢复)处理旧档。

## 条件规则与随机池

读取 `schema_version = 2` 的包时，宿主接受 `api_version` `1`、`2`、`3`、`4`。API v2 起支持在 `world.toml` 声明条件规则和随机池，并通过[脚本协议](script-api.md)中的 `DrawEvent` 命令请求抽取。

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

API v3 增加 `fact_at_least`（`fact`、`minimum`）、`fact_at_most`（`fact`、`maximum`）、`relationship_at_most`（`person`、`maximum`）和 `minute_before`（`minute`）。两个事实阈值引用整数事实，`minute_before` 只在严格早于指定分钟时满足。

API v4 增加条件组合子 `any`（非空 `conditions` 数组，任一分支满足即为真）和 `not`（单个 `condition`，取逻辑非），最大嵌套深度为 16 层，可用于 `world.toml` 的条件规则、随机池以及 `anchors.toml` 的 `requires`；并在[脚本协议](script-api.md)中增加整数事实增减命令 `AdjustFact`。当前内置剧本尚未使用 API v4（`scenarios/napoleon` 为 `api_version = 3`，`scenarios/verification` 为 `api_version = 2`），现有覆盖来自单元测试和夹具。

## 历史锚点

API v3 读取场景目录中可选的 `anchors.toml`，并把原始文件字节计入该场景的内容摘要。API v1、v2 的内容摘要不受同名文件影响。

```toml
[[anchor]]
id = "ferry-permit"
title_key = "anchor.ferry-permit"
choice = "permit"
offer_event = "permit_offer"
window = { opens = 2, closes = 7, nominal = 4 }
requires = [{ kind = "fact_at_least", fact = "visits", minimum = 1 }]
on_expire = { outcome = "delegate" }
on_invalid = { policy = "system", outcome = "delegate" }
evidence = [{ fiction = true, note = "虚构的渡口许可证流程。" }]

[[anchor.outcomes]]
id = "approve"
option = "sign"
event = "permit_approved"

[[anchor.outcomes]]
id = "delegate"
event = "permit_delegated"
```

`choice`、`offer_event` 和结局的 `event` 引用 `world.toml`。选择的每个选项必须映射到一个结局。`on_expire` 和 `on_invalid` 的 `system` 策略引用结局 ID。`on_invalid = { policy = "end", key = "ending.unavailable" }` 可结束本章。`title_key` 和结束词条须位于默认词表。窗口用整数分钟，`opens < closes`，`nominal` 是位于窗口内的参考时刻。实际介入由 `offer_event` 的触发时间决定。省略 `requires` 表示始终满足前置条件。

包内每个锚点独占自己的选择、介入事件和结局回调，每条结局声明使用独立的回调事件 ID。宿主生成的 `anchor-<id>-open`、`anchor-<id>-close` 和 `anchor-<id>-state` 须与 `world.toml` 声明的 ID 区分。结局回调由锚点派发，世界初始排程、条件规则和随机池可以指向介入事件。

每个锚点至少提供一项证据。历史条目包含 `claim`、`source` 和 `status`。核对一致用 `verified`，核对后仍有异说用 `disputed` 并在 `note` 中交代分歧。虚构条目用 `fiction = true` 和 `note` 说明。加载器接受草稿的 `pending` 条目。公开切片采用已核对的依据和明确标注的虚构内容。下一版的[发布校验](anchor-outcomes.md#加载与发布)尚未启用。[历史锚点生命周期](../simulation/anchors.md#数据与生命周期)
