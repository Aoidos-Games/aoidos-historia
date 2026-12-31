# 036 — 土伦首片逐选择恢复与验收

- 状态：`done`
- 依赖：019、020、025、031 至 035（见[任务索引](../task-index.md)）
- 来源：[历史锚点首片 #35](https://github.com/Aoidos-Games/aoidos-historia/issues/35)与[剩余项](https://github.com/Aoidos-Games/aoidos-historia/issues/35#issuecomment-7576532528)

## 目标与范围

对照 #35 第 9 节验收[锚点设计](019-historical-anchor-design.md)与[叙事首片](020-historical-anchor-runtime.md)。[PR #38](https://github.com/Aoidos-Games/aoidos-historia/pull/38)（`ffdd42f`）交付独立灰盒。随后 PR #39 交付土伦叙事入口。确认[土伦专用演出](037-toulon-presentation.md)仍待接入，避免把通用布局和独立灰盒算作已交付的演出。

## 设计与实施

- [玩法表](../architecture/product/napoleon/napoleon-toulon.md)保留 Q1 至 Q11。019 复核 G1 至 G15，补明精确时刻、空转的关闭事件、事实引用、事件分钟及工坊保留原件。继续沿用[资产映射](../architecture/foundation/asset-identity.md)和[灰盒触发](../architecture/application/graybox.md)边界。
- [土伦集成测试](../../tests/rust/toulon_slice.rs)复用[九条路线](../../tests/rust/fixtures/toulon_routes.rs)。种子 0 核对逐项事实、三段纪事和章末对照。种子 1793 每条路线完整运行两次，再分别从每一个待选点恢复一次，每次重建独立的 Luau VM，核对恢复后的检查点、最终检查点和完整轨迹。校验每个选项的来源，缺席后不得误等已跳过的军议选择。
- 保留单独的[虚构渡口](../../tests/rust/anchor_windows.rs)覆盖 `end`、`system`、准点、错误回滚、关闭空转与无效检查点。早期资料中的死亡、夜袭等走法属于候选，首片用已确认的任命、军议和港口文书验收。
- 维持当前包、脚本与存档契约。后续[单局](../architecture/product/continuous-session.md)、[到场](../architecture/simulation/player-actions.md)、[人物](../architecture/simulation/people-and-world.md)、[历法](../architecture/i18n/narrative.md)、[偏离回看](../architecture/scenarios/anchor-outcomes.md)按各自设计推进。

## 验收与验证

- [x] 史实、次晨赴任、拒任、要求休战、延期后签署或缺席，以及分别错过任命、军议和港口的路线逐一复验。
- [x] 对照加载器测试的未知引用、空结局、重复 ID、窗口端点与证据校验，以及核心条件的整数和分钟边界。
- [x] 核对三语键集合、有效备注与待考状态。首片没有 `pending`，保留三条异说和虚构说明。

| 环境或命令 | 预期 | 实际结果 |
| --- | --- | --- |
| Windows 与 Fedora 43 WSL，`cargo test --locked -p historia-luau --test toulon_slice --test anchor_windows` | 每条路线重放一致，逐个恢复待选状态 | 各 20 项通过，9 条路线共 42 个恢复点，覆盖 13 个不同选项 |
| Python 读取 `anchors.toml`、`world.toml`、路线和三份词表 | 试排与原件一致，词条非空且无缺译键 | 3 个锚点、11 个结局。5 条已核对、3 条异说、3 条虚构。每种语言同样的 61 个键 |
| `cargo scenario check scenarios/napoleon`、`cargo lint layering --check` | 当前剧本入口与分层通过 | 通过，校验 `napoleon` 包的 `toulon` 场景 0.1.0 |
| `cargo quality`、`cargo verify-changed --base origin/main` | 全仓及变更域通过 | 分别通过 373 和 330 次测试执行 |
| 相对链接与 `git diff --check` | 链接目标有效，差异无空白错误 | 111 处相对链接与锚点通过，新旧文件空白检查通过 |

## 结果与剩余项

只扩展已有无窗口测试，没有新增 CI 作业或桌面自动化。此次比较的是会话检查点，未将其当作跨版本 SQLite 测试。任务 019、020 按原定范围验收。专用演出由任务 037 跟踪。主代理负责实现与验收。两名 `gpt-6.1-terra`（`medium`）分别核对重放与检查点、文档和演出归属。根据首片前提修正 037 的验收范围，任命没有资格条件，军议和港口才需复验失去资格。独立终审 `gpt-6.2-sol`（`medium`）核对完整差异，发现前序文档检查未将任命资格问题同步到 Q11，且首片没有随机池。已按触发条件修正两项，核对 #38 与 #39 的交付记录后复审通过。
