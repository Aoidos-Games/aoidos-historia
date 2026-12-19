# 025 — 存档与剧本包 schema v2 升级及 API v4

- 状态：`done`
- 依赖：[020 — 历史锚点运行时与土伦叙事首片](020-historical-anchor-runtime.md)
- 来源：PR #51（提交 `b6f49c1`），对应议题 #41、#42、#44（G1 + G7）及 #56 补录

## 目标与范围

补录 PR #51 的破坏性格式升级与 API v4 契约记录，确保任务索引、设计文档与代码状态一致：

- 存档结构升级（#41）：SQLite `user_version` 升至 `2`（随 `save_meta` 新增 `scenario_scene`）。
- 剧本包结构升级（#42）：包 `SCHEMA_VERSION` 升至 `2`，场景目录布局包与夹具同步更新。
- 核心模拟与 API v4（#44）：新增条件组合子 `Condition::Any` / `Condition::Not` 与整数事实增减命令 `Command::AdjustFact`。

## 受影响的契约

- [保存、读档与兼容性](../architecture/storage/lifecycle.md)：SQLite 结构版本 `2`，快照格式版本与规则版本保持 `1`。
- [包格式](../architecture/scenarios/package-format.md#条件规则与随机池)：`schema_version = 2` 接受 `api_version` `1`、`2`、`3`、`4`；API v4 支持 `any`（非空数组）和 `not`（单条件），最大嵌套深度 `MAX_CONDITION_DEPTH = 16`。
- [脚本协议](../architecture/scenarios/script-api.md)：API v4 增加 `AdjustFact`，同步 `crates/historia-luau/types/historia.d.luau` 与契约夹具。

## 成功与失败路径

- **存档 v2 兼容**：不含 `scenario_scene` 的旧 SQLite v1 存档直接返回 `StorageError::Unsupported` 并保留原文件，不做自动迁移。
- **包 schema v2 兼容**：`Manifest::parse` 在反序列化字段前预检 `schema_version`，旧平铺 v1 包直接返回 `PackageError::Version` 并附带迁移提示（覆盖负向夹具 `tests/luau/fixtures/negative/packages/legacy-flat-schema-1/`）。
- **`any` / `not` 条件校验**：拒绝空的 `any` 数组及超过 16 层的嵌套。
- **`AdjustFact` 执行与保护**：仅接受整型事实，使用 `checked_add` 检测溢出并支持事务回滚；在 `crates/historia-luau/src/anchors.rs` 中禁止写入受管锚点状态事实。

## 验证结果

以下验证记录来自提交 `b6f49c1`（PR #51 合并时执行）：

| 命令 | 验证范围 | 结果 |
| --- | --- | --- |
| `cargo quality` | 全仓格式、lint、剧本校验、默认与全部桌面 feature 测试 | 通过 |
| `cargo lint layering --check` | 核对跨层依赖边 | 通过 |
| 独立只读 `brooks-review` 终审 | 全量变更评审（修复 `MAX_CONDITION_DEPTH` 重复定义与诊断上下文丢失后复跑） | 95/100 通过 |

## 说明与剩余项

- 当前内置剧本尚未使用 API v4（`scenarios/napoleon` 为 `api_version = 3`，`scenarios/verification` 为 `api_version = 2`），现有 API v4 覆盖来自单元测试和夹具。
- `crates/historia-workshop/src/workshop/fixtures/schema-1-package/` 保留的是 `editor_schema = 1` 模板夹具，其包 `schema_version` 已升至 `2`。
