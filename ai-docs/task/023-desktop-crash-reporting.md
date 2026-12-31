# 023 — 桌面端进程崩溃日志接入（`aoidos-platform/crash-reporting`）

- 状态：`implemented`
- 依赖：[022 — 接入组织基础库 `aoidos-kit` 并清理本地 L1 副本](022-adopt-aoidos-kit.md)

## 目标与范围

在桌面发布（[014 — 桌面打包与受控发布](014-desktop-release-delivery.md)）前，为 `historia-bevy` 启用 `aoidos-platform` 的可选 `crash-reporting` feature，在进程启动早期安装原生崩溃日志处理器（Unix POSIX 信号 + 回溯 / Windows SEH 顶层过滤器），记录 Bevy 图形驱动、Luau C++ 或 SQLite 边界触发的致命崩溃，并保留操作系统默认崩溃报告链路（macOS `.ips` / Windows WER）。

## 设计与实施

只在 `historia-bevy` 启用[平台库的可选能力](../standards/dependencies.md)。桌面主程序在解析参数、读完配置后安装处理器，再交给 Bevy。目录、回退行为与日志内容见[运行时诊断](../architecture/foundation/diagnostics.md#原生崩溃日志)。保留工作区 `unsafe_code = "forbid"`，不在应用里复制平台 FFI，也不提供触发崩溃的产品命令。

## 验收与验证

- [x] 在启动图形应用前可查询处理器预打开的路径。缺少缓存根、缓存目录不可写、两处都不可写时能正常进入应用回调。帮助、许可证、参数错误与无效配置均不安装。
- [x] 在 Windows、Linux 隔离子进程中核对原生处理器的日志、PID 与退出状态。
- [ ] macOS 同一原生子进程用例待在对应主机运行。
- [x] `cargo quality`、`cargo verify-changed --base origin/main` 与 `cargo dependency-audit` 通过。

| 环境或命令 | 预期 | 实际结果 |
| --- | --- | --- |
| Windows x86_64，Rust 1.101.0，质量与增量检查 | 既有测试、分层、格式、静态检查 | 各通过 369 次测试执行，桌面启动专项用例默认跳过。依赖审计四项通过 |
| `cargo tree --locked -p historia-bevy -e normal,build --depth 3` 分别指定 Windows MSVC 和 Linux GNU 目标，`-e features -i yuki-platform` | 由桌面层启用 | 通过 `aoidos-platform` 转发。Linux 复用已锁定 `libc 0.2.191`（MIT 或 Apache-2.0，Rust 1.65），Windows 不新增该边 |
| `cargo test --locked -p historia-bevy --bin aoidos-historia -- --ignored --exact crash_log::tests::desktop_startup` | 每次安装在新子进程内，借用测试回调代替图形窗口 | Windows 和 Fedora 43 WSL 各通过六个进程用例，包括四种路径以及 stderr 管道读端关闭时的两种失败路径 |
| 锁定的 [Yuki 平台测试](https://github.com/Yuki-Nagori/yuki-kit/blob/062d71e5af5fd088141829ed5a54e9a0571c85ff/crates/yuki-platform/src/crash.rs) | 日志首行、PID、stderr 与原始退出状态一致 | Windows x86_64 的 SEH `0xC0000005` 通过。Fedora 43 WSL x86_64 的 `SIGSEGV` 通过，另在临时副本使用本项目锁定的 `libc 0.2.191` 复验通过 |

桌面自动化仅在本地显式运行，不加入 CI。复验原生处理器时在工作区锁定的 `yuki-kit` 提交目录执行 `cargo test --locked -p yuki-platform --features crash-reporting --lib -- crash::tests::handler_logs_crash_and_preserves_exit --exact`，使用独立的构建目录与临时目录。上游锁文件使用 `libc 0.2.192`。两个正式仓库均保留原来的依赖版本。

## 结果与剩余项

主代理完成局部接入与启动测试。分领域只读检查由两名 `gpt-6.1-terra`（`medium`）分别核对启动与回退路径、依赖边界与测试隔离，未发现阻塞项。独立终审 `gpt-6.2-sol`（`medium`）补查了此前同一版本遗漏的 stderr 写入失败路径。用关闭读端的管道在 Windows、Linux 复现旧实现中断启动，改为忽略二次诊断写入错误后，用例均通过。同时根据上游源码补充 Unix 回溯可能阻塞的限制。终审再次核对完整差异，未发现剩余问题。

启动测试调用实际参数与配置处理路径，图形循环由无窗口回调替代。原生崩溃在平台库的专用子进程触发，未对运行中的游戏触发故障，未核实系统侧报告是否生成。
