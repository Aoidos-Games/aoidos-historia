# 性能基准

查一次操作要等多久，先选与操作相符的测量范围。复测命令、固定输入、样本量和限制见各报告。

| 要核对的问题 | 报告 |
| --- | --- |
| 打开剧本时，校验和装配各花多少时间 | [《小镇来信》基线](scenario/ferry-baseline.md) · [批量加载与字节码复用](scenario/scene-loading.md) |
| 事实、规则与纪事增加后，一次推进花多少时间 | [模拟规模与单意图耗时](scenario/simulation-scale.md) · [撤销日志](scenario/intent-undo.md) · [Luau 上下文缓存](scenario/luau-context.md) · [条件规则索引](scenario/trigger-index.md) |
| 前台要做多少工作，多久能看到模拟结果 | [专用模拟线程](scenario/simulation-thread.md)分别计量前台工作、空轮询和请求往返。无窗口测量无法给出渲染帧率 |
| 检查与编译时间花在哪里 | [检查与测试](verification/ci-and-tests.md) · [Rust 编译缓存](verification/rust-sccache.md) · [CI 依赖缓存](verification/ci-dependencies.md) |

[剧本运行](scenario/README.md)和[开发验证](verification/README.md)分别维护报告清单。`cargo performance` 只在本地按需运行，选项见 [Cargo 入口](../standards/toolchain.md#cargo-入口)。托管作业的耗时来自已有 CI 日志。

报告按主题命名，省略任务编号。每组对照单列报告，记录日期、版本、平台、输入、参数、复测方法、样本量、统计口径、正确性与限制。同组固定输入、版本、参数与计时范围，只改变被测因素。
