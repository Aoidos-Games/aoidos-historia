# 009 — 分域 CI 拆分与共享路径选择器

- 状态：implemented
- 依赖：006、007

## 目标与范围

对照 [Caret](../research/caret.md) `3fb646b3c436` 重构 `aoidos-historia` 的持续集成与 `xtask` 调度，将原先串行打包在 `quality.yml` 中的格式、Clippy、Luau 检查、分层检查、剧本校验、Rust 测试和 Git hooks 按影响域拆分为独立并发作业，并在 `xtask` 落地[工具链文档](../standards/toolchain.md#cargo-入口)规划的 `cargo test-plan`、`cargo test-scope` 与 `cargo verify-changed`。

## 设计与实施

- 触发与门禁契约见[持续集成规范](../standards/ci.md)：
  - `ci.yml` 在 `on.push` 与 `on.pull_request` 使用[纯文档过滤规则](../standards/ci.md)，允许纯文档 PR 直接跳过 runner。移除固定 `Merge gate`，与远端 [`main-locked`](https://github.com/Aoidos-Games/aoidos-historia/rules/28655164) 规则集保持一致。
  - `changes` 作业调用 `.github/actions/changed-paths` 执行 `cargo test-plan --ci`，输出 24 项受影响域、包闭包与增量路径清单，并发调度 `format`、`lint-clippy`、`lint-luau`、`dependency-audit`（PR 与 `main` 均触发）、`runner-tests`、`check`、条件 `miri` 与 `sanitize-asan`。`main-full-tests` 按[持续集成规范](../standards/ci.md)补跑未覆盖的全量测试。
  - 移除冗余的 `workflow_call` 包装 `quality.yml` 与 `dependency-audit.yml`；`nightly.yml` 与 `cold-start.yml` 改为自包含工作流，复用 `.github/actions/project-toolchain`（按需安装 `rustfmt` / `clippy` / `llvm-tools`）、`cargo-tool-cache`、`rust-deps-cache`、`linux-apt-install` 与 `linux-desktop-prereqs`，并同步保留 [PR #12](https://github.com/Aoidos-Games/aoidos-historia/pull/12) 引入的 `actions/upload-artifact` `7.0.2`。
- `xtask` 调度实现：
  - `crates/xtask/src/test_scope.rs` 解析 `cargo metadata` 并按反向依赖闭包计算 `packages_l1`、`packages_l2`、`rust_lint_packages`、`rust_format_packages` 与 Luau/剧本/诊断开关；未登记路径、`ai-docs/` 非 Markdown 或空 `--ci` 差异保守回退全量。
  - `crates/xtask/src/checks.rs`、`tools.rs`、`main.rs` 新增 `bootstrap [stylua|luau-lsp]`、`format --changed`、`lint [clippy|luau|layering|scenarios|negative-luau] --check [--changed]`、`test-plan`、`test-rust`、`test-scope` 与 `verify-changed`，并在 `.cargo/config.toml` 登记 `test-plan`、`test-scope` 与 `verify-changed` 别名。

## 验收与验证

- [x] `actionlint` 与 `shellcheck` 检查所有重构后的工作流与复合 Action 无报错。
- [x] `test_scope` 单测与工作流路由测试覆盖纯文档跳过、`ai-docs/` 非 Markdown 回退、四 crate 隔离与反向依赖闭包、剧本/夹具/工具链/锁文件/钩子/资产路由、`--ci` 空差异回退、删除文件过滤、脚本协议一致性、Bash 边界夹具以及真实临时 Git 仓库（含 Unicode 与空格未跟踪路径）的本地差异收集。
- [x] 本地运行 `cargo quality`、`cargo ub-check`、`cargo sanitize`、`cargo luau-coverage`、`cargo dependency-audit`、`cargo test-plan`、`cargo verify-changed` 及分拆增量命令全部通过。
- [x] 完成 `brooks-review` 独立只读终审（100/100，0 阻断 / 0 告警 / 0 建议），并通过 [PR #13](https://github.com/Aoidos-Games/aoidos-historia/pull/13) 托管 `CI`（[Run 47251490106](https://github.com/Aoidos-Games/aoidos-historia/actions/runs/47251490106)）及合入 `main` 后的首次主干推送 `CI` 实测（[Run 47252849018](https://github.com/Aoidos-Games/aoidos-historia/actions/runs/47252849018)）。

| 环境或命令 | 预期 | 实际结果 |
| --- | --- | --- |
| `cargo quality` | 格式、Clippy、Luau、分层、剧本、负向夹具与全工作区单测/集成测试通过 | 通过（`historia-bevy` 25、`historia-core` 10、`historia-luau` 35、`scenario_migration` 4、`xtask` 34；共 108 项通过） |
| `cargo ub-check` | Miri 下无未定义行为与编译告警 | 通过（`historia-core` 10 项、`xtask` 26 项通过；进程/文件系统测试按 `#[cfg(not(miri))]` 在常规单测与 ASan 覆盖） |
| `cargo sanitize` | ASan 下核心模拟、Luau、剧本迁移与 `xtask` 测试通过 | 通过（`historia-core` 10、`historia-luau` 35、`scenario_migration` 4、`xtask` 34；共 83 项通过） |
| `cargo luau-coverage` | 正向夹具与内置剧本行覆盖率达到 85% 门槛 | 通过（夹具 `3/3`、`market-at-dawn` `6/6`、`tea-at-the-ferry` `13/13`，均为 100.00%） |
| `cargo dependency-audit` | RustSec 公告、禁令、许可证与来源策略检查通过 | 通过（`cargo-deny 0.22.3`：`advisories ok, bans ok, licenses ok, sources ok`） |
| `cargo test-plan --base origin/main` / `cargo verify-changed --base origin/main` / `cargo format --check --changed` / `cargo lint --check --changed` | 路径分类、增量检查与完整回退链路正常工作 | 通过（`L2=historia-bevy,historia-core,historia-luau,xtask`、`完整回退=true`，增量与整套回归全通过） |
| `actionlint -verbose .github/workflows/*.yml` | 全部 GitHub Actions 工作流语法与表达式无错误 | 通过（3 个工作流 0 错误） |
| YAML 解析 + `bash -n` + `shellcheck -s bash -` | 全部复合 Action 与工作流 `run` 脚本无语法或静态告警 | 通过（9 个 `.github/` YAML 文件共 44 段 bash 脚本全通过） |
| 独立评审（`brooks-review`） | 核对改动边界、注释规范与模块依赖卫生 | 通过（100/100，0 Critical / 0 Warning / 0 Suggestion） |
| GitHub Actions `CI`（`pull_request`，`ubuntu-24.04`，[Run 47251490106](https://github.com/Aoidos-Games/aoidos-historia/actions/runs/47251490106)） | `changes` 并发调度各分域检查、`dependency-audit`、`miri` 与 `sanitize-asan` 全部通过并自动跳过冗余全量回退 | 通过（`changes` 55s、`format` 1m50s、`lint-clippy` 2m34s、`lint-luau` 1m38s、`dependency-audit` 2m31s、`check` 4m47s、`miri` 2m23s、`sanitize-asan` 1m40s，`runner-tests` 与 `main-full-tests` 0s 自动跳过） |
| GitHub Actions `CI`（`push` `main@32e57dd`，`ubuntu-24.04`，[Run 47252849018](https://github.com/Aoidos-Games/aoidos-historia/actions/runs/47252849018)） | 主干推送并发完成各分域检查、全工作区依赖测试、`dependency-audit`、`miri` 与 `sanitize-asan` | 通过（`changes`、`format`、`lint-clippy`、`lint-luau`、`dependency-audit`、`check`、`miri`、`sanitize-asan` 全通过；`runner-tests` 与 `main-full-tests` 跳过） |

## 结果与剩余项

分域 CI、增量选择器与多维质量基线已合入主分支并通过首次 `main` 推送 `CI`。Nightly 和每周冷启动的定时运行均通过 Ubuntu、macOS 作业，Windows 作业中的同一个 `xtask` 测试因工作流换行符为 CRLF 而误报缺少触发规则。[Nightly 日志](https://github.com/Aoidos-Games/aoidos-historia/actions/runs/47716161824/job/146292782331) · [冷启动日志](https://github.com/Aoidos-Games/aoidos-historia/actions/runs/47582633488/job/145870394724)

`xtask` 在断言前将 `ci.yml` 的 CRLF 统一为 LF。在临时副本中将 `.github` 下的 YAML 转为 CRLF，修复前目标测试复现同一错误，修复后通过。删除 `push.paths-ignore` 中的 `LICENSE` 规则后，原断言仍能检出配置缺失。已自检差异，macOS 的 `cargo quality`、`cargo ub-check` 均通过。Windows [每周全量作业](https://github.com/Aoidos-Games/aoidos-historia/actions/runs/52174221995/job/161336256926)已在包含 `9dc3616` 修复的 `d2b92d1` 上通过，日志包含 `changed_paths_action_and_ci_workflow_expose_all_selector_outputs`。

同提交的 [Windows 冷启动](https://github.com/Aoidos-Games/aoidos-historia/actions/runs/52008587947/job/160805363382)在运行测试前因 `historia-luau` 的 `result_large_err` 失败，涉及 46 个函数和 16 个闭包。`DuplicateVersion` 的两个 `Id` 已随 [#68](https://github.com/Aoidos-Games/aoidos-historia/pull/68) 改用 `Box<str>`。[任务 048](048-ci-tools-cache.md) 在 Windows 空目标目录复核该包的全部 Clippy 目标，并检查 CRLF 输入。保留 `implemented`，待含修复的托管 Windows 冷启动通过。

根目录 `LICENSE` 的单文件合并曾触发 `Detect changed paths`，空检查计划随后触发主分支全量测试。入口现统一排除全仓 Markdown 和根目录 `LICENSE`，主分支全量补跑要求计划包含代码、依赖或调度检查。[触发记录](https://github.com/Aoidos-Games/aoidos-historia/actions/runs/47314059022)

回归验证覆盖各层目录 Markdown、根目录 `LICENSE`、含文档的代码改动和未知路径回退。`actionlint .github/workflows/ci.yml`、`cargo test --locked -p xtask`、`cargo clippy --locked -p xtask --all-targets -- -D warnings` 通过。
