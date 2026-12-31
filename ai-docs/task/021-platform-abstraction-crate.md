# 021 — L1 跨平台基础层 `aoidos-platform`

- 状态：`done`
- 依赖：[016](016-reusable-engine-boundaries.md)

[PR #57](https://github.com/Aoidos-Games/aoidos-historia/pull/57) 已在[任务索引](../task-index.md#桌面基础与平台适配)中将本项记为 `done`。下文保留最初的仓库内实现与验证范围。移除本地副本的记录见[任务 022](022-adopt-aoidos-kit.md)。

## 目标

将分散在 L2–L5 各 crate 中的 Windows / macOS / Linux 差异收敛为纯标准库、零外部依赖的 L1 crate `aoidos-platform`，从类型与基础工具层消除路径分隔符、符号链接边界、行尾格式和系统标准目录的重复实现与跨平台漂移。

## 范围与受影响契约

- 新增 `crates/aoidos-platform`（L1，独立元数据、`unsafe_code = "forbid"`）：
  - `path`：`PortablePath` 与 `display_portable_path`，强制逻辑相对路径使用 `/`，拒绝 `\`、`:`、控制字符、绝对路径和 `..`。
  - `fs`：`canonical_directory`、`contained_path`、`same_canonical_path`、`exists_without_following`。
  - `text`：`normalize_line_endings`（CRLF / CR → LF，纯 LF 零分配借用）。
  - `dirs`：`config_dir` / `data_dir` 与可注入环境的 `config_dir_for` / `data_dir_for`。
- 同步 [分级依赖规范](../standards/layering.md)、[架构分层](../architecture/foundation/layering.md)、根 `Cargo.toml` 与 `xtask` 分层检查白名单。
- 迁移消费者：`historia-luau`、`historia-workshop`、`historia-bevy`、`xtask` 与集成测试夹具。

## 成功与失败路径

- 成功：
  - `PortablePath::parse` / `from_relative_path` 与 `display_portable_path` 在 Windows / Unix 上统一输出 `/` 分隔路径；
  - `ScriptError::technical_detail` 与 `Display` 跨平台一致输出 `scenes/...`；
  - 目录包含、规范路径比较、换行规范化与三端标准目录解析在各消费层复用单一实现且不引入任何第三方依赖。
- 失败：
  - 含 `\`、`:`、控制字符、绝对前缀或 `..` 的路径被 `PortablePath` 拒绝；
  - 符号链接越出根目录被 `contained_path` 拒绝；
  - 非绝对环境变量路径被 `config_dir_for` / `data_dir_for` 忽略或返回 `None`。

## 验证与评审

- 独立只读评审（`brooks-review`）：审查全部工作区改动后给出 2 条 Warning 与 3 条 Suggestion，已全部修复：
  1. `PortablePath::from_relative_path` 补齐对 `\` 与 `:` 的段校验，与 `parse` 保持一致不变量；
  2. `display_portable_path` 保留 `..` 与绝对前缀，避免诊断路径失真；
  3. `PackageFiles::normalized_path` 透传 `PortablePathError`，L1 平台错误文案移除上层 `"package"` 措辞；
  4. `path.rs` 补全拒绝分支精确断言以及 `join_to`、`FromStr`、`from_relative_path`（含 Unix `\` 与非 UTF-8）回归单测；
  5. `dirs.rs` 测试改用纯内存绝对路径常量，消除对宿主 `temp_dir` 的依赖以兼容 Miri。
- 实跑验证：全仓 `cargo quality` 退出码 0（格式、分层、Clippy、Luau、剧本校验、workspace 测试、`historia-bevy --all-features`、负向夹具）。
- 首次验证未包含 Windows runner 实跑，当时计划推送后通过 GitHub Actions 复验。
