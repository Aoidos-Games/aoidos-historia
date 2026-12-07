# 016 — 可复用引擎边界与工坊隔离

- 状态：`done`
- 依赖：[002 — game-TBD 选择性移植与优化](002-game-tbd-migration.md)、[005 — 模组工坊与内置素材](005-mod-workshop.md)、[012 — 工坊调试控制台与文件监听](012-workshop-debug-console.md)
- 来源：[Issue #25](https://github.com/Aoidos-Games/aoidos-historia/issues/25)

## 目标与范围

落实 RFC 的近期阶段。游戏默认构建继续加载官方剧本和玩家模组。工坊的生成、编辑与发布由独立 crate 提供，作者显式启用桌面工坊。会话宿主通过纯 Rust API 驱动目录、加载、会话、时钟与存档，Bevy 适配器处理 ECS、窗口与现实时间。

## 设计与实施

- 保留现有可执行文件和包格式。工坊采用可选 Cargo 依赖，以实际编译隔离为新 crate 的依据。启用后沿用原有编辑、试玩、发布和控制台流程。[工坊契约](../architecture/scenarios/workshop.md)
- 继续使用 `xtask` 分层检查。依赖方向在真实包名、各类依赖声明和允许边上验证，分层规范同步登记工坊和 Bevy 适配范围。[分级依赖规范](../standards/layering.md)
- 候选引擎拆分、触发条件、元数据和 SHA-256 迁移验证方案见[可复用引擎路线](../architecture/foundation/layering.md#可复用引擎路线)。

## 验收与验证

- [x] 默认桌面依赖树排除工坊，目录发现与宿主加载测试覆盖内置剧本和外部剧本包。
- [x] 启用 `workshop` 后，旧模板可重新发布。来源校验、发布冲突、试玩退出和试玩装配失败诊断有测试覆盖。
- [x] 直接驱动 Rust 宿主验证加载、取消、时钟推进、语言切换及存档恢复。
- [x] 分层检查拒绝低层的 Bevy 依赖及引擎对游戏的反向依赖，覆盖重命名、可选依赖和不同依赖种类。
- [x] 常规加载、工坊来源加载和来源指纹均匹配拆分前的固定摘要，保持已有存档对同一包内容的识别。

| 环境或命令 | 预期 | 实际结果 |
| --- | --- | --- |
| `cargo tree --locked -p historia-bevy -e normal,build`，以及加 `--features workshop` | 默认依赖树排除工坊，作者构建启用工坊 | 通过 |
| `cargo lint layering --check` 与 `cargo quality` | 分层、格式、Clippy、脚本和 Rust 测试通过 | macOS ARM64 通过。默认桌面 34 项测试，启用工坊的桌面 59 项测试 |
| 临时副本修改 Cargo 清单 | 低层引入 Bevy 或默认配置启用工坊时失败 | 重命名的 Linux 可选构建依赖被分层 lint 和 quality 拒绝。默认 feature 纳入工坊时被分层 lint 拒绝 |
| `cargo scenario run scenarios/town-letter --seed 0 --choice deliver --expect-ending ending.ferry` | 无窗口复验送信路线 | 通过 |
| 两种桌面配置的 `--smoke` | 原生窗口完成《渡口茶棚》模拟检查点 | macOS ARM64 两种均报告第 5 分钟、2 条纪事 |
| `actionlint` 与 `git diff HEAD --check` | 工作流静态检查与差异空白检查 | 通过 |
| `cargo dependency-audit` | 锁定依赖通过公告、许可、来源和依赖约束审计 | PR 首轮发现 `serde_json 1.0.154` 命中两条 RustSec 公告，升级至 `1.0.157` 后本地通过。[初次审计](https://github.com/Aoidos-Games/aoidos-historia/actions/runs/47806406989/job/146585738933) |

## 结果与剩余项

分领域检查覆盖页面转移、异步取消、试玩交接、来源一致性与历史暂存目录清理。根据评审补上旧存档摘要和真实试玩装配失败的回归断言。独立 `brooks-review` 终审核对完整差异、默认依赖树及模板和兼容夹具的变更路由，未发现阻塞问题。

PR #37 已合入主分支。Linux PR CI 与原生桌面冒烟、Windows 全工作区测试均通过。[PR #37](https://github.com/Aoidos-Games/aoidos-historia/pull/37) · [跨平台 Nightly](https://github.com/Aoidos-Games/aoidos-historia/actions/runs/47807642168)

阶段 B 以实际消费者触发。阶段 C 需验证 SHA-256 历史迁移并确定独立后的发布渠道与版本策略。
