# 018 — 空间基础与第一人称灰盒

- 状态：`implemented`
- 依赖：[016 — 可复用引擎边界与工坊隔离](016-reusable-engine-boundaries.md)
- 来源：[坐标系 #32](https://github.com/Aoidos-Games/aoidos-historia/issues/32) · [资产 ID #33](https://github.com/Aoidos-Games/aoidos-historia/issues/33) · [第一人称灰盒 #34](https://github.com/Aoidos-Games/aoidos-historia/issues/34)

## 目标与范围

在独立的第一人称灰盒走动、转向并进入指定区域，按现有模拟协议触发一次可观察的事件。空间数学与模拟分开，默认桌面不加载灰盒。

## 设计与实施

`aoidos-foundation` 提供独立空间数学。灰盒使用程序化网格和临时稳定触发体 ID，剧情使用现有离散意图。这个实例反哺正式资产引用设计。[坐标系与单位](../architecture/foundation/coordinates.md) · [资产标识与引用](../architecture/foundation/asset-identity.md) · [第一人称灰盒](../architecture/application/graybox.md)

## 验收与验证

- [x] 验证米制移动、简单碰撞、旋转适配和单次剧情提交。
- [x] 分层规则与依赖树证明默认桌面排除 PBR，低层继续排除 Bevy。
- [x] 本地窗口冒烟启动并完成灰盒事件。验证缺少图形适配器时的正常失败路径。

| 命令或环境 | 结果 |
| --- | --- |
| `cargo quality` | 默认桌面 50 项、全桌面 feature 78 项、灰盒 4 项、空间基础 1 项及工作区其余测试均通过。 |
| `cargo lint layering --check`、默认与灰盒 `cargo tree`、全 feature `cargo dependency-audit` | 分层、默认依赖隔离、版本和许可证检查通过。 |
| macOS ARM64 灰盒 `--smoke` | 真实窗口 GPU 回读验证青色区域可见，外墙碰撞与两次经过只提交一次剧情均通过。缺少适配器时输出诊断并退出 1。 |

独立终审发现单帧斜穿触发区时，终点采样会漏掉进入。改为检查碰撞后实际经过的两个轴向线段，补充起终点都在区外的回归。复核通过。
