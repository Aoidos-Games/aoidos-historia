# 性能基准

基准报告按模块归档，文件名使用主题名，省略任务编号。

| 模块 | 测量范围 | 代表输入 |
| --- | --- | --- |
| [开发验证](verification/README.md) | 单元测试、CI 变更规划、工具缓存、Miri 隔离与去重前后对比 | `xtask`、`historia-core`/`luau`/`workshop`、`ci.yml` 与 `weekly.yml` |
| [剧本运行](scenario/README.md) | 整包校验、Luau VM 装配、固定路线推进与[模拟规模基准](scenario/simulation-scale.md) | [场景批量加载与重复装配](scenario/scene-loading.md) |

按模块维护摘要，每组对照单列报告。记录日期、版本、平台、输入、参数、复测方法、样本量、统计口径、正确性与限制。同组固定输入、版本、参数与计时范围，只改变被测因素。
