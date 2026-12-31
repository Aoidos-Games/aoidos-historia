# 029 — 显式恢复不兼容或损坏的存档槽位

- 状态：`implemented`
- 依赖：004、025

## 目标与范围

解决 [#53](https://github.com/Aoidos-Games/aoidos-historia/issues/53) 中三个槽位都被旧档或坏档占用时无法再保存的问题。沿用[保存、读档与兼容性](../architecture/storage/lifecycle.md)的拒绝读档规则。只在游戏中提供明确选择和再次确认，不做格式迁移。

## 设计与实施

- `session_host` 随目录扫描在后台取得槽位状态，按当前语言展示原因、路径、版本和处理方式。恢复确认期间冻结会话操作，取消不写存档，成功后更新该槽位并展示归档位置。桌面入口负责注入默认目录，测试使用独立暂存目录。
- `storage/recovery.rs` 负责文件指纹、归档和替换，普通保存仍在 SQLite 事务内复核修订号。菜单、保存和读档共用逐行时间线校验，仅实际载入时保留全部记录。恢复会额外占用内存数据库和序列化结果的空间。
- 复用[已锁定依赖](../standards/dependencies.md)。`rusqlite`（MIT，Rust 1.89）增开 `serialize`，`sha2`（MIT 或 Apache-2.0，Rust 1.88）关闭默认 feature，对旧档做流式校验。标准库没有 SQLite 序列化和 SHA-256，未新增包或系统库。

## 验收与验证

- [x] v1 旧档和损坏档默认拒绝读写。确认归档保留原字节，重名不覆盖。确认直接覆盖不创建备份，两种新档均可读取。
- [x] 简中、繁中、英文均呈现状态、下一步与二次确认。两阶段取消、跳过选择、重复选择、失效的界面操作不改变存档。
- [x] 旧档和新档恰好同修订号、等长改写、消失、原空槽出现新文件、错误槽位、伴随文件、非普通文件、生成新数据库失败均不能替换原文件。时间线分歧后仍校验剩余行。

| 环境或命令 | 预期 | 实际结果 |
| --- | --- | --- |
| Windows x86_64，`cargo tree --locked -p historia-bevy -e normal,build`，`-e features -i rusqlite` 与 `-i sha2` | 单一版本 | `rusqlite 0.44.0` 启用 bundled、modern_sqlite、serialize，桌面与 Luau 共用 `sha2 0.11.3` |
| `cargo dependency-audit` | 依赖审计 | 四项通过，保留已有多版本提示 |
| `cargo quality` 与 `cargo verify-changed --base origin/main` | 全仓质量检查与受影响路径 | 两条命令各通过 369 次测试执行，含桌面默认 63 次和全功能 92 次 |
| `cargo ub-check --isolated` | 纯 Rust 层 Miri | `historia-core` 42 次与 `xtask` 65 次通过，SQLite 与桌面由原生测试覆盖 |

## 结果与剩余项

- 存储与三语界面由两名 `gpt-6-luna`（medium）分工实施，主代理集成并补充状态机、逐行校验和失败路径。
- 三名 `gpt-6.1-terra`（medium）分别只读检查持久化与成本、界面和线程、依赖与文档。普通保存仅比较修订时可能覆盖刚恢复的同修订新档，已将内容指纹校验扩展至普通覆盖，增加双宿主交错回归。锁占用与 SQLite 伴随文件已拆出独立诊断并补三语测试。
- 独立终审 `gpt-6.2-sol`（medium）复核全部文件。普通保存加入指纹后的空槽检查仍会放过新出现的未初始化文件，已复核存在状态并验证重试。跨层检查发现记录分钟异常未在菜单识别，改用 `SessionCheckpoint::validate_timeline_minute` 同时校验越界和逆序。前序界面检查漏掉组件名仍为英文的问题，现由枚举投影三语。两项分领域复核和全部 18 个文件的终审复核均未发现新阻塞。未在不支持硬链接的文件系统上实测，归档失败必须由玩家另行选择后才能覆盖。
