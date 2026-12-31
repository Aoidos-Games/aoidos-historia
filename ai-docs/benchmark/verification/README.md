# 开发验证基准

| 报告 | 范围 |
| --- | --- |
| [CI、检查工具与测试优化](ci-and-tests.md) | 迁移 `yuki-xtask`、CI 缓存/触发调整、`workshop` 轮询与重复测试精简 |
| [Rust 编译缓存复测](rust-sccache.md) | 空构建目录的 `xtask` 与保留第三方产物的桌面工作区，按语言统计编译命中 |
| [CI 工具与桌面依赖缓存](ci-dependencies.md) | 托管下载量、调度器冷暖对照，以及桌面和 Luau 的解包与测试成本 |
