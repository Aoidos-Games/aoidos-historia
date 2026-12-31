# 027 — 统一基础库版本与优化场景装配

- 状态：`done`
- 依赖：[015](015-scenario-performance-baseline.md)、[022](022-adopt-aoidos-kit.md)、[026](026-yuki-kit-sccache.md)

## 目标与范围

先合入 [aoidos-kit #20](https://github.com/Aoidos-Games/aoidos-kit/pull/20) 和 [#21](https://github.com/Aoidos-Games/aoidos-kit/pull/21)，再统一工作区、传递依赖和共享 Actions。PR 按受影响的包调度动态检查。减少批量校验时重复读取清单、重复装配同一入口时重新编译的成本，清理多套测试目录守卫。保持存档与包格式、诊断阶段、场景顺序和 VM 隔离边界。

## 设计与实施

- [依赖管理](../standards/dependencies.md)和[分层检查](../standards/layering.md#新增依赖与持续检查)共用锁定图。两个 Aoidos 包锁到 `e0ba4793`，两个 Yuki 包和共享 Actions 锁到 `062d71e5`。同组来源不同、缺失或同名包出现额外 Git、注册表或本地来源时报错。Dependabot 将 Yuki Action 更新分组。
- [变更计划](../standards/ci.md)用两个受支持的包集合派生 Miri 和 AddressSanitizer 开关。Miri 覆盖直接触及的纯 Rust 包，AddressSanitizer 覆盖受影响的已登记下游。公共调度和未知输入保留全量检查。两条[命令](../standards/toolchain.md#cargo-入口)均支持按包复现。
- [场景加载](../architecture/scenarios/loading.md)复用一次清单读取和解析。旧版平铺包的版本指引在按当前格式解析失败后恢复。单场景载入、工坊读取和内容摘要共用布局选择；受限读取和摘要计算集中到 `package::files`。计算完摘要后移动入口文本。
- [宿主编译](../architecture/scenarios/source-layout.md)仅复用当前场景中源码一致的普通编译产物，语法错误、修改副本、入口失败和覆盖率均独立处理。回退时重新构建即可，编译缓存不落盘。
- [测试暂存目录](../standards/testing.md#目录与隔离)复用已有 `Staging` 与换行处理。根集成测试共用剧本包复制与定点文本替换。

## 验收与验证

- [x] 直接和传递依赖归一，默认桌面构建未引入工坊、PBR 或工程调度库。
- [x] 纯文档和只改桌面包时不运行诊断。单改 Luau 宿主会选中三个 ASan 目标，单改核心只在 Miri 中选择核心，ASan 覆盖四个目标。选包参数出错时在调用工具前拒绝。
- [x] 批量与单独读取的场景顺序、入口和内容摘要一致。第二场景缺文件时返回该路径的错误，首场景单独读取仍成功。
- [x] 同源装配复用普通字节码，预算独立。首次语法错误不阻塞修复，源码变动会重新编译并执行，覆盖率单独插桩。
- [x] 两场景摘要与原版相同。[性能对照](../benchmark/scenario/scene-loading.md)分开记录首次和再次装配。

| 环境或命令 | 结果 |
| --- | --- |
| Windows x86_64，Rust 1.101.0 | 通过 `cargo metadata --locked --all-features` 和 `cargo tree --locked` 核对来源、开发边和默认/全 feature 的 `normal,build` 图 |
| `cargo dependency-audit` | 公告、禁止项、许可证及来源通过，已无 `yuki-platform` 重复提示，保留其他第三方多版本警告 |
| `cargo luau-coverage` | 工具链夹具 3/3，土伦 56/56、渡口 13/13、来信 16/16 |
| `cargo quality`、`cargo verify-changed --base origin/main` | 全部通过。修复后各 344 次 Rust 测试执行，覆盖默认与全 feature 桌面、真实脚本、工坊、调度器与三组集成测试 |
| `cargo ub-check --isolated` | 完整 Miri 检查通过，逐项核对全部 106 个用例名，与下列两次单包运行合计一致 |
| `cargo ub-check --isolated --quick --packages=…` | 核心单独执行 42 项，调度器单独执行 64 项，均通过。另测 Miri、ASan 共 8 组无效参数，均拒绝 |
| `cargo doc --locked --no-deps --all-features` | 对 `historia-core`、`historia-luau` 和 `historia-workshop` 以 `-D warnings` 通过 |
| `actionlint`、`test-plan --ci` | 工作流语法和 9 组路径探测通过。实际路径计划含五个包、分层、Luau、依赖审计、Git hooks、Miri 与 AddressSanitizer |
| release 基准 | 最终版本与基线各 6 轮，每轮 300 次，输入与路线相同。整包和再次装配中位数下降约 26% 与 44%，首次装配无稳定收益 |

## 结果与剩余项

- 五个实施子任务使用 `gpt-6-luna`（`medium`），分别迁移根集成测试与剧本单测、桌面与工坊单测，补充依赖来源检查、动态诊断的范围选择和命令行选包。主代理负责运行时、性能对照、依赖与 CI 配置及集成复验。
- 三项独立只读检查由 `gpt-6.1-terra`（`medium`）完成。工程依赖与测试检查均发现正确 Git 来源并存时会漏掉其他来源，已改按四个包名检查整个解析图并增加注册表、其他仓库和路径三种反例。测试检查还发现迁移测试中的旧守卫，已删除并统一到三组集成测试共用的场景夹具，合并其唯一的文本编辑辅助模块。全仓、变更验证和 Miri 已复验。
- 运行时与兼容性检查未发现行为阻断项，指出临时测量程序不便复核。改用仓库的同一性能入口重新测量主分支与工作分支，记录了修订、命令、运行次序和逐轮数据。
- 独立终审由 `gpt-6.2-sol`（`medium`）检查全部差异。终审在前序来源检查之外发现依赖种类缺少约束，当前图正确，但未来可能把暂存库变成产品的直接普通依赖或把调度库带入默认桌面。已补开发依赖、改名构建依赖、间接桌面依赖等正反例，分层 11 项通过。独立终审已复核上述修复后的完整差异，未发现新增问题。
- 补齐动态选包后，另由两位 `gpt-6.1-terra`（`medium`）分别检查 Rust 路径选择与诊断命令、工作流与回归测试，未发现漏调度。主代理将公共入口和包登记表纳入全部诊断范围，补充混合输入顺序及 PR 与主分支的工作流断言。现有用例没有读取 `YUKI_MIRI_SMALL`，缩小范围的效果来自按包调度。
- 最终由未参与实现的 `gpt-6.2-sol`（`medium`）独立复核全部 70 个文件，核对了 106 个 Miri 用例名及 12 份 release 日志的中位数与 P95，无新增问题。主代理核对 137 个相对链接及锚点，`git diff HEAD --check` 通过。
- [#68 的 PR](https://github.com/Aoidos-Games/aoidos-historia/actions/runs/52960103228) 与[合并后的主分支](https://github.com/Aoidos-Games/aoidos-historia/actions/runs/52961103907)在 Ubuntu 上各通过 106 项 Miri 和 212 项 AddressSanitizer。共享编译缓存的发布和[后续命中](../benchmark/verification/ci-dependencies.md#托管作业的开销)已核实。其余平台由任务 026 继续记录。
