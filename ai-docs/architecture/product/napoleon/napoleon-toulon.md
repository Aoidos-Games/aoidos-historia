# 拿破仑剧本 · 土伦 1793

《土伦，1793》是拿破仑剧本 `scenarios/napoleon` 的场景 `toulon`，也是该包的 `default_scene`。验证场景的用途见[验证剧本](../demo.md)。

首片固定由玩家扮演拿破仑，从 1793 年 9 月中旬接任前开始。首片使用桌面叙事界面和无窗口运行器，含简体中文、繁体中文和英语。包级 `api_version` 是 3。窗口与结算遵循[历史锚点契约](../../simulation/anchors.md)。

## 已确认的玩法

| 议题 | 决定 |
| --- | --- |
| Q1 核心循环 | 日常可自由走动、交谈和阅读。关键节点出现明确抉择。 |
| Q2 介入方式 | 到场取得参与资格，再通过谈话或文书改变决定。叙事首片用到场选项触发剧本事件。 |
| Q3 时间流速 | 目标为整局共用一条时钟，场景内近实时，跳时仍结算跨过的窗口。当前首片按单场景推进。 |
| Q4 窗口提示 | 已知的截止时间写入纪事。人物和文书揭示尚未知晓的线索。 |
| Q5 结果由谁裁决 | 剧本结算重大分歧。系统按作者声明处理缺席和其他常见变动。 |
| Q6 死亡 | 首片原设想是死亡后结束当时的章节，可读档重试。首片尚无死亡路线。连续会话下的死亡处理与探索选项待定。 |
| Q7 行动戏 | 首片用叙事和关键抉择呈现行动结果。 |
| Q8 偏离对照 | 结局回看逐一对照实际锚点结果与史实走向。 |
| Q9 证据可见性 | 证据供作者和评审核对，玩家阅读三语叙事文案。 |
| Q10 起点与主角 | 玩家扮演拿破仑，从 1793 年 9 月中旬接任前开始。 |
| Q11 前提失效 | 首片三个锚点均由 `system` 接替。宿主另支持 `end` 直接终止会话，供不可逆状态使用。 |

## 首片锚点与依据

| 锚点 | 剧本行为 | 史料边界 |
| --- | --- | --- |
| 受命接任 | 当天或次日到场都可接受或婉拒，纪事记录实际到场日。拖过签署期限则由他人接替。 | 9 月中旬为开场范围。史料涉及不同任命阶段，台词和窗口由剧本编写。 |
| 参与商议 | 已任命时可参与商议并改变意见走向。前提落空时由其他人接替。 | 11 月商议是综合创作，作为理解后续决策的叙事场景。 |
| 港口局势定局 | 通过文书介入结局，有史实走向、主动改写和缺席接替。 | 港口易手依据史料。文书、对白、玩法窗口及偏离结局由剧本编写。 |

证据条目的核对状态与依据存放于 `scenes/toulon/anchors.toml`。[法国历史图像档案](https://histoire-image.org/etudes/siege-toulon-septembre-decembre-1793) · [土伦围城年表](https://www.worldhistory.org/article/2171/siege-of-toulon/) · [Issue #35](https://github.com/Aoidos-Games/aoidos-historia/issues/35)

## 呈现与验收

首片验收包括史实走向、三条主动偏离和刻意错过窗口的路径。土伦首片以缺席和接替为主。直接终止与恢复由独立虚构剧本验证。第一人称地点、近实时场景推进和土伦专用演出后续接入。[首片验证](../../../task/020-historical-anchor-runtime.md) · [第一人称灰盒](../../application/graybox.md) · [历史场景表现](../../application/historical-presentation.md)

桌面可从剧本列表进入，也可从仓库根运行 `cargo run --locked -- --scenario scenarios/napoleon`。未指定场景时打开 `default_scene`。在两段剧情之间点击「推进到下一时间节点」，可越过空闲时间。以下命令可在无窗口环境复验史实走向。

```sh
cargo scenario run scenarios/napoleon --seed 0 \
  --choice report-in --choice accept-post \
  --choice enter-council --choice back-decision \
  --choice go-to-office --choice sign-recommendation \
  --expect-ending ending.historical_course
```

第一项改选 `report-in-tomorrow` 可在次日到场。其他选择不变时，仍可接受任命并走到同一章末结局。

## 连续会话候选走法

[单局设计](../continuous-session.md)切换时，可把 `chapter-close` 对应的普通结局改为先记录再选择结束或探索。若三个锚点均标记为主线，可验证全部错过时的结局，以及任一锚点已由玩家结算时不触发该结局。主线标记、选择探索后的内容边界和死亡例外尚未确定。
