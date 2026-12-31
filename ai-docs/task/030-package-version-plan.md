# 030 — 统一下次升级计划和旧包迁移指引

- 状态：`done`
- 依赖：[025](025-api-v4-and-schema-v2.md)、[029](029-save-slot-recovery.md)

## 目标与范围

落实 [#52 的 D1 至 D4](https://github.com/Aoidos-Games/aoidos-historia/issues/52#issuecomment-8253585101)。保留历史原文，已将版本更正补充到 [#45](https://github.com/Aoidos-Games/aoidos-historia/issues/45#issuecomment-8253598699)、[#46](https://github.com/Aoidos-Games/aoidos-historia/issues/46#issuecomment-8253600038)、[#47](https://github.com/Aoidos-Games/aoidos-historia/issues/47#issuecomment-8253601390)、[#48](https://github.com/Aoidos-Games/aoidos-historia/issues/48#issuecomment-8253603065)、[#49](https://github.com/Aoidos-Games/aoidos-historia/issues/49#issuecomment-8253604513)，替代 #45 的旧 D8。运行时仍使用现有包与存档格式。

## 设计与实施

[升级计划](../architecture/scenarios/version-plan.md)统一记录版本与切换条件。加载器的 `PackageError::schema_migration_guide` 只为较旧的清单格式给出[旧包迁移](../architecture/scenarios/package-format.md#旧包迁移)网址，命令行和桌面共用。API 不匹配、未来格式和普通解析错误保留各自的诊断。实际切换时再更新加载器、工坊、剧本内容及存档读写。

## 验收与验证

- [x] 不改变可读取的包、API 或存档版本。包格式 3、SQLite 结构 3 和 API 5 均留到切换 PR。
- [x] 旧包的版本错误优先于缺失新字段的错误。迁移失败时仍能保留原件。
- [x] 命令行和三语界面覆盖 1 到 2、1 到 3 和 2 到 3，以及未来版本和 API 错误。目标 3 仅构造错误值，不接受格式 3 的真实包。

| 环境或命令 | 预期 | 实际结果 |
| --- | --- | --- |
| Windows，`cargo scenario check` 分别检查 `legacy-flat-schema-1` 和 `incompatible` 负例 | 均拒绝，仅较旧的格式附迁移路径 | 格式 1 和 99 均报告目标版本 2，只有前者附完整网址 |
| 按文档将旧包复制至临时目录并迁移，运行 `cargo scenario check <副本>` 与 `cargo scenario run <副本> --seed 7 --expect-ending entry.start` | 可选默认场景并执行原脚本 | 通过。`main` 在第 0 分钟提交 `start` 并以 `entry.start` 结束 |
| 从 `c8d3e458` 导出 `verification` 和 `napoleon` | 已有场景目录的格式 1 包无需重排 | 确认两包收到完整迁移网址，副本仅改清单格式号后 `ferry`、`letter`、`toulon` 均通过校验 |
| Fedora 43 WSL，包格式单元测试、两类旧包加载和三语错误测试 | 高低版本和 API 诊断均正确 | 五项通过 |
| `cargo quality` 与 `cargo verify-changed --base origin/main` | 全量和受影响检查均通过 | Windows 上最终分别通过 373 和 330 次测试执行。变更文档 59 处相对链接与锚点检查通过 |

## 结果与剩余项

两名实施代理 `gpt-6-luna`（`medium`）分别处理包诊断、桌面三语及对应测试。主代理确定接口、更新文档、合并重复分支并复验。两名 `gpt-6.1-terra`（`medium`）分别审查诊断和测试、版本规划与文档。根据评审意见，改用可在安装版定位的公开网址，保留旧包迁移小节。

独立终审 `gpt-6.2-sol`（`medium`）核对历史清单，发现此前遗漏了已经分场景的格式 1 包，也指出调整网址后两处断言只检查了后缀。已分开说明两类布局，加入目录包回归测试，并在桌面和加载测试中核对完整网址。首轮路径断言未考虑宿主已规范化根目录，现按规范路径核对。修正后终审再次核对完整差异，未发现剩余问题。
