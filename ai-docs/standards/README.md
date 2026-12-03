# 工程规范

这里维护工程约定和工具选型。产品契约见[架构索引](../architecture/README.md)，实现进度见[任务索引](../task-index.md)，移植对应关系见[参考项目](../research/README.md)。

| 工作 | 规范 |
| --- | --- |
| 选版本、加依赖、控制依赖图与工具供给 | [依赖管理](dependencies.md) |
| crate 分级、允许的依赖边和静态检查 | [分级依赖规范](layering.md) |
| 配置 workspace、CLI 入口和 Rust 调度器 | [Cargo 工具链](toolchain.md) |
| Rust 模块、类型、错误、路径与所有权 | [Rust](rust.md) |
| 注释、公共 API 文档和标记 | [注释规范](comments.md) |
| 单位、精度、范围和默认值 | [数值与单位](numeric-values.md) |
| 兼容、废弃与删除 | [代码生命周期](code-lifecycle.md) |
| 文件、生成产物和忽略规则 | [仓库文件](repository-hygiene.md) |
| 许可、移植来源和源码署名 | [源码署名](source-attribution.md) |
| 测试布局和执行 | [测试规范](testing.md) |
| 变更验证、分领域和独立评审 | [验证与评审](validation-and-review.md) |
| Git、分支、提交和 PR | [提交规范](commits.md) |
| 权威文档、拆分、合并与索引 | [文档规范](documentation.md) |
| 平台矩阵、缓存、覆盖率与打包 | [持续集成](ci.md) |
| ECS、调度、界面资源与 Bevy 测试 | [Bevy](bevy.md) |
| Luau 类型、格式化、回调与 Rust 宿主 | [Luau](luau.md) |
| 异步结果、事件与定时器 | [事件驱动与调度](event-driven.md) |
