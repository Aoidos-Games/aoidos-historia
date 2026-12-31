# 测试规范

## 目录与隔离

```text
crates/<crate>/src/   # 单元测试优先放在独立的 module/tests.rs 或 tests.rs；小型入口/单文件模块可用内联 #[cfg(test)]
tests/
├── rust/             # Rust 公共 API 与命令黑盒测试
└── luau/             # Luau 测试脚本与剧本包夹具，由 Rust 宿主集成测试执行
```

- 单元测试优先放在独立的 `module/tests.rs`（crate 根放在 `tests.rs`）；小型二进制入口或单文件自包含模块可使用内联 `#[cfg(test)]`（当前如 `crates/historia-bevy/src/main.rs`、`crates/historia-luau/src/locale.rs`、`crates/xtask/src/main.rs`），但其行数会随源文件计入覆盖率统计。根 `tests/rust/` 的 `.rs` 文件由拥有该契约的 crate 在 `[[test]]` 显式注册。
- 综合剧本测试从实际包加载器和真实 VM 执行 `tests/luau/` 中的包，测试路径以 Cargo 源码目录或运行器根目录解析。独立用例拥有自己的临时目录、种子和状态；涉及临时目录或子进程树的测试必须使用 RAII `Drop` 守卫与唯一计数命名，避免提前返回或 panic 残留脏目录。测试顺序、主机时间、语言和外部环境保持无关。[Rust 测试组织](https://doc.rust-lang.org/book/ch11-03-test-organization.html)
- 剧本、工坊和桌面测试用 `yuki_platform::staging::Staging` 分配并清理临时目录。需要复制并修改场景原件时，使用 [ScenarioPackage](../../tests/rust/fixtures/scenario_package.rs) 在独立副本里按场景替换文本。
- **Miri 隔离门控**：`historia-core` 与 `xtask` 纳入 `cargo ub-check`（Miri）检查。凡是触发宿主 syscall（`Path::canonicalize`、子进程、文件锁、环境变量写入、真实目录遍历等）的单测必须标注 `#[cfg(not(miri))]`，并同步门控仅由其使用的 `use` 导入，避免 Miri 编译期触发 `-D warnings`。

## 断言质量与行为覆盖

- 同时覆盖正常、边界、拒绝和恢复场景。断言公共结果、输出、事件、持久化数据与副作用。同步使用可控时钟、测试接缝、完成信号或明确条件，避免固定墙钟等待。测试桩用于领域接口，真实 Luau 和真实 SQLite 各有集成用例。
- **禁止弱断言与 Assertion Roulette**：拒绝仅用裸 `.is_err()` 验证错误分支，以及将多个布尔标志塞进单条无上下文消息的复合 `assert!(a && b && c)`。优先用 `assert_eq!` 精确比对预期错误变体或使用 `#[track_caller]` 具名断言辅助函数（如 `assert_flags`），确保任意回归直接定位具体字段与原因。
- **避免 Eager Test 与脆弱耦合**：单测聚焦单一行为契约，避免把 10 个独立场景串联在同一个超长测试函数中；宿主目录测试断言包含必需剧本而非硬编码工作区剧本总数，避免新增官方剧本误伤无关用例。

## 按变更选择验证

| 变更 | 验证 |
| --- | --- |
| 领域规则 | 推进顺序、状态不变量、重复选择、错误整步回滚与统一结果 |
| Rust/Luau 边界 | 允许的命令、协议版本门控、无效类型、内存/文本预算超限、失败回滚与 `.d.luau` 声明一致性 |
| 文件和存档 | v1 往返、坏档、版本拒绝、剧本身份或摘要不匹配、失败保留旧提交。跨版本兼容校验随受支持版本一起增加。[存档兼容性](../architecture/storage/lifecycle.md) |
| 状态和异步 | 完整转移链、跨页面交接、应用通知、关闭或取消后的迟到结果，避免旧代际覆盖新会话 |
| 本地化及窗口 | 默认键、参数、多 locale 回退与切换、中文渲染、点击和焦点 |
| CLI、路径、安装 | 嵌套和带空格路径、拒绝路径、可读错误、缺工具、部分安装与回退 |
| 性能 | 保存优化前后手段、输入、机器、构建配置和结果，区分未测量项 |
| 文档 | 索引、相对链接、权威表述、命令状态和重复部分 |

先跑覆盖改动和直接消费者的检查，跨层接口、工具链或影响不确定时跑完整质量入口。新建 runner 的测试计划需要验证正确扩大范围、缺失工具失败、未知路径回退全量及 CI 输出接线。

执行入口见[Cargo 工具链](toolchain.md)，评审流程见[验证与评审](validation-and-review.md)。

## 本地桌面流程

[跨页面测试](../../crates/historia-bevy/src/tests/desktop_flows.rs)默认忽略，只在本地显式运行。CI 不执行这组交互流程。现有每周 Linux 窗口冒烟、无窗口单元测试和内存诊断保持原有范围。

```sh
cargo test --locked -p historia-bevy --bin aoidos-historia desktop_flows:: -- --ignored
cargo test --locked -p historia-bevy --all-features --bin aoidos-historia desktop_flows:: -- --ignored
```

默认构建应运行 1 项，全部功能应运行 2 项。按模块过滤以免连带运行其他忽略项。测试只读仓库剧本，存档与工坊生成的模组使用独立临时目录。通过 `App::update`、`Activate` 和可编辑文本驱动[真实的页面与调度](bevy.md#渲染资源与验证)，按状态、按钮和文本等待后台结果。无需桌面显示服务。原生焦点、鼠标命中、窗口缩放、排版与字形仍属单独的窗口验收。

## 覆盖率基准

全 workspace 的第一方 Rust 生产代码采用 **85% 行覆盖率**作为基准。`cargo coverage` 汇总全部 workspace crate，同时产出按 crate 的数据及与 85% 的差值；通过 LLVM 文件正则（`--ignore-filename-regex` 排除 `tests/` 目录与 `test.rs` / `tests.rs`）及工作区包路径匹配，排除独立测试源码、构建生成物与第三方代码，并逐项记录理由和复查条件。需要从覆盖率排除的单元测试放在独立的 `module/tests.rs` 或 `tests.rs`；同文件内联 `#[cfg(test)]` 模块的测试行仍计入所属源文件统计。第一期给出可重复的基线，是否作为阻断门槛由实测结果和单独决策决定。

`cargo coverage` 要求每个成员在过滤后都有可执行行。若任一成员缺失或为 `0/0`，命令会指出包名并以非零状态退出，不发布本次摘要。存在可执行行但没有命中时保留实际的 0% 数值。Windows 以 `--no-rustc-wrapper` 直接插桩，防止桌面包使用长编译命令时漏计。这会额外插桩依赖并增加本地构建开销，依赖源码仍从统计中排除。其他平台沿用工具默认的按包插桩。

Luau 使用真实 VM 单独统计可执行行，低于 **85%** 时覆盖率检查失败。`cargo luau-coverage` 汇总工具链正向夹具的 LCOV，并按第一方内置剧本单独检查通过正式会话入口采集的嵌入 VM 命中。为新内置剧本登记覆盖其选择和结局的用例。格式、类型和 lint 的负向夹具单独验证。窗口冒烟和脚本类型检查各自记录。
