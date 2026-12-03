# 仓库协作指南

《往事录》是通过剧本包加载背景和事件的人物经历模拟器。Rust 管理模拟状态，Luau 编排剧本，Bevy 提供桌面交互和呈现。当前实现状态见[任务索引](ai-docs/task-index.md)。

| 工作 | 入口 |
| --- | --- |
| 产品行为、领域状态和依赖方向 | [架构总览](ai-docs/architecture/README.md) |
| 依赖版本、工作区和静态检查 | [工程规范](ai-docs/standards/README.md) |
| 新 crate、跨层接口和依赖边 | [分级依赖规范](ai-docs/standards/layering.md) |
| 实施、验证与独立评审 | [验证与评审](ai-docs/standards/validation-and-review.md) |
| 编写 Rust、Bevy、Luau 或公共接口 | [Rust](ai-docs/standards/rust.md)、[Bevy](ai-docs/standards/bevy.md)、[Luau](ai-docs/standards/luau.md)、[注释](ai-docs/standards/comments.md) |
| 提交、PR 与合并 | [提交规范](ai-docs/standards/commits.md) |
| 新任务与验收记录 | [任务索引](ai-docs/task-index.md)、[任务模板](ai-docs/task/_template.md) |
| 查找旧项目设计和代码出处 | [参考项目](ai-docs/research/README.md) |

- 补充或扩展文档前，先查索引和相关篇目，找到该主题的权威文档。架构维护产品契约，规范维护版本和工具约定，任务记录进度和验证，调研记录来源。技术事实优先引用与锁定版本匹配的官方资料。
- 发现重复内容时，先核对并合并到权威文档，删掉重复段落，其他位置保留必要的摘要并链接到原处。遇到相互冲突的描述，先依据实现、已记录的决策或上游文档核实，再同步受影响的引用。
- 文档长到难以定位或维护时，按主题或契约拆成专题页。原入口保留简短总览和索引，同时更新所有受影响的相对链接。
- 新任务使用 `ai-docs/task/NNN-kebab-case.md` 并登记在索引，采用下一个未使用的编号。任务记录受影响的契约、成功与失败路径、已运行的检查和结果。
- 代码任务中能独立实施的模块应并行分工。主代理先定接口、验收和文件归属，再按[验证与评审](ai-docs/standards/validation-and-review.md)委派实现、集成和评审。三个阶段的推理强度均为 `high`。
- 如果 `brooks-review` 技能可用，最终独立评审使用该技能。
- 第一方 Rust 和 Luau 的解释性注释与文档注释用中文，命令、类型、API 和路径保留原标识符。具体写法见[注释规范](ai-docs/standards/comments.md)。
- 模拟层通过领域意图、事件和命令改变状态。相关改动遵循[模拟规范](ai-docs/architecture/simulation/README.md)的提交顺序和确定性约定。
- 新增或升级依赖时按[依赖管理](ai-docs/standards/dependencies.md)核对标准库、已有依赖和启用的 feature。Rust、Luau 与数据验证复用[工具链](ai-docs/standards/toolchain.md)的 Cargo 入口。
- 移植前从[参考项目](ai-docs/research/README.md)定位原文件，核对版本和适用许可证。新剧本从自有或许可明确的占位资源开始。
