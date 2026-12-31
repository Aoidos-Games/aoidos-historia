# 依赖管理

## 版本基线与引入顺序

[日常工具链](../../rust-toolchain.toml)固定为 Rust `1.101.0`，包含 rustfmt 和 Clippy。产品 crate 的 MSRV 随锁文件和编译结果确定。

| 阶段 | 直接依赖 | 约束与用途 |
| --- | --- | --- |
| 桌面骨架 | Bevy `0.20.1` | 仅 `historia-bevy`，关闭默认 feature。使用 `std`、`bevy_winit`、`bevy_log`、`ui_bevy_render`、`bevy_ui_widgets`、`ui_picking`、`multi_threaded`。字体启用 `default_font`、`system_font_discovery` 和 `complex_script_segmentation`，Linux 额外开启 `x11`。该版本声明 MSRV 为 `1.97.1`。[Bevy 发布说明](https://bevy.org/news/bevy-0-20/)、[v0.20.1 Cargo 清单](https://github.com/bevyengine/bevy/blob/v0.20.1/Cargo.toml) |
| 独立 3D 灰盒 | Bevy `0.20.1`、`glam 0.33.12` | `graybox` 启用 `bevy_camera`、`bevy_light`、`bevy_mesh`、`bevy_pbr`、`tonemapping_luts`、`png` 及查找表所需的纯 Rust `zstd_rust`。UI 已提供资产、渲染与核心管线。灰盒通过 `aoidos-foundation` 使用与 Bevy 对齐的 glam 版本。glam 采用 MIT 或 Apache-2.0，沿用同一锁定实例及默认断言策略。[glam](https://docs.rs/crate/glam/0.33.12) · [坐标系与单位](../architecture/foundation/coordinates.md) |
| 桌面配置与日志 | `toml 1.2.3+spec-1.1.0`、`tracing 0.1.45` | 桌面设置复用剧本已有的 TOML `parse`、`serde` 和 `std` feature。Bevy 负责安装 subscriber，桌面模块通过 tracing 的 `std` 门面发出日志。[TOML](https://docs.rs/crate/toml/1.2.3) · [tracing](https://docs.rs/crate/tracing/0.1.45) |
| 领域模拟 | 标准库、可选 `serde 1.0.230` | 整数时钟、`BinaryHeap`、领域 ID 和版本化随机序列使用标准库。存档宿主启用 `checkpoint-serde`，只对可恢复 DTO 开放编解码。 |
| 剧本接入 | `mlua 0.12.3`、`serde 1.0.230`、`toml 1.2.3+spec-1.1.0` | `mlua` 首版只开 `luau`，单一执行上下文持有 VM。清单、世界和词表复用 TOML，脚本命令显式解码。[mlua](https://docs.rs/crate/mlua/0.12.3)、[Serde](https://docs.rs/crate/serde/1.0.230)、[TOML](https://docs.rs/crate/toml/1.2.3+spec-1.1.0) |
| 存档与工具供给 | `serde_json 1.0.157`、`sha2 0.11.3`、`rusqlite 0.44.0` | 存档用 JSON 编解码版本化 DTO，`historia-bevy` 使用 `bundled` 统一构建 SQLite，`serialize` 用于[显式恢复](../architecture/storage/lifecycle.md#版本与显式恢复)时在替换文件前生成完整数据库，关闭默认 feature 的 `sha2` 用于复核旧文件。`historia-luau` 用 SHA-256 计算已加载包的内容摘要。`xtask` 复用 JSON 与 SHA-256 处理元数据和工具下载。[rusqlite](https://docs.rs/crate/rusqlite/0.44.0) · [serde_json](https://github.com/serde-rs/json/releases/tag/v1.0.157) · [sha2](https://docs.rs/crate/sha2/0.11.3) |
| 开发工具 | rustfmt、Clippy、StyLua `2.6.0`、Luau LSP CLI `1.70.1`、`cargo-llvm-cov 0.9.1`、`nightly-2026-11-19` | 前两项随日常 Rust。StyLua 启用 `luau` feature。Luau LSP 使用发布 ZIP。覆盖率使用稳定版 LLVM 工具，Miri 和 AddressSanitizer 使用固定 nightly。[StyLua](https://github.com/JohnnyMorganz/StyLua/releases/tag/v2.6.0)、[Luau LSP](https://github.com/JohnnyMorganz/luau-lsp/releases/tag/1.70.1)、[cargo-llvm-cov](https://github.com/taiki-e/cargo-llvm-cov) |
| Luau 夹具运行覆盖率 | Luau CLI `0.740` | `cargo luau-coverage` 按需获取相应平台的官方 ZIP，以 `--coverage` 收集解释执行的行覆盖率。[Luau 0.740](https://github.com/luau-lang/luau/releases/tag/0.740) |
| Rust 依赖审计 | cargo-deny `0.22.3` | `cargo dependency-audit` 按需使用锁文件安装。此独立工具可按 MIT 或 Apache-2.0 使用，要求 Rust 1.95.0。仓库的 `deny.toml` 覆盖三平台依赖的公告、许可证和来源。[cargo-deny](https://github.com/EmbarkStudios/cargo-deny/tree/0.22.3) |

[工作区清单](../../Cargo.toml)统一锁定两个仓库各自的完整提交和包版本。`aoidos-foundation` 与 `aoidos-platform` 同源，后者使用的 `yuki-platform` 与工作区直接引用的 `yuki-platform`、`yuki-xtask`、`yuki-perf` 同源。升级时先合入上游，再更新这里的提交、[共享 Actions](ci.md) 与锁文件，运行 [分层检查](layering.md#新增依赖与持续检查) 核对直接和传递来源。L2 到 L4 只在开发依赖中直接使用 `yuki-platform` 的暂存能力，不开启额外 feature。

`historia-bevy` 通过 `aoidos-platform/crash-reporting` 复用 `yuki-platform` 的[进程级崩溃处理器](../architecture/foundation/diagnostics.md#原生崩溃日志)。仅桌面包声明此 feature，Unix 复用已锁定的 `libc 0.2.191`，Windows 不增加系统库包。其他产品 crate 无需直接启用。

`xtask` 使用 `serde_json` 的默认 `std` 支持读取 Cargo 和 LLVM 元数据。工程调度与暂存目录复用 Apache-2.0 的 `yuki-xtask`、`yuki-platform`。工具供给额外开启 `yuki-xtask/download`，用关闭默认 feature 的 `sha2` 校验下载和工具二进制。打包工具额外开启 `yuki-platform/file-publication`，用同一文件系统上的无覆盖重命名提交[桌面便携包](desktop-packaging.md)。工具复用锁定的 `rustix 1.1.6`（Linux 和 macOS）与 `windows-sys 0.61.2`（Windows），默认游戏依赖树保持不变。CI 的 [sccache](ci.md#rust-编译缓存)由共享 Action 供给，不要求开发者安装。

桌面交付清单由 `xtask` 直接复用已锁定的 `serde 1.0.230` 和 [`semver 1.0.28`](https://docs.rs/semver/1.0.28/semver/struct.Version.html)。前者沿用 `derive` 与默认 feature，按[严格字段契约](https://serde.rs/container-attrs.html#deny_unknown_fields)读写 JSON。后者使用默认 `std` 解析版本标签。两者均可按 MIT 或 Apache-2.0 使用，声明 MSRV 分别为 1.71 和 1.68，无新本机库。

路径冲突比较使用 [`unicode-normalization 0.1.26`](https://github.com/unicode-rs/unicode-normalization/tree/16c9597b73ec5b6b8ed55f4249a5ac854892544c) 的 NFC 迭代器。Rust 标准库提供大小写转换。该库关闭默认 feature，复用锁定的 `tinyvec 1.13.3` 的 `alloc` 能力。声明 MSRV 为 1.36，许可为 `(MIT OR Apache-2.0) AND Unicode-3.0`，无新增本机依赖。[冷编译对照](../task/045-desktop-candidate-verification.md#结果与剩余项)中还测试了复用桌面排版依赖 ICU 的方案。选择独立 NFC 库可以减少通用工具需要编译的包。

[模拟规模基准](../benchmark/scenario/simulation-scale.md)由 `xtask` 直接依赖 `historia-core/checkpoint-serde`，复用领域 DTO 和已锁定的 `serde_json`。仅工程工具使用 Apache-2.0 的 [`yuki-perf`](https://github.com/Yuki-Nagori/yuki-kit/tree/062d71e5af5fd088141829ed5a54e9a0571c85ff/crates/yuki-perf)，它只依赖标准库，无额外 feature。作用域计时和预热批次复用该库，单次意图分位数沿用本仓 `Instant` 样本。

`historia-luau` 使用 `serde` 的 `derive` 与 TOML 的 `parse`、`serde`、`std` 读取清单、世界和词表。`mlua` 的 `luau` feature 编译内置 Luau C++ 源码，宿主需提供 C++ 编译器。Bevy、Serde 和 TOML 可用 MIT 或 Apache-2.0，mlua 与 Luau 使用 MIT，`rusqlite` 使用 MIT，SQLite 随 `bundled` 编译。

PBR 只用于独立的灰盒入口。默认桌面依赖树由分层检查核对。完整 3D feature 集、glTF 导入、音频、游戏手柄和 Web 后端继续暂缓。工坊在后台轮询打开的手写包，复用同一个包读取器和摘要，无额外文件监听依赖。基准、覆盖率和动态检查单独进入开发管线。

用 `cargo tree --locked -p historia-bevy -e normal,build --target all` 核对默认桌面，再追加 `--features graybox` 对照。灰盒增加 `aoidos-foundation`、`bevy_pbr`、`bevy_mikktspace`、`ktx2` 和 `ruzstd`。工作区仍只解析一个 `glam 0.33.12` 和一个 Bevy `0.20.1`。

命令分发、文件和路径、进程启动、计时、调度队列、基本集合与错误先用 `std`。稳定 ID 首版用种子输入或会话内计数管理，目录路径用注入的标准库路径类型。读取日期、自动识别平台目录、终端格式和析构清理出现真实需求时逐项评估。`std::hash::DefaultHasher` 的算法不保证随编译器稳定，持久化内容摘要继续使用 SHA-256。[Rust DefaultHasher](https://doc.rust-lang.org/std/hash/struct.DefaultHasher.html)

## 依赖准入与分层检查

- 先检查标准库和已引入的依赖能否覆盖需求。新增项登记实际消费者、可移除的旧依赖、许可证、MSRV、平台或本机库影响、启用 feature 和验收用例。只为组织源码时使用模块。对真实复用或编译边界再建立 crate。
- 仅在确有共享时在 workspace 集中版本，成员按用途把正常、开发、构建依赖放入对应表。第三方 API 类型留在适配器，公开契约使用领域类型。Workspace 允许边和自动检查见[分级依赖规范](layering.md)。
- 首次引入重型依赖或修改 feature 时，记录 `cargo tree --locked -e normal,build` 和 `cargo tree --locked -e features -i <crate>` 的关键变化。运行时、开发和不同目标分别核对。使用约束、许可或重复版本检查时先核实真实可达性，避免把正常的目标差异当问题。更新后从 Windows、Linux、macOS 的结果确认可构建，性能承诺以测量为准。

## 工具供给与主机前置

- 首次调用 Cargo 或 rustup 前，从父终端或 CI 设置 `CARGO_HOME` 和 `RUSTUP_HOME` 为仓库内 `.toolchain/cargo/` 与 `.toolchain/rustup/` 的绝对路径。宿主提供 rustup/Cargo 入口、系统 SDK、链接器与 Curl。Linux、macOS 使用 `unzip` 读取工具 ZIP，Windows 使用系统 `tar.exe`。Rust runner 继承同一组路径用于子进程。[Cargo 缓存](https://doc.rust-lang.org/cargo/guide/cargo-home.html)、[rustup 环境变量](https://rust-lang.github.io/rustup/environment-variables.html)
- Linux 上构建 Bevy 桌面工作区时，系统字体发现通过 `pkg-config` 查找 Fontconfig。在 Ubuntu 24.04 安装 `pkg-config` 和 `libfontconfig-dev`。CI 的 Linux 质量检查与 Rust 覆盖率作业会准备这组依赖。[Ubuntu Fontconfig 开发包](https://packages.ubuntu.com/noble/libfontconfig-dev)
- `cargo bootstrap` 打印版本，预取锁定的 workspace 依赖，安装 StyLua 和 Luau LSP。Cargo 工具以 `cargo install --locked --version =<version> --root <staging>` 安装，Luau LSP 从上游平台包获取并校验摘要。发布后的工具放 `.toolchain/tools/<name>/<asset-id>/`。[cargo fetch](https://doc.rust-lang.org/cargo/commands/cargo-fetch.html)、[cargo install](https://doc.rust-lang.org/cargo/commands/cargo-install.html)
- 工具版本、来源、平台和摘要固定在一份清单，核对兼容性后随任务更新。构建产物进 `target/`，下载缓存进 `.toolchain/`，最终桌面包只带运行所需内容。安装是显式维护动作，日常检查使用现成工具。
- 下载、重试与解包有总时限。并行安装用锁，校验摘要和版本后原子发布暂存目录。每次尝试使用独立暂存目录，调度器意外退出后可安全重试。读取缓存时再次验证二进制摘要与版本。`cargo bootstrap` 可重建失效的脚本工具安装，`cargo coverage` 和 `cargo luau-coverage` 分别供给覆盖率工具。

从仓库根设置 Bash 或 Zsh 会话。

```sh
export CARGO_HOME="$PWD/.toolchain/cargo"
export RUSTUP_HOME="$PWD/.toolchain/rustup"
cargo bootstrap
cargo quality
```

PowerShell 使用以下设置。

```powershell
$env:CARGO_HOME = Join-Path $PWD.Path '.toolchain/cargo'
$env:RUSTUP_HOME = Join-Path $PWD.Path '.toolchain/rustup'
cargo bootstrap
if ($LASTEXITCODE -eq 0) { cargo quality }
```
