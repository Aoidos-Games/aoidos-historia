# 提交与分支规范

一个提交对应一个可验证的行为或改动。提交需包括使它成立的源码、测试、配置、锁文件、文档和任务更新。部分暂存时单独核对暂存内容。替换功能时检查清理项和兼容例外。第三方移植提交按[源码署名与移植来源](comments.md#源码署名与移植来源)写明来源仓库、路径与固定提交。

## 提交消息

```text
<type>(<scope>): <可核对的行为>

说明触发条件、结果和必要取舍。

Task: NNN（无对应任务时写“无（原因）”，例如“无（日常健康度巡检重构）”）
Validation: 检查命令、结果或未执行原因
Cleanup: 删除项或无
Compat: 无，或例外标记和删除条件
```

`type` 用 `feat`、`fix`、`refactor`、`cleanup`、`build`、`test`、`docs`、`ci`、`chore` 或 `revert`。`scope` 用实际模块，例如 `core`、`luau`、`storage`、`workspace` 或 `toolchain`。破坏已有接口时在冒号前加 `!`，正文说明受影响的调用方及迁移方式。

## 分支与合并

1. 核对当前状态、目标任务和依赖。实现、构建、依赖或配置变更使用 `yuki/<scope>` 工作分支。
2. 对当前完整差异执行[验证与评审](validation-and-review.md)。提交前检查暂存范围与仓库产物。
3. 取得对应授权后提交、推送或创建 PR。调用 `gh` 前核对认证、仓库、目标分支和编号。本地验证及独立评审证据随 PR 说明。
4. 代码和配置必须等待对应 CI 检查（含受触发时的 Miri、AddressSanitizer、分层与 Luau 检查）全部通过后再合并。纯文档以链接及差异审查为准；分支保护要求额外检查时遵守仓库设置。评审与 CI 结果不授予合并权限。
5. 若独立工作要按单元回退，保持对应的提交和 PR 边界。合并获授权后再同步 `main` 并清理本地和远端已合并分支，遇到未提交改动或未合并分支先保全数据。

## 本地 Git hooks

按[依赖供给规范](dependencies.md#工具供给与主机前置)运行 `cargo bootstrap`，再执行 `cargo hooks install`。安装器编译 `.githooks/hooks.rs`，把本机可执行文件安装到 `.githooks/` 并设置当前仓库的 `core.hooksPath`。更新 hook 后重新运行该命令。

- `pre-commit` 在当前分支为 `main` 时拒绝提交。
- `pre-push` 执行现有的 `cargo format --check`，有格式问题时终止推送。
