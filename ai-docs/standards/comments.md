# 注释、契约与源码署名

第一方 Rust 和 Luau 的解释性注释、文档注释与示例说明统一使用中文。命令名、字段、API、类型和路径使用原有标识符。保留移植注释的技术事实和来源，名称随代码一同调整。

## 文件与公开 API

- Rust 遵循 rustdoc 写法。使用内部文档注释 `//!` 说明 crate 或模块，使用附加到条目上的 `///` 写公共 API 文档，普通实现注释用 `//`。公开文档首段简要说明用途，按需提供 `# Examples` 示例和 doctest，尽量使用可校验的 crate 内链接。[Rust 注释语法](https://doc.rust-lang.org/reference/comments.html)、[rustdoc 编写指南](https://doc.rust-lang.org/rustdoc/how-to-write-documentation.html)
- Luau 使用官方语法，普通解释用 `--`，确需多行时可用 `--[[...]]`。入口和关键模块在文件头 `--!strict` 后概述职责，使用 Luau 类型标注表达数据结构。剧本 API 的声明与发布文档说明事件形状、可选字段、单位、命令和失败语义。[Luau 语法](https://luau.org/syntax/)、[Luau 类型检查](https://luau.org/typecheck/)、[Lua 词法约定](https://www.lua.org/manual/5.1/manual.html#2.1)
- Rust 公共 API 写必要的 `# Errors`、`# Panics`、`# Safety`。允许的 unsafe 块写 `// SAFETY:`，说明每个危险前提因何成立。Bevy 系统若依赖调度顺序或延迟命令可见性，在注册位置说明依赖原因。
- 线程、所有权、路径根、ID 有效期、事务提交点、快照语义和范围限制写在拥有契约的接口附近。调用方链接或直接使用契约，避免逐层复述。
- 自动生成和第三方文件保留各自注释。

## 待办和兼容标记

计划中的工作用 `TODO(task NNN): 原因，完成条件`，编号必须已登记。影响当前任务验收的问题留在 task 的剩余项中。临时兼容用[生命周期与兼容清理](rust.md#生命周期与兼容清理)的 `COMPAT(task NNN; remove-task MMM): 适用范围和原因`，记录确切触发版本和删除条件。

## 源码署名与移植来源

- 仓库采用 [Apache License 2.0](../../LICENSE)，Cargo workspace 使用 SPDX 标识符 `Apache-2.0`。测试、基准和生成物保留自身现有归属，批量署名调整与行为改动分开。
- Caret 和 game-TBD 是维护者自有仓库。复用这两个仓库的第一方内容时，沿用本项目的常规注释和提交规范。若复用内容含第三方代码或资产，继续按其许可处理。
- 移植或改写第三方文件时，保留适用的许可证和原版权声明。在来源块登记原仓库 URL、文件路径、固定提交、许可和实质修改，并更新所需的 NOTICE。只参考设计的实现可在调研与任务记录出处。第三方字体、图片和资源各自记录适用的许可与归属。
