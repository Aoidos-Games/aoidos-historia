# Cargo 工具链

## Workspace

- 在根目录使用 Rust 2024、显式 `resolver = "3"`、共享 lint 和一份 `Cargo.lock`。用 `rust-toolchain.toml` 固定 Rust、rustfmt 和 Clippy。先验证默认工具链、目标系统和锁文件，再公布可支持的 MSRV。[Cargo resolver](https://doc.rust-lang.org/edition-guide/rust-2024/cargo-resolver.html)
- 默认成员是 `historia-bevy`，binary 名为 `aoidos-historia`，从根目录使用 `cargo run --locked`。全量检查显式写 `--workspace`。依赖供给和检查流程由 Rust 调度。
- 根 `.cargo/config.toml` 以别名分发到同一个 Rust `xtask`。Runner 使用 `std::process::Command` 和参数数组，从仓库根启动子进程并透传 stdout、stderr 和失败状态。路径用 `Path`，测试覆盖带空格和 Unicode 的路径。工具缺失、空测试范围、未知选项和执行失败给出可定位结果。[Cargo 配置和别名](https://doc.rust-lang.org/cargo/reference/config.html#alias)

## Cargo 入口

命令均从仓库根运行。首次运行前按[依赖供给规范](dependencies.md#工具供给与主机前置)设置本地缓存环境，再执行 `cargo bootstrap`。当前入口如下。

| 入口 | 语义 |
| --- | --- |
| `cargo bootstrap` | 用 Rust runner 统一安装项目工具，复用[锁定供给约定](dependencies.md#工具供给与主机前置)。 |
| `cargo format --check` | 只读运行 `cargo fmt --all -- --check` 及锁定的 StyLua。格式化工作树用显式的 `cargo format`。 |
| `cargo lint --check` | 检查分层，再运行 `cargo clippy --locked --workspace --all-targets -- -D warnings` 与 Luau 类型检查。Workspace Rust 警告及 Luau 源码 lint 警告均使检查失败。 |
| `cargo scenario check <path>` | 对指定目录执行与桌面应用同源的包校验与脚本入口装配。 |
| `cargo test --locked --workspace` | 运行全量 Rust 测试，并通过嵌入 Luau 验证运行时行为。 |
| `cargo quality` | 依次运行只读格式、lint、内置和正向夹具的包校验、全量 Rust 测试及预期失败的 Luau 夹具。 |
| `cargo ub-check` | 使用固定 nightly 的 Miri 检查 `historia-core` 与 `xtask` 的纯 Rust 单元测试。需要宿主进程或文件锁的测试仍由原生入口运行。 |
| `cargo sanitize` | 使用固定 nightly 的 AddressSanitizer 运行 `historia-core`、`historia-luau` 和 `xtask` 的测试，包含实际 Luau 回调。Nightly 在 Linux x64 执行。 |
| `cargo coverage` | 使用锁定的 `cargo-llvm-cov` 生成 Rust 覆盖率基线，报告写入 `target/rust-coverage/`。 |
| `cargo luau-coverage` | 执行工具链正向夹具和嵌入 VM 的内置剧本用例。报告写入 `target/luau-coverage/`，有效可执行行覆盖率低于 85% 时失败。 |
| `cargo dependency-audit` | 按需安装锁定的 cargo-deny，对 `Cargo.lock` 执行 RustSec 公告、许可证、依赖约束和来源检查。 |
| `cargo hooks install` | 编译并启用[本地 Git hooks](commits.md#本地-git-hooks)。 |

Luau 检查读取 `scenarios/` 与 `tests/luau/fixtures/` 的 `.luau` 脚本。负向夹具放在 `tests/luau/fixtures/negative/`，由 `cargo quality` 中的检查与测试核对预期结果。Luau LSP 加载 `crates/historia-luau/types/historia.d.luau` 并开启 `LuauSolverV2`，使声明支持只读字段。

从仓库根目录打开 VS Code 时，[工作区设置](../../.vscode/settings.json)加载同一份 Luau 声明。仓库使用 standard 平台，关闭 Rojo 源映射和 Roblox Studio 插件。其他编辑器需要为 Luau LSP 配置该声明文件和新求解器。[Luau LSP 编辑器设置](https://github.com/JohnnyMorganz/luau-lsp/tree/1.70.1/editors/code)

以下入口随对应产物接入。

| 入口 | 语义 |
| --- | --- |
| `cargo test-plan [--base <ref>]` | 打印按改动文件和反向依赖计算的检查计划。CI 消费同种机器可读结果。 |
| `cargo test-scope [--base <ref>]`、`cargo verify-changed [--base <ref>]` | 分别执行受影响测试及相应质量检查。完整验证仍从 `cargo quality` 进入。 |
| `cargo performance`、`cargo historia-package` | 单独进入基准或桌面打包。按[持续集成](ci.md)成熟度接入。 |

增量计划默认以 `origin/main` 为基线，考虑提交差异、暂存、工作树与未跟踪文件。改 crate 时沿 Cargo 反向依赖扩展，改 Luau、词表和剧本时覆盖相应工具与集成用例，改根工具链与配置或无法判定范围时回退全量。只有明确识别的纯文档变更可以返回空测试计划。保留 `cargo fmt`、`cargo clippy`、`cargo miri` 等原生入口的含义；新增别名时检查是否覆盖外部 Cargo 子命令。
