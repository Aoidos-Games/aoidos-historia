# 运行时诊断

## 常规日志与界面

桌面组合根显式配置 Bevy `LogPlugin`，由它安装进程唯一的 tracing subscriber。Rust 适配模块通过 `tracing` 门面记录缺词条、字体注册、设备与宿主错误。正常情况下，诊断输出到 stderr。日志过滤由 `LogPlugin` 和 `RUST_LOG` 管理。

界面展示当前语言的应用诊断，路径、标识符和解释器细节可按原样引用。缺词条使用包和词条键标识，宿主对每个键记录一次。命令行用法、许可证、启动参数错误及机器读取的冒烟结果沿用各自的 stdout 或 stderr 契约。图形前置失败须在 subscriber 尚未安装时仍给出可用的启动诊断。

`historia-core` 通过结构化错误和已返回事件提供诊断。进程 subscriber 由调用方持有。暂缓在模拟内增加 tracing span，等到需要观察排程或回滚时再在对应边界引入门面。日志开关、输出位置和订阅器均不参与模拟提交或确定性重放。

## 原生崩溃日志

`aoidos-historia` 在参数和配置检查成功后、进入 Bevy 之前安装 [Kit 的原生处理器](https://github.com/Yuki-Nagori/yuki-kit/blob/062d71e5af5fd088141829ed5a54e9a0571c85ff/crates/yuki-platform/src/crash.rs)。`--help`、`-h`、`--licenses`、无效参数和配置读取失败均提前退出，不创建崩溃日志。独立灰盒入口不安装此处理器。

处理器预先打开 `aoidos-historia-crash-<PID>.log`，因此正常启动也可能留下空文件，复用进程号时以追加方式打开。默认位置由 `aoidos_platform::cache_dir` 决定。

| 系统 | 目录 |
| --- | --- |
| Windows | `%LOCALAPPDATA%\aoidos-historia\Cache\crashes` |
| Linux | `$XDG_CACHE_HOME/aoidos-historia/crashes`，未指定绝对路径时使用 `$HOME/.cache/aoidos-historia/crashes` |
| macOS | `$HOME/Library/Caches/aoidos-historia/crashes` |

缓存根缺失、路径无法表示为 UTF-8 或创建失败时，使用系统临时目录。创建失败时尝试向 stderr 报告。即使诊断写入失败，仍继续尝试回退或启动应用。日志路径可在安装后通过 `aoidos_platform::crash::crash_log_path()` 查询。

原生处理器独立于 tracing 和 Rust panic 钩子。触发时尽力向日志及 stderr 写出信号或 Windows SEH 码和 PID。Unix 还会尝试回溯，再恢复默认处置并重发信号，Windows 继续由系统处理异常。如果故障发生在分配器内部，Unix 回溯可能缺失或阻塞。阻塞时无法保证执行到信号重发。应用不会主动上传日志。平台测试方法和验收边界见[桌面基础与平台适配](../../task-index.md#桌面基础与平台适配)中的进程崩溃日志记录。
