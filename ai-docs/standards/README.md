# 工程规范

这里维护工程约定和工具选型。产品契约见[架构索引](../architecture/README.md)，实现进度见[任务索引](../task-index.md)，移植对应关系见[参考项目](../research/README.md)。

| 工作 | 规范 |
| --- | --- |
| 选版本、加依赖、控制依赖图与工具供给 | [依赖管理](dependencies.md) |
| crate 分级、模块内边界与静态检查 | [分级依赖规范](layering.md) |
| 配置 workspace、CLI 入口和 Rust 调度器 | [Cargo 工具链](toolchain.md) |
| Rust 模块、模型边界、数值单位、错误与生命周期 | [Rust](rust.md) |
| 注释、公共 API 文档、兼容标记与源码署名 | [注释、契约与源码署名](comments.md) |
| ECS、调度顺序、单向交接、异步轮询与 Bevy 测试 | [Bevy](bevy.md) |
| Luau 类型、格式化、回调与 Rust 宿主 | [Luau](luau.md) |
| 测试布局、断言质量、Miri 门控与覆盖率基准 | [测试规范](testing.md) |
| 变更分级、分领域检查与独立评审 | [验证与评审](validation-and-review.md) |
| Git、分支、提交、PR 与钩子 | [提交规范](commits.md) |
| 仓库文件、产物忽略与文档维护 | [仓库文件与文档维护](repository.md) |
| 平台矩阵、缓存、覆盖率与诊断 | [持续集成](ci.md) |
| 桌面归档、清单和许可 | [桌面便携包](desktop-packaging.md) |
