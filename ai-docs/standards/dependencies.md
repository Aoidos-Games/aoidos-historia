# 依赖管理

## 版本基线与引入顺序

下表是 2026-12-03 核对的最新稳定版候选。`Cargo.lock`、平台 feature 和工具供给清单在首次使用时锁定并验证。Rust `1.100.1` 为日常工具链候选，MSRV 以实际锁文件和编译结果确定。[Rust 发布公告](https://blog.rust-lang.org/2026/11/27/Rust-1.100.1/)

| 阶段 | 直接依赖 | 约束与用途 |
| --- | --- | --- |
| 桌面骨架 | Bevy `0.20.1` | 仅 `historia-bevy`。关闭默认 feature，从 `std`、`bevy_winit`、`ui_bevy_render` 及所需平台后端的候选组合验证起步；按实际用到的窗口、状态和字体能力补齐。Bevy 此版本 MSRV 为 `1.97.1`，日常 Rust pin 与项目 MSRV 由可编译的 lockfile 验证。[Bevy 发布说明](https://bevy.org/news/bevy-0-20/)、[v0.20.1 Cargo 清单](https://github.com/bevyengine/bevy/blob/v0.20.1/Cargo.toml) |
| 领域模拟 | 标准库 | 整数时钟、`BinaryHeap`、领域 ID 和错误类型先落在 core。随机叙事需要时再引入可版本化 RNG，先验证跨平台序列和状态恢复。 |
| 剧本接入 | `mlua 0.12.3`、`serde 1.0.229`、`toml 1.2.3+spec-1.1.0` | `mlua` 首版只开 `luau`，单一执行上下文持有 VM。清单、世界和词表复用 TOML，脚本命令显式解码。[mlua](https://docs.rs/crate/mlua/0.12.3)、[Serde](https://docs.rs/crate/serde/1.0.229)、[TOML](https://docs.rs/crate/toml/1.2.3+spec-1.1.0) |
| 存档与工具供给 | `rusqlite 0.43.0`、`serde_json 1.0.154`、`sha2 0.11.3` | SQLite 用 `bundled` 保持三平台来源一致，版本化 DTO 和 Cargo 元数据复用 JSON，包内容与下载产物共用 SHA-256。按消费者出现的顺序引入。[rusqlite](https://docs.rs/crate/rusqlite/0.43.0)、[serde_json](https://docs.rs/crate/serde_json/1.0.154)、[sha2](https://docs.rs/crate/sha2/0.11.3) |
| 开发工具 | rustfmt、Clippy、StyLua `2.6.0`、Luau LSP CLI `1.70.1` | 前两项随 Rust。脚本工具从有 Luau 文件时启用，锁定后验证两者和嵌入 Luau 对同一夹具的行为。[StyLua](https://github.com/JohnnyMorganz/StyLua/releases/tag/v2.6.0)、[Luau LSP](https://github.com/JohnnyMorganz/luau-lsp/releases/tag/1.70.1) |

暂缓 3D/PBR、音频、游戏手柄和 Web 后端，避免为这些能力拉入整组 Bevy 默认 feature。`luau-jit`、`send`、脚本插件集成、Rapier、egui、rkyv、Fjall、文件监听、自定义 shader、第二套翻译库、外部异步执行器和通用 CLI 框架都由实际使用场景驱动。基准工具、覆盖率和动态检查单独进入开发管线。

命令分发、文件和路径、进程启动、计时、调度队列、基本集合与错误先用 `std`。稳定 ID 首版用种子输入或会话内计数管理，目录路径用注入的标准库路径类型。读取日期、自动识别平台目录、终端格式和析构清理出现真实需求时逐项评估。`std::hash::DefaultHasher` 的算法不保证随编译器稳定，持久化内容摘要继续使用 SHA-256。[Rust DefaultHasher](https://doc.rust-lang.org/std/hash/struct.DefaultHasher.html)

## 依赖准入与分层检查

- 先检查标准库和已引入的依赖能否覆盖需求。新增项登记实际消费者、可移除的旧依赖、许可证、MSRV、平台或本机库影响、启用 feature 和验收用例。只为组织源码时使用模块。对真实复用或编译边界再建立 crate。
- 仅在确有共享时在 workspace 集中版本，成员按用途把正常、开发、构建依赖放入对应表。第三方 API 类型留在适配器，公开契约使用领域类型。Workspace 允许边和自动检查见[分级依赖规范](layering.md)。
- 首次引入重型依赖或修改 feature 时，记录 `cargo tree --locked -e normal,build` 和 `cargo tree --locked -e features -i <crate>` 的关键变化。运行时、开发和不同目标分别核对。使用约束、许可或重复版本检查时先核实真实可达性，避免把正常的目标差异当问题。更新后从 Windows、Linux、macOS 的结果确认可构建，性能承诺以测量为准。

## 工具供给与主机前置

- 首次调用 Cargo 或 rustup 前，从父终端或 CI 设置 `CARGO_HOME` 和 `RUSTUP_HOME` 为仓库内 `.toolchain/cargo/` 与 `.toolchain/rustup/` 的绝对路径。宿主提供可启动的 rustup/Cargo 入口以及系统 SDK、链接器与原生系统库。外层工具的版本解析和依赖下载已经使用项目目录，Rust runner 启动后让子进程继续使用同一组路径。[Cargo 缓存](https://doc.rust-lang.org/cargo/guide/cargo-home.html)、[rustup 环境变量](https://rust-lang.github.io/rustup/environment-variables.html)
- 在已设置项目环境的终端运行规划中的 `cargo bootstrap`。Rust runner 可用 `cargo fetch --locked` 预取 workspace 依赖，用 `cargo install --locked --version <version> --root <staging>` 安装 Cargo 工具。Luau LSP CLI 走上游平台包与摘要校验。发布后的工具放 `.toolchain/tools/<name>/<asset-id>/`。[cargo fetch](https://doc.rust-lang.org/cargo/commands/cargo-fetch.html)、[cargo install](https://doc.rust-lang.org/cargo/commands/cargo-install.html)
- 工具版本、来源、平台和摘要固定在一份清单，核对兼容性后随任务更新。构建产物进 `target/`，下载缓存进 `.toolchain/`，最终桌面包只带运行所需内容。安装是显式维护动作，日常检查使用现成工具。
- 下载、重试与解包有总时限。并行安装用锁，检查摘要和必需文件，通过后原子发布。同一资产的缓存命中也验证版本与完整性，失败时报告确切工具和恢复方式。需要系统工具旁路时显式指定并报告版本；CI 使用锁定供给。
