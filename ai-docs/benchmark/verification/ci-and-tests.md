# CI、检查工具与测试优化

- 日期：2026-12-20
- 平台：macOS ARM64 / Rust `1.100.1`
- 依赖版本：`aoidos-kit` `c873ef88fa177018340c0022f6386b0d2dccd56d`、`yuki-kit` `91ad94673447dcf4463fb9b5e417443d4750df52`

## 变更项

| 类别 | 优化前 | 优化后 | 预期/实测收益 |
| --- | --- | --- | --- |
| 分层检查 | `layering::check` 重复执行 2 次 `cargo metadata` | 复用同一次 `load_resolved_locked` 解析出的 `workspace` | 每次检查减少 1 次完整元数据解析 |
| CI `changes` 作业 | 恢复完整 `rust-deps-cache`（`ci-check`） | 移除依赖缓存恢复 | 缩短 PR 首个作业启动等待 |
| CI `env` | 未设置 `CARGO_INCREMENTAL` | 全局设置 `CARGO_INCREMENTAL: "0"` | 避免 CI 无效增量元数据读写与膨胀缓存 |
| CI `miri` | 共享 rustup 目录、PR 跑完整 `MiriMode::Full`、无缓存 | `cargo provision --miri --cache-info` 隔离缓存 nightly + PR `--isolated --quick` | 复用工具链缓存并显著缩短 PR Miri 耗时 |
| 定时全量工作流 | 每日 `nightly.yml` 跑三平台全量 + 4 项诊断 | 改为每周 `weekly.yml`（`cron: "23 17 * * 0"`） | 降低非必要的每日三平台 CI 消耗 |
| `workshop/tests.rs` | `update_until` 使用 `5ms` 轮询睡眠（约 24 处调用） | 改为 `1ms` 轮询睡眠 | 减少桌面工坊异步测试等待损耗 |
| `test_scope/tests.rs` | `local_changed_paths` 单独调用 `init` + 3× `config` + `branch -M` | 改用 `git init -b main` + `git -c` | 减少 4 次 `git` 子进程启动 |
| 与 `aoidos-kit` 重复测试 | `config/tests.rs` 与 `scenario_source/tests.rs` 重复测全套平台目录 XDG/相对路径矩阵 | 仅保留 `config.toml` / `scenarios` 路径后缀冒烟断言 | 消除重复维护 |

## 本机测试耗时对比

| 命令 | 优化前 | 优化后 | 说明 |
| --- | --- | --- | --- |
| `cargo test --offline --locked -p historia-core -p historia-luau -p historia-workshop --quiet` | `real 14.20s`（冷编译 + 139 项测试） | `real 0.55s`（热编译 + 139 项测试，测试本体 0.20s） | 首次含 `aoidos-kit` 新提交编译；热运行仅 0.55s |
| `cargo test --offline --locked -p xtask --quiet -- layering::tests` | `real 0.34s`（4/4） | `real 1.69s`（重编 `xtask` + 4/4，测试本体 0.00s） | 含 `main.rs`/`layering.rs` 变更后的重编译 |
| `cargo clippy --offline -p historia-core -p historia-luau -p historia-workshop -p xtask --all-targets -- -D warnings` | — | `0.75s`（零警告） | 改动后复验 |

> 限制说明：本机沙箱未预置 `aoidos-historia/.toolchain/cargo` 下的最新 git checkout，远端 CI 的冷/热对比与 `cargo-deny`、`Miri --isolated --quick` 耗时待 PR #运行后补录。

## 待跟进的已知问题（审计发现）

- `crates/xtask/src/tools.rs` 使用 `<version>-<os>-<arch>` / `<version>-<sha256>` 目录并写入二进制 SHA-256 到 `.complete`，而 `yuki-kit` 的 `cargo-tool-cache` `layout=marked` 期望 `.toolchain/tools/$TOOL/$version` 且 `.complete` 等于 `$version`。后续需对齐目录与 `.complete` 约定以恢复 `stylua`/`luau-lsp`/`luau` 的 CI 缓存命中。
