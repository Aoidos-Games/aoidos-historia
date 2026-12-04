# Caret 通用规范与 Rust 调度器

参考版本为本地 Caret `ab76628d7b49`（基础工程规范与工具链）与 `3fb646b3c436`（CI 路径分类、分域拆分与本地 composite actions）。入口沿用根 `AGENTS.md`、板块 `README.md`、`standards/`、`research/`、`task/` 与 `task-index.md`，按下表落到《往事录》的权威篇目。

| Caret 通用来源 | 往事录的落点 |
| --- | --- |
| `standards/documentation.md`、`commits.md`、`task-index.md` | [文档维护](../standards/documentation.md)、[提交规范](../standards/commits.md)、[任务状态约定](../task-index.md#状态约定) |
| `standards/baseline.md`、`dependency-acquisition.md`、`cargo.md` | [依赖管理](../standards/dependencies.md)、[Cargo 工具链](../standards/toolchain.md) |
| `standards/rust.md`、`comments.md`、`numeric-values.md` | [Rust](../standards/rust.md)、[注释](../standards/comments.md)、[数值](../standards/numeric-values.md) |
| `standards/code-lifecycle.md`、`source-attribution.md`、`repository-hygiene.md` | [生命周期](../standards/code-lifecycle.md)、[署名](../standards/source-attribution.md)、[仓库文件](../standards/repository-hygiene.md) |
| `standards/layering.md`、`layering/rust.md`、`layering/dependency-graphs.md`、`ffi.md` | [分级依赖](../standards/layering.md)、[模块分层](../architecture/foundation/layering.md)、[Luau 宿主](../standards/luau.md) |
| `standards/event-driven.md` | [事件驱动](../standards/event-driven.md)、[Bevy 调度](../standards/bevy.md) |
| `standards/testing.md`、`validation-and-review.md`、`ci.md` | [测试](../standards/testing.md)、[验证与评审](../standards/validation-and-review.md)、[持续集成](../standards/ci.md) |

## Rust 工具代码迁移清单

| Caret 源文件 | 应移植并适配的能力 |
| --- | --- |
| `.cargo/config.toml`、`tests/src/main.rs`、`command.rs`、`paths.rs` | 单入口、进程执行、退出状态、工作目录与平台路径，归入 `xtask`。 |
| `tests/src/format.rs`、`lint.rs`、`layering.rs` | 只读/写入区分、Rust 检查、分层检查、无用依赖和错误定位，适配 Luau 与剧本校验。 |
| `tests/src/test_scope.rs`、`test_scope/tests.rs`、`.github/actions/changed-paths/action.yml` | Git 变更集合、Cargo 元数据、反向依赖闭包、可读计划、机器输出和路由自测。 |
| `tests/src/toolchain.rs`、工具供给相关的 `crates/caret-build` | 工具定位、固定版本、缓存、超时和锁，缩为 Rust 入口与 `.toolchain/`。 |
| `tests/src/coverage.rs`、`miri.rs`、`sanitize.rs`、`performance.rs`、`package.rs` 及 CI | 复用通用命令和验证思路，替换目标列表和产物格式，按本项目的可测构件逐步接入。 |

桌面编辑器、`.pa`、Qt/QML、C++/CXX、CMake/Ninja、GoogleTest SDK、Python/native 专用检查和图标资产属于来源项目。移植时以 Rust、Bevy 和 Luau 工作流为边界。适用的署名约定见[源码署名与移植来源](../standards/source-attribution.md)。
