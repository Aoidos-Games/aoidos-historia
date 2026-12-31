# Caret 通用规范与 Rust 调度器

参考版本为本地 Caret `ab76628d7b49`（基础工程规范与工具链）与 `3fb646b3c436`（CI 路径分类、分域拆分与本地 composite actions）。入口沿用根 `AGENTS.md`、板块 `README.md`、`standards/`、`research/`、`task/` 与 `task-index.md`，按下表落到《往事录》的权威篇目。

| Caret 通用来源 | 往事录的落点 |
| --- | --- |
| `standards/documentation.md`、`commits.md`、`task-index.md` | [文档维护](../standards/repository.md#文档维护)、[提交规范](../standards/commits.md)、[任务状态约定](../task-index.md#状态约定) |
| `standards/baseline.md`、`dependency-acquisition.md`、`cargo.md` | [依赖管理](../standards/dependencies.md)、[Cargo 工具链](../standards/toolchain.md) |
| `standards/rust.md`、`comments.md`、`numeric-values.md` | [Rust](../standards/rust.md)、[注释](../standards/comments.md)、[数值](../standards/rust.md#数值单位与边界) |
| `standards/code-lifecycle.md`、`source-attribution.md`、`repository-hygiene.md` | [生命周期](../standards/rust.md#生命周期与兼容清理)、[署名](../standards/comments.md#源码署名与移植来源)、[仓库文件](../standards/repository.md#仓库文件与产物) |
| `standards/layering.md`、`layering/rust.md`、`layering/dependency-graphs.md`、`ffi.md` | [分级依赖](../standards/layering.md)、[模块分层](../architecture/foundation/layering.md)、[Luau 宿主](../standards/luau.md) |
| `standards/event-driven.md` | [异步与 Bevy 调度](../standards/bevy.md#系统顺序消息与异步调度) |
| `standards/testing.md`、`validation-and-review.md`、`ci.md` | [测试](../standards/testing.md)、[验证与评审](../standards/validation-and-review.md)、[持续集成](../standards/ci.md) |

## Rust 工具代码迁移清单

| Caret 源文件 | 应移植并适配的能力 |
| --- | --- |
| `.cargo/config.toml`、`tests/src/main.rs`、`command.rs`、`paths.rs` | 单入口、进程执行、退出状态、工作目录与平台路径，归入 `xtask`。 |
| `tests/src/format.rs`、`lint.rs`、`layering.rs` | 只读/写入区分、Rust 检查、分层检查、无用依赖和错误定位，适配 Luau 与剧本校验。 |
| `tests/src/test_scope.rs`、`test_scope/tests.rs`、`.github/actions/changed-paths/action.yml` | Git 变更集合、Cargo 元数据、反向依赖闭包、可读计划、机器输出和路由自测。 |
| `tests/src/toolchain.rs`、工具供给相关的 `crates/caret-build` | 工具定位、固定版本、缓存、超时和锁，缩为 Rust 入口与 `.toolchain/`。 |
| `tests/src/coverage.rs`、`miri.rs`、`sanitize.rs`、`performance.rs`、`package.rs` 及 CI | 复用通用命令和验证思路，替换目标列表和产物格式，按本项目的可测构件逐步接入。 |

桌面编辑器、`.pa`、Qt/QML、C++/CXX、CMake/Ninja、GoogleTest SDK、Python/native 专用检查和图标资产属于来源项目。移植时以 Rust、Bevy 和 Luau 工作流为边界。适用的署名约定见[源码署名与移植来源](../standards/comments.md#源码署名与移植来源)。

## Rust 编译缓存

对照 Caret `d132ce4000748bc0428de87adbcb884a83373f40`（Apache-2.0）的 [caret-sccache](https://github.com/VibeSTEM/caret/tree/d132ce4000748bc0428de87adbcb884a83373f40/.github/actions/caret-sccache) 与 [CI 接入](https://github.com/VibeSTEM/caret/blob/d132ce4000748bc0428de87adbcb884a83373f40/.github/workflows/ci.yml)。可复用的做法是把工具安装、第三方构建产物和编译对象分开，按负载选择有容量上限的快照，并区分快照恢复与编译命中。

[yuki-kit 的共享实现](https://github.com/Yuki-Nagori/yuki-kit/tree/062d71e5af5fd088141829ed5a54e9a0571c85ff/.github/actions/rust-sccache)已包含工具校验和发布限制。《往事录》直接调用该 Action，按是否构建 Bevy 区分负载。这里没有 `caret_ffi` 的合并静态库，保留默认包装器即可。实际作业范围见[持续集成](../standards/ci.md#rust-编译缓存)。
