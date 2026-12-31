# CI 工具与桌面依赖缓存

2026-12-31 UTC。核对[任务 048](../../task/048-ci-tools-cache.md)的缓存拆分。本文测量 `rust-deps-cache` 打包的第三方编译产物。按编译请求复用的对象池另见 [sccache 复测](rust-sccache.md)，现行读写边界见[持续集成](../../standards/ci.md#缓存边界)。

## 托管作业的开销

[PR #88 的格式作业](https://github.com/Aoidos-Games/aoidos-historia/actions/runs/53032733366/job/164213316803)和[桌面测试](https://github.com/Aoidos-Games/aoidos-historia/actions/runs/53032733366/job/164213316819)都精确命中同一份 `ci-check` 缓存，各下载 1,343,558,095 字节。恢复步骤分别用 44、49 秒，后续格式检查和桌面测试分别用 8、37 秒。桌面测试还从独立的 256 MiB 对象池命中 37/38 次 Rust 编译请求。

[上一轮主分支](https://github.com/Aoidos-Games/aoidos-historia/actions/runs/53028856152)的格式和调度器测试各花 44 秒恢复依赖，工作本身分别用 9 和 18 秒。没有恢复这份缓存的路径选择用了 35 秒，Miri 首次通过 `xtask` 查询工具链缓存信息也用了 35 秒。各项取作业步骤起止时刻，不含排队时间，不能将并发作业耗时相加当作整个 CI 的节时。

[PR #86 合入后](https://github.com/Aoidos-Games/aoidos-historia/actions/runs/53025786692)，锁定依赖变化，五个包的测试作业都恢复了前缀匹配的对象池。四个非桌面包合计命中 359/374 次 Rust 编译请求，桌面包命中 0/768 次。五个作业均未报告缓存读写错误。桌面包仍需要已构建的第三方依赖。

## 本机对照

在 Fedora 43 WSL x86_64 用 `e7d5b1cb` 的归档、Rust 1.101.0、已预取的锁定依赖，固定 `CARGO_NET_OFFLINE=true`、`CARGO_INCREMENTAL=0`、`CARGO_BUILD_JOBS=4`。下表用 `dev`、`test` 的 `debug=2`。每个命令从独立的空目标目录开始。步骤如下。

1. 用 `cargo run --quiet --locked -p xtask -- test-plan --ci` 读取单行 `crates/historia-core/src/lib.rs` 生成工具依赖。另一组用同一入口运行 `test-rust '["historia-bevy"]'` 生成桌面依赖。
2. 对各自目标目录，按[锁定的 Action](https://github.com/Yuki-Nagori/yuki-kit/blob/062d71e5af5fd088141829ed5a54e9a0571c85ff/.github/actions/rust-deps-cache/action.yml)从 `cargo metadata --locked --no-deps --format-version 1` 取得工作区包名，拼成一次 `cargo clean --offline --locked` 的多个 `--package` 参数。只打包存在的 `debug/.fingerprint`、`debug/build`、`debug/deps`，用 Python `tarfile` 的 Zstandard 三级压缩。
3. 计时包含本地解包和命令执行。源码下载、准备初始缓存、归档、对象服务启停及网络传输均不计。首组禁用编译包装器，按有缓存、空、空、有缓存的顺序各做两轮，后两轮反转命令次序。工具依赖归档 76,781,307 字节。四次路径选择输出逐字节相同，所有测试命令成功。

| 输入 | 空目录两次，秒 | 恢复工具缓存两次，秒 |
| --- | --- | --- |
| `test-plan --ci` | 42.826、35.504 | 6.218、5.086 |
| `test-rust '["historia-core"]'` | 49.193、43.222 | 7.441、5.730 |
| `cargo test --locked -p xtask` | 33.894、51.761 | 11.328、10.708 |

第二组使用校验过的 sccache 0.23.0，每次独立启动服务。桌面两轮各自先空目录构建，随后沿用该轮的 256 MiB 对象池并恢复桌面依赖。每次通过 191 项。`historia-luau` 每次使用新的 128 MiB 对象池，先恢复桌面依赖，再用另一个新目录恢复工具依赖。每次通过 96 项。

| 输入 | 第一轮，秒 | 第二轮，秒 |
| --- | --- | --- |
| 桌面空目录 | 316.625 | 377.879 |
| 桌面恢复本组依赖与对象池 | 48.325 | 72.179 |
| Luau 恢复桌面依赖 | 16.883 解包 + 37.964 测试 | 21.866 解包 + 50.609 测试 |
| Luau 恢复工具依赖 | 0.582 解包 + 49.672 测试 | 0.900 解包 + 50.571 测试 |

两轮桌面依赖归档分别为 1,360,612,751、1,360,604,574 字节。工具依赖分别为 76,777,977、76,786,970 字节，压缩后减少约 94%。轻量作业可能需要多编译部分依赖。桌面对照同时恢复了依赖与对象池，不能分摊两者的收益。各组测试使用本机临时目录，有并发构建和文件缓存干扰。托管结果另列如下。

另按相反顺序交替试验 `debug=2` 和 `line-tables-only`。后者的桌面归档约 1.05 GB，两次空目录构建分别用 429.545、397.909 秒。缩小调试信息会影响排查能力，本次保留默认调试配置。

## 合并后的托管复测

[拆分缓存的 PR](https://github.com/Aoidos-Games/aoidos-historia/actions/runs/53037108662/job/164227354315) 首次运行，五个读取 `ci-tools` 的作业均未命中。[主分支的路径选择](https://github.com/Aoidos-Games/aoidos-historia/actions/runs/53037893557/job/164229903118) 未命中工具依赖，计算计划用 36 秒，保存依赖用 4 秒。同轮格式检查、调度器测试、Miri 和 ASan 四个作业均精确命中这份 74,573,442 字节的归档，恢复分别耗时 3、1、1、3 秒。[主分支全仓测试](https://github.com/Aoidos-Games/aoidos-historia/actions/runs/53037893557/job/164230720767) 仍命中 1,343,558,095 字节的 `ci-check`。两组使用相同的构建输入摘要，按缓存分组隔离。

| 普通 Ubuntu 作业 | [PR #89](https://github.com/Aoidos-Games/aoidos-historia/actions/runs/53037108662) 未命中 | [PR #90](https://github.com/Aoidos-Games/aoidos-historia/actions/runs/53038907993) 命中 |
| --- | --- | --- |
| 路径选择 | 0 + 27 | 3 + 6 |
| 格式检查 | 1 + 38 | 1 + 3 |
| `xtask` 测试 | 0 + 20 | 2 + 14 |
| Miri 查询隔离工具链缓存 | 0 + 30 | 1 + 4 |

每格为「恢复 `rust-deps-cache` + 对应命令」的秒数。计时精度为秒，0 表示该步骤在同一秒内开始和结束。Miri 行只含准备阶段的查询。调度器测试另有对象池，格式检查选定的文件也不同。两次运行选择的包和文件不同，机器负载也可能不同，表中数据只用于核实实际复用和各步骤开销。

[PR #90 的路径选择](https://github.com/Aoidos-Games/aoidos-historia/actions/runs/53038907993/job/164233238181) 命中了上一次主分支发布的完整键，格式检查、调度器测试、Miri 和 ASan 也都恢复了同一份归档。[桌面包测试](https://github.com/Aoidos-Games/aoidos-historia/actions/runs/53038907993/job/164233436683) 仍恢复原来的 `ci-check`，耗时 47 秒。与拆分前的格式作业相比，工具作业单次恢复的依赖下载量减少约 94%。
