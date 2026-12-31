# 041 — Luau 只读上下文增量同步

- 状态：`done`
- 依赖：040

## 目标与范围

完成 [#58 D5](https://github.com/Aoidos-Games/aoidos-historia/issues/58#issuecomment-8253583604)。降低同一会话多次回调的装表成本，保持[脚本可见的只读普通表](../architecture/scenarios/script-api.md#只读上下文)、入口环境、命令顺序和存档格式。

## 设计与实施

核心新增带默认实现的 `Rules::evaluate_updated`、`ContextUpdate` 和 `ContextRevision`。[会话](../architecture/simulation/transactions.md#规则上下文版本)提供完整上下文与变更键。现有规则默认继续接收 `Context`。`Script` 和本地计时包装转发版本，直接求值独立装表。版本失配只影响缓存。保留原来的 8 MiB VM 预算。

## 验收与验证

- [x] 同一意图内观察先前写入，跨意图保留变化。普通表只读且能遍历，锚点回调仍读取转换前的状态。
- [x] 失败、漏接事件、切换会话及检查点恢复后不读到旧值。
- [x] 用固定输入交替运行两个版本，核对顺序、随机数、最终状态与旧存档。

| 环境或命令 | 预期 | 实际结果 |
| --- | --- | --- |
| `cargo test --locked -p historia-luau --all-features` | 真 VM 行为一致 | 3 个新增回归先在原全量装表路径通过，再用增量实现验证。共 95 项通过，含重试、解码失败、两台 VM 轮换、同表复用、键序、锚点委派和土伦各路线 |
| `cargo test --locked -p historia-core --all-features --lib` | 版本与事务一致 | 53 项通过。变更只交付一次，空闲推进保留变更，回滚、版本耗尽和跳过写入均阻止复用 |
| Windows 和 Fedora 43 WSL 的本地大表回归 | 新增关系和恢复都能完成 | 32 002 条初始关系中有 32 001 条带长标识。只由生产路径管理回收。初次修正后 Windows 连跑 8 次通过，Fedora 通过。终审另补 0 和 3 MiB 两种临时分配，验证原会话新增、恢复、预算耗尽与后续重试 |
| Windows 的 [旧 SQLite 槽位](040-intent-undo-log.md#存档对照方法) | 读取后原文件不变 | 6 个槽位的初始检查点、续玩事件和命令、两种结局与终态字节均匹配 |
| 两档 release 基准 | 与基线的输入和检查点摘要一致 | 两个平台均一致。Windows 同机两轮交替对照、单意图 P95、最大值和单事实对照见[报告](../benchmark/scenario/luau-context.md) |
| 全仓验证 | 覆盖直接消费者与下游 | `cargo quality` 与 `cargo verify-changed --base origin/main` 各 399 次通过。格式、Clippy 和 rustdoc 通过。Windows 另运行 3 个规模回归、1 个大表回归和 2 个桌面流程。`cargo ub-check --isolated` 通过 124 项，核心 52 项，xtask 72 项 |
| 相对链接与 `git diff HEAD --check` | 文件和锚点有效 | 77 处相对链接和锚点通过，无空白错误 |

本地大表用例单独执行 `cargo test --locked -p historia-luau --all-features --lib growing_relationships_within_the_vm_memory_budget -- --ignored --nocapture`。它和[规模基准](../benchmark/scenario/simulation-scale.md)及[桌面流程](../standards/testing.md#本地桌面流程)均默认忽略，未修改 CI。

## 结果与剩余项

中档整次推进中位数缩短约 71%。首个意图仍须完整装表，单事实对照没有稳定加速。超大表仍可能因预算失败。规则索引和专用模拟线程留到后续 PR。

两名 `gpt-6-luna`（`medium`）按文件分别实现核心版本跟踪和脚本行为回归。主代理负责协议、事务接入、VM、计时、内存复现、补测和最终集成。两名 `gpt-6.1-terra`（`medium`）独立检查状态与兼容、VM 与资源预算。前者建议补足两台 VM 漏接及脚本失败重试，已补测。后者发现大表更换时旧引用延长存活期。实测长标识下可出现首次成功、新增后预算失败。只释放引用仍不足以稳定通过，现于重建前回收大表并在装表时分批检查内存压力，补足遍历和文档检查，预算修正经同领域复核通过。独立终审 `gpt-6.2-sol`（`medium`）核对完整差异，在前序 VM 评审覆盖的预算范围内另发现入口临时内存与缓存同时存活的问题，并指出八意图口径不清。用 3 MiB 入口临时缓冲复现后，限定只在回调前释放缓存并共用剩余预算重建入口一次。补测仍超限的回滚和恢复，复跑跨平台大表、全仓检查、旧存档及交替测量，明确按整组耗时计数。复核通过。两次入口共用中断预算的路径已静态核对，未单独构造首次消耗导致第二次刚好超时的用例。
