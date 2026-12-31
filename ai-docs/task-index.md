# 任务索引

按编号实施，开始任务前完成其依赖。新增任务按[模板](task/_template.md)登记。任务中的版本、命令与测试结果记录当时的实施条件。查当前行为请看[架构索引](architecture/README.md)，查现行命令请看[工程规范](standards/README.md)。

[001–013 工程起步与剧本验证](#工程起步与剧本验证) · [014–024 桌面基础与平台适配](#桌面基础与平台适配) · [025–038 版本规划与土伦首片](#版本规划与土伦首片) · [039–043 模拟性能与线程](#模拟性能与线程) · [044–049 桌面交付与工程维护](#桌面交付与工程维护)

## 状态约定

沿用 [Caret](research/caret.md) 任务状态词汇：

| 状态 | 含义 |
| --- | --- |
| `draft` | 缺少范围或验收条件，不能开始 |
| `planned` | 已编排，但依赖或其他明确的开始条件尚未满足 |
| `ready` | 可开始，尚无实现 |
| `in-progress` | 正在实施 |
| `implemented` | 仓库内验证已完成，外部验收待补 |
| `blocked` | 有具体阻塞和解除条件 |
| `done` | 验收完成且有证据 |
| `deferred` | 暂不排入 |
| `cancelled` | 已取消，保留编号与原因 |

## 任务队列

### 工程起步与剧本验证

| 编号 | 任务 | 状态 | 依赖 | 交付 |
| --- | --- | --- | --- | --- |
| 001 | [Caret Rust 脚本层](task/001-caret-rust-toolchain.md) | `done` | 无 | 项目内工具供给、质量入口与早期三平台 Nightly，现行矩阵见[持续集成](standards/ci.md) |
| 002 | [game-TBD 选择性移植与优化](task/002-game-tbd-migration.md) | `implemented` | 001 | 可复用的剧本加载与脚本边界，以及按新分层组织的最小桌面骨架（macOS 与 Linux 窗口冒烟通过，Windows 窗口冒烟待补） |
| 003 | [离散模拟、Luau 剧本和双语 Demo](task/003-simulation-and-scenarios.md) | `implemented` | 002 | 可游玩的《小镇来信》，以第二个包验证扩展能力 |
| 004 | [SQLite 存档与续玩](task/004-save-and-resume.md) | `implemented` | 003 | 手动存读档、时间线与恢复验证 |
| 005 | [模组工坊与内置素材](task/005-mod-workshop.md) | `implemented` | 002 | 同一编辑器打开官方剧本与模组，内置素材，生成 Luau、发布和试玩（macOS 工坊交互已验，Linux 与 Windows 窗口交互待补） |
| 006 | [CI 门禁与平台验证](task/006-ci-checks-and-nightly.md) | `done` | 001 | 稳定合并检查、纯文档分流、冷启动与早期每日检查，分域和每周验证见 [009](task/009-ci-split-and-selectors.md) |
| 007 | [开放议题修复与验证](task/007-open-issues.md) | `done` | 002、005、006 | 首屏标题、语言回退、工坊发布、依赖审计、桌面冒烟与 Luau 契约（合入 PR #11） |
| 008 | [语言分支与繁体中文](task/008-locale-routing.md) | `done` | 002、007 | 共享地区路由、繁体桌面文案和内置剧本词表（合入 PR #11） |
| 009 | [分域 CI 拆分与共享路径选择器](task/009-ci-split-and-selectors.md) | `implemented` | 006、007 | 共享路径计划与增量验证，Windows 每周全量通过，冷启动待复验 |
| 010 | [全仓文档契约同步与规范收口](task/010-docs-contract-sync.md) | `done` | 002、006、009 | 统一架构规划与实现口径、测试覆盖率口径、评审规约、Caret 任务状态词汇与权威文档去编号 |
| 011 | [事件触发与事件链](task/011-event-triggers-and-chains.md) | `implemented` | 003、004 | 可介入或旁观的定时事件、条件触发、加权随机抽取及可确定复验的剧本范例 |
| 012 | [工坊调试控制台与文件监听](task/012-workshop-debug-console.md) | `implemented` | 005 | 工坊内查看试玩事件、命令、回滚和包校验结果，手写包保存后自动校验 |
| 013 | [无窗口剧本试跑](task/013-headless-scenario-runs.md) | `done` | 011 | 用固定种子和选择序列跑出可复现的事件顺序与结局，支持作者本机和 CI 验证 |

### 桌面基础与平台适配

| 编号 | 任务 | 状态 | 依赖 | 交付 |
| --- | --- | --- | --- | --- |
| 014 | [桌面打包与受控发布](task/014-desktop-release-delivery.md) | `in-progress` | 006 | [本机打包、复核与演练](#桌面交付与工程维护)，跟进下载验收、审批和预览发布 |
| 015 | [分阶段剧本性能基准](task/015-scenario-performance-baseline.md) | `done` | 011、013 | 同一内置包的校验、Luau VM 装配与两条固定事件链的可复验耗时 |
| 016 | [可复用引擎边界与工坊隔离](task/016-reusable-engine-boundaries.md) | `done` | 002、005、012 | 纯 Rust 会话宿主、显式启用的独立工坊、依赖门禁与拆仓路线（合入 PR #37） |
| 017 | [桌面本地化、诊断与用户配置](task/017-desktop-localization-and-configuration.md) | `implemented` | 008、016 | 工坊三语、错误与字体策略、存档兼容文档、统一日志和配置 |
| 018 | [空间基础与第一人称灰盒](task/018-first-person-graybox.md) | `implemented` | 016 | 米制数学、资源标识设计和独立灰盒入口 |
| 019 | [历史锚点与表现设计](task/019-historical-anchor-design.md) | `done` | 011、018 | 土伦锚点草案、事件投影、演出指令与地图图层 |
| 020 | [历史锚点运行时与土伦叙事首片](task/020-historical-anchor-runtime.md) | `done` | 011、013、019 | API v3 窗口与结局、逐节点推进、三语土伦首片 |
| 021 | [L1 跨平台基础层 `aoidos-platform`](task/021-platform-abstraction-crate.md) | `done` | 016 | 纯标准库 L1 跨平台 crate，收口可移植路径、目录边界、换行规范化与系统标准目录 |
| 022 | [接入组织基础库 `aoidos-kit` 并清理本地 L1 副本](task/022-adopt-aoidos-kit.md) | `done` | 016、018、021 | 改用组织仓库的基础库与调度工具，删除本地副本。后续依赖调整见 [026](task/026-yuki-kit-sccache.md) 和 [027](task/027-kit-alignment-and-scene-loading.md) |
| 023 | [桌面端进程崩溃日志接入](task/023-desktop-crash-reporting.md) | `implemented` | 022 | 启动前安装原生崩溃日志，隔离验证日志路径及原始退出状态 |
| 024 | [统一委派职责与独立评审条件](task/024-review-routing.md) | `done` | 无 | 区分验证与评审，明确子代理权限和豁免依据 |

### 版本规划与土伦首片

| 编号 | 任务 | 状态 | 依赖 | 交付 |
| --- | --- | --- | --- | --- |
| 025 | [存档与剧本包 schema v2 升级及 API v4](task/025-api-v4-and-schema-v2.md) | `done` | 020 | SQLite v2、包 `schema_version = 2`、条件组合子 `any`/`not` 与 `AdjustFact`（合入 PR #51） |
| 026 | [同步 yuki-kit 与 Rust 编译缓存](task/026-yuki-kit-sccache.md) | `implemented` | 009、022 | 工程依赖与 Actions 同步锁定，分层及三平台全量测试复用 sccache |
| 027 | [统一基础库版本与优化场景装配](task/027-kit-alignment-and-scene-loading.md) | `done` | 015、022、026 | 统一直接和传递来源，复用测试暂存目录、批量清单和同源 Luau 字节码 |
| 028 | [恢复 Windows 桌面覆盖率并校验工作区完整性](task/028-workspace-coverage.md) | `done` | 027 | 防止工作区漏计，Windows 和 Fedora 已复核五个包 |
| 029 | [显式恢复不兼容或损坏的存档槽位](task/029-save-slot-recovery.md) | `implemented` | 004、025 | 三语状态、二次确认、原文件归档与直接覆盖 |
| 030 | [统一下次升级计划和旧包迁移指引](task/030-package-version-plan.md) | `done` | 025、029 | 分批合入、最后切换，旧包按实际目标版本提示迁移 |
| 031 | [单局、空间与结局设计](task/031-continuous-session-design.md) | `done` | 020、030 | 一个剧本一局、地图与场景装配、结局选择及恢复边界 |
| 032 | [玩家行动与到场资格设计](task/032-player-actions-design.md) | `done` | 031 | 动作与时钟分离、会话校验、跨地图移动与复验边界 |
| 033 | [人物与世界模型设计](task/033-people-and-world-design.md) | `done` | 030、031、032 | 声明生成事实、单向关系与地点日程的实施范围 |
| 034 | [历法、纪事与对话设计](task/034-narrative-dates-design.md) | `done` | 030、031、033 | 历法门槛、纪事参数、静态对话、三语术语与史料边界 |
| 035 | [锚点结局与偏离回看设计](task/035-anchor-outcomes-design.md) | `done` | 020、030、031、033、034 | 三类结局、接替后续、证据发布校验及偏离度量约束 |
| 036 | [土伦首片逐选择恢复与验收](task/036-toulon-replay-acceptance.md) | `done` | 019、020、025、031 至 035 | 九条路线固定种子重放、逐选择恢复及后续归属 |
| 037 | [土伦场景演出与图层接入](task/037-toulon-presentation.md) | `planned` | 018、032、036 | 计划按提交结果显示地点与图层，验证降级与恢复。正式到场依赖[行动接口](architecture/simulation/player-actions.md)和地点标识 |
| 038 | [本地桌面流程回归](task/038-local-desktop-flows.md) | `done` | 004、005、012、017、029 | 按需走真实 Bevy 按钮、三语恢复与工坊试玩，默认忽略 |

### 模拟性能与线程

| 编号 | 任务 | 状态 | 依赖 | 交付 |
| --- | --- | --- | --- | --- |
| 039 | [多核路线与模拟规模基准](task/039-multicore-foundation.md) | `done` | 015、027 | 用 `yuki-perf` 区分回调、克隆和逐意图尾耗时，核对回放与恢复 |
| 040 | [意图原子提交与撤销日志](task/040-intent-undo-log.md) | `done` | 011、039 | 只记录本次修改，失败时恢复队列、状态、随机序列与选择来源 |
| 041 | [Luau 只读上下文增量同步](task/041-luau-context-cache.md) | `done` | 040 | 同一 VM 复用有连续版本的普通表，验证回滚、跨会话与恢复 |
| 042 | [单线程条件规则索引](task/042-conditional-trigger-index.md) | `done` | 041 | 按写入键和时间边界筛选，验证声明顺序、失败重试与恢复成本 |
| 043 | [专用模拟线程](task/043-simulation-thread.md) | `done` | 038、042 | 独占会话与 VM，隔离会话代际，复验时钟、存读档及试玩 |

### 桌面交付与工程维护

| 编号 | 任务 | 状态 | 依赖 | 交付 |
| --- | --- | --- | --- | --- |
| 044 | [桌面便携包与交付清单](task/044-desktop-package.md) | `done` | 006、043 | 本机 release 构建、许可归集、官方剧本校验和归档回读 |
| 045 | [离线复核桌面候选与三平台交付清单](task/045-desktop-candidate-verification.md) | `done` | 044 | 校验原始归档与解包树，核对三平台候选来源，记录[路径比较方案的冷编译对照](task/045-desktop-candidate-verification.md#结果与剩余项) |
| 046 | [桌面候选手动演练](task/046-desktop-rehearsal.md) | `implemented` | 045 | 绑定主分支提交、同轮构建、下载回读与待验收交接记录 |
| 047 | [会话宿主的加载与存档状态](task/047-session-host-operations.md) | `done` | 029、043 | 互斥处理加载取消、槽位检查与写入，保留断线后的回执 |
| 048 | [CI 工具与桌面依赖缓存拆分](task/048-ci-tools-cache.md) | `done` | 009、026、027 | 按编译内容分组，已验证主分支发布和跨 PR 复用 |
| 049 | [跨平台文本统一检出 LF](task/049-workspace-lf.md) | `done` | 009、048 | 统一三个仓库的 Git 行尾规则，复核脚本语法、剧本内容和二进制资源 |
