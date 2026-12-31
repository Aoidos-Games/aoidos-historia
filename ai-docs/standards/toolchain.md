# Cargo 工具链

## Workspace

- 在根目录使用 Rust 2024、显式 `resolver = "3"`、共享 lint 和一份 `Cargo.lock`。用 `rust-toolchain.toml` 固定 Rust、rustfmt 和 Clippy。先验证默认工具链、目标系统和锁文件，再公布可支持的 MSRV。[Cargo resolver](https://doc.rust-lang.org/edition-guide/rust-2024/cargo-resolver.html)
- 默认成员是 `historia-bevy`，binary 名为 `aoidos-historia`，从根目录使用 `cargo run --locked`。创作入口见[工坊](../architecture/scenarios/workshop.md)。全量检查显式写 `--workspace`。依赖供给和检查流程由 Rust 调度。
- 根 `.cargo/config.toml` 以别名分发到同一个 Rust `xtask`。Runner 使用 `std::process::Command` 和参数数组，从仓库根启动子进程并透传 stdout、stderr 和失败状态。路径用 `Path`，测试覆盖带空格和 Unicode 的路径。工具缺失、空测试范围、未知选项和执行失败给出可定位结果。[Cargo 配置和别名](https://doc.rust-lang.org/cargo/reference/config.html#alias)

## Cargo 入口

命令均从仓库根运行。首次运行前按[依赖供给规范](dependencies.md#工具供给与主机前置)设置本地缓存环境，再执行 `cargo bootstrap`。当前入口如下。

| 入口 | 语义 |
| --- | --- |
| `cargo bootstrap [all\|stylua\|luau-lsp]` | 用 Rust runner 统一安装全部或指定脚本工具，复用[锁定供给约定](dependencies.md#工具供给与主机前置)。 |
| `cargo format [--check] [--changed]` | 只读或就地运行 `cargo fmt` 与 StyLua；`--changed` 仅检查变更包与变更 `.luau` 源码。 |
| `cargo lint [clippy\|luau\|layering\|scenarios\|negative-luau] --check [--changed\|--package <crate>]` | 分域或全量运行分层、Clippy、Luau 类型检查、剧本包校验与负向夹具。Clippy 检查选中包的所有目标（`--package <crate>` 限单包 Clippy），涉及桌面时追加全量桌面 feature 配置。 |
| `cargo scenario check <path>` | 对指定目录执行与桌面应用同源的包校验，并装配每一个已声明场景的脚本入口。 |
| `cargo scenario run <path> [--scene <场景>] [--seed <整数>] [--choice <选项 ID>]... [--expect-ending <词条键>]` | 用正式会话无窗口试跑一个场景。省略 `--scene` 时打开 `default_scene`。输出包含摘要、实际种子、完整选择序列、事件和停止状态的 JSON。执行失败、排程提前耗尽或结局断言失败时返回非零状态。 |
| `cargo test --locked --workspace` | 运行默认配置的 workspace Rust 测试，含独立工坊与嵌入 Luau 测试。 |
| `cargo test --locked -p historia-bevy --features workshop` | 运行启用工坊的桌面包常规测试。跨页面的[本地桌面流程](testing.md#本地桌面流程)需显式选择。 |
| `cargo test --locked -p historia-bevy --all-features` | 运行全部桌面功能的常规测试，包含工坊和灰盒的空间触发与适配。 |
| `cargo quality` | 运行只读格式、lint、内置和正向夹具的包校验，以及默认 workspace 和全部桌面 feature 下的 Rust 测试。 |
| `cargo test-plan [--ci \| --base <ref>]` | 打印按改动文件和反向依赖计算的检查计划；`--ci` 从标准输入读取路径并输出 CI 变量。 |
| `cargo test-scope [l1\|l2\|all] [--base <ref>]` | 执行直接受影响（`l1`）、反向消费者（`l2`）或合并范围（`all`）的测试与受影响剧本验证。 |
| `cargo verify-changed [--base <ref>]` | 对当前工作树变更依次执行增量格式、增量静态检查、受影响测试及钩子构建验证。Miri 与 AddressSanitizer 使用下方独立入口。 |
| `cargo ub-check [--isolated] [--quick] [--packages=<包名列表>]` | 默认用固定 nightly 的 Miri 检查 `historia-core` 库和 `xtask` 二进制的纯 Rust 单测。`--isolated` 使用项目隔离工具链。`--quick` 设置 `YUKI_MIRI_SMALL=1`，当前用例未读取该标志。需要宿主进程或文件锁的用例仍由原生入口运行。 |
| `cargo sanitize [--packages=<包名列表>]` | 使用固定 nightly 的 AddressSanitizer 运行 `historia-core`、`historia-luau`、`historia-workshop` 和 `xtask` 的测试，包含实际 Luau 回调。按变更触发的 CI 和每周诊断在 Linux x64 执行。 |
| `cargo coverage` | 使用锁定的 `cargo-llvm-cov` 生成 Rust 覆盖率基线，覆盖启用工坊的桌面，报告写入 `target/rust-coverage/`。 |
| `cargo luau-coverage` | 执行工具链正向夹具和嵌入 VM 的内置剧本用例。报告写入 `target/luau-coverage/`，有效可执行行覆盖率低于 85% 时失败。 |
| `cargo performance [--samples <次数>] [--scale <档位>]` | 本地按需运行锁定的 release 基准。保留 `verification` 包与 `letter` 场景的校验、首次装配、字节码复用和两条走法。默认另测小、中两档，用 `--scale none` 仅跑原路线。`--help` 列出逐项覆盖参数。计时与[规模夹具](../benchmark/scenario/simulation-scale.md)不进入 CI。 |
| `cargo historia-package [build] [--source <完整提交>] [--out <新目录>]` | 生成[本机桌面便携包](desktop-packaging.md)和独立清单。默认仅供本地演练，指定主分支提交时检查候选来源。 |
| `cargo historia-package verify`、`collect`、`verify-set` | [离线复核](desktop-packaging.md#离线复核)下载的原始交付与解包树，生成或复验三平台汇总清单。用 `cargo historia-package --help` 查看完整参数。 |
| `cargo dependency-audit` | 按需安装锁定的 cargo-deny，对全 feature 下的锁定依赖执行 RustSec 公告、许可证、依赖约束和来源检查。 |
| `cargo hooks install` | 编译并启用[本地 Git hooks](commits.md#本地-git-hooks)。 |

Luau 检查（StyLua 与 Luau LSP）同时读取 `scenarios/`、`tests/luau/fixtures/` 与 `crates/historia-workshop/src/workshop/` 下的 `.luau` 脚本（排除 `.d.luau` 声明与负向夹具）。负向夹具放在 `tests/luau/fixtures/negative/`，由 `cargo quality` 中的检查与测试核对预期结果。Luau LSP 加载 `crates/historia-luau/types/historia.d.luau` 并开启 `LuauSolverV2`，使声明支持只读字段。

从仓库根目录打开 VS Code 时，[工作区设置](../../.vscode/settings.json)加载同一份 Luau 声明。仓库使用 standard 平台，关闭 Rojo 源映射和 Roblox Studio 插件。其他编辑器需要为 Luau LSP 配置该声明文件和新求解器。[Luau LSP 编辑器设置](https://github.com/JohnnyMorganz/luau-lsp/tree/1.70.1/editors/code)

诊断命令省略 `--packages` 时运行全部登记目标。用逗号选择子集，例如 `cargo ub-check --isolated --packages=historia-core` 或 `cargo sanitize --packages=historia-luau,historia-workshop`。空项、重复项、未登记的包和重复选项在启动诊断工具前报错。[持续集成](ci.md)说明 PR 怎样从变更计划选包。

增量计划默认以 `origin/main` 为基线，考虑提交差异、暂存、工作树与未跟踪文件。改 crate 时沿 Cargo 反向依赖扩展，改 Luau、词表和剧本时覆盖相应工具与集成用例，改根工具链与配置或无法判定范围时回退全量。`--ci` 模式下只有明确识别的纯文档变更可以返回空测试计划；本地工作树相对基线无改动时同样返回空计划。保留 `cargo fmt`、`cargo clippy`、`cargo miri` 等原生入口的含义；新增别名时检查是否覆盖外部 Cargo 子命令。
