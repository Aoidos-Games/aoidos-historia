# Cargo 工具链

## Workspace

- 在根目录使用 Rust 2024、显式 `resolver = "3"`、共享 lint 和一份 `Cargo.lock`。用 `rust-toolchain.toml` 固定 Rust、rustfmt 和 Clippy。先验证默认工具链、目标系统和锁文件，再公布可支持的 MSRV。[Cargo resolver](https://doc.rust-lang.org/edition-guide/rust-2024/cargo-resolver.html)
- 工具层先以 `xtask` 作为 workspace 成员。接入桌面应用后，默认成员设为 `historia-bevy`，binary 名为 `aoidos-historia`，从根目录使用 `cargo run --locked`。全量检查显式写 `--workspace`。依赖供给和检查流程由 Rust 调度。
- 根 `.cargo/config.toml` 以别名分发到同一个 Rust `xtask`。Runner 使用 `std::process::Command` 和参数数组，从仓库根启动子进程并透传 stdout、stderr 和失败状态。路径用 `Path`，测试覆盖带空格和 Unicode 的路径。工具缺失、空测试范围、未知选项和执行失败给出可定位结果。[Cargo 配置和别名](https://doc.rust-lang.org/cargo/reference/config.html#alias)

## 规划入口

命令均从仓库根运行。首次运行前按[依赖供给规范](dependencies.md#工具供给与主机前置)设置本地缓存环境。对应的 crate、工具与 alias 接入后才可执行。

| 入口 | 语义 |
| --- | --- |
| `cargo bootstrap` | 用 Rust runner 统一安装项目工具，复用[锁定供给约定](dependencies.md#工具供给与主机前置)。 |
| `cargo format --check` | 只读运行 `cargo fmt --all -- --check` 及锁定的 StyLua。格式化工作树用显式的 `cargo format`。 |
| `cargo lint --check` | 运行 `cargo clippy --locked --workspace --all-targets -- -D warnings`、Luau 类型检查及分层检查，覆盖已经接入的工具。 |
| `cargo scenario check <path>` | 对指定目录执行与 App 同源的剧本校验。CI 检查全部内置包和正向夹具，负向夹具由测试断言预期诊断。 |
| `cargo test --locked --workspace` | 全量 Rust 与跨边界集成测试，通过嵌入 Luau 验证运行时行为。 |
| `cargo quality` | 以固定顺序聚合只读格式、lint、剧本校验和全量测试。依赖审计接入后使用同一审计策略。第一阶段仅启用已具备前置的检查。 |
| `cargo test-plan [--base <ref>]` | 打印按改动文件和反向依赖计算的检查计划。CI 消费同种机器可读结果。 |
| `cargo test-scope [--base <ref>]`、`cargo verify-changed [--base <ref>]` | 分别执行受影响测试及相应质量检查。完整验证仍从 `cargo quality` 进入。 |
| `cargo audit`、`cargo coverage`、`cargo ub-check`、`cargo performance`、`cargo historia-package` | 单独进入依赖审计、Rust 覆盖率、适合 Miri 的纯 Rust 目标、基准或桌面打包。按[持续集成](ci.md)成熟度接入。 |

增量计划默认以 `origin/main` 为基线，考虑提交差异、暂存、工作树与未跟踪文件。改 crate 时沿 Cargo 反向依赖扩展，改 Luau、词表和剧本时覆盖相应工具与集成用例，改根工具链与配置或无法判定范围时回退全量。只有明确识别的纯文档变更可以返回空测试计划。保留 `cargo fmt`、`cargo clippy`、`cargo miri` 等原生入口的含义；新增别名时检查是否覆盖外部 Cargo 子命令。
