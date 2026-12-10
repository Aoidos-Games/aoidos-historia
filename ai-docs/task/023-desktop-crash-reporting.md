# 023 — 桌面端进程崩溃日志接入（`aoidos-platform/crash-reporting`）

- 状态：`planned`
- 依赖：[022 — 接入组织基础库 `aoidos-kit` 并清理本地 L1 副本](022-adopt-aoidos-kit.md)

## 目标与范围

在桌面发布（[014 — 桌面打包与受控发布](014-desktop-release-delivery.md)）前，为 `historia-bevy` 启用 `aoidos-platform` 的可选 `crash-reporting` feature，在进程启动早期安装原生崩溃日志处理器（Unix POSIX 信号 + 回溯 / Windows SEH 顶层过滤器），记录 Bevy 图形驱动、Luau C++ 或 SQLite 边界触发的致命崩溃，并保留操作系统默认崩溃报告链路（macOS `.ips` / Windows WER）。

## 设计与实施

- `crates/historia-bevy/Cargo.toml` 为 `aoidos-platform` 启用 `features = ["crash-reporting"]`（其余 crate 继续保持默认零依赖）。
- `crates/historia-bevy/src/main.rs` 在解析参数后、启动 Bevy 之前调用 `aoidos_platform::crash::install_crash_handler`，日志目录默认落入 `aoidos_platform::cache_dir("aoidos-historia")/crashes`（不可用时回退空串使用系统临时目录），应用标识固定为 `"aoidos-historia"`。
- `--help`、`--licenses` 等即时退出路径不创建崩溃日志文件。

## 验收与验证

- [ ] 启动正常游戏后可查询 `crash_log_path()` 且不会影响常规退出与日志输出。
- [ ] 子进程受控崩溃回归测试在 Linux / macOS / Windows 均写出含信号/SEH 码与 PID 的崩溃日志并保持原始退出信号/状态码。
- [ ] 全仓 `cargo quality` 与 `cargo dependency-audit` 通过。

| 环境或命令 | 预期 | 实际结果 |
| --- | --- | --- |
| 待实施后补充 | 退出码 0 | 未执行 |

## 结果与剩余项

待 022 合并后、014 桌面发版前实施。
