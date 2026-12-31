# Rust 编译缓存复测

2026-12-31 在 Windows x64（Ryzen 7 9700X、MSVC）验证[任务 026](../../task/026-yuki-kit-sccache.md)。基线为 Historia `d2b92d1` 加本次改动，使用仓库锁文件、Rust 1.101.0 与 [yuki-kit 062d71e5 的 Action](https://github.com/Yuki-Nagori/yuki-kit/tree/062d71e5af5fd088141829ed5a54e9a0571c85ff/.github/actions/rust-sccache)。

## 复测条件

- 从工作流取出负载参数，用 Git Bash 在独立临时目录执行共享 Action 的配置、校验、启用和结束步骤。预置经过校验的 sccache 0.23.0 发布包。每轮结束时记录 `sccache --show-stats --stats-format json` 并停止服务。
- 依赖源码已预取。固定 `CARGO_NET_OFFLINE=true`、`CARGO_INCREMENTAL=0`、`CARGO_BUILD_JOBS=6` 和默认调试配置。各组独立使用对象目录，第二轮仅沿用同组第一轮的对象。
- 每组各做两对，分别在补充每周 Luau 缓存回归用例前后测量。只在同一对内比较。不可缓存的调用、链接和 Cargo 跳过的编译不计入命中率分母。本地未经过 Actions 快照上传、下载或解压，无法据此估算托管 CI 节时。

## 调度器测试

两轮分别将 `CARGO_TARGET_DIR` 指向全新的空目录，运行 `cargo test --locked --offline -p xtask`。对象池为 `headless`，上限 128 MiB。

| 对象目录 | Rust 命中 / 未命中 | C/C++ 命中 / 未命中 | 对象占用 | 第一对构建用时 | 第二对构建用时 |
| --- | --- | --- | --- | --- | --- |
| 空 | 0 / 53 | 0 / 74 | 56 MiB | 22.40 s | 25.42 s |
| 沿用上轮 | 45 / 8 | 74 / 0 | 75 MiB | 10.19 s | 12.26 s |

两对的命中数和占用一致，第一对每轮通过 56 项测试，第二对每轮通过 57 项。表中为 Cargo 报告的测试构建用时。缓存错误均为 0。每轮的 `Compilation failures = 1` 来自 `proc-macro2` 构建探测。服务日志显示稳定版编译器拒绝 `src/probe/proc_macro_span.rs` 中的夜间特性，Cargo 完成构建并正常退出。

## 保留第三方依赖的桌面工作区

用每周作业的 `cargo run --quiet --locked --package xtask -- test-rust --workspace` 在独立目录构建一次，准备第三方产物。丢弃准备阶段的对象池。对照的两轮均仿照 `rust-deps-cache`，在同一隔离目标目录里用 `cargo clean --offline --locked` 配合五个工作区包的 `--package` 参数，只清理第一方产物，再运行同一命令。对象池为 `desktop`，上限 256 MiB。

| 对象目录 | Rust 命中 / 未命中 | 对象占用 | 第一对命令用时 | 第二对命令用时 |
| --- | --- | --- | --- | --- |
| 空 | 0 / 7 | 17 MiB | 46.10 s | 44.28 s |
| 沿用上轮 | 7 / 0 | 17 MiB | 36.64 s | 38.80 s |

两对的命中数和占用一致。第一对每轮完成 329 次测试执行，第二对每轮 330 次，包含默认桌面、工坊和灰盒。均无 C/C++ 编译请求、缓存读写错误或编译失败。沿用缓存时仍有 18 次不可缓存的请求。计时包含 Cargo 调度、基准检查、编译、链接和测试，排除清理及缓存服务收尾。样本量小，操作系统文件缓存和并发负载也影响耗时，不能推断稳定加速比例。
