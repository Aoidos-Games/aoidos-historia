# 007 — 开放议题修复与验证

- 状态：已完成并合入主分支（[PR #11](https://github.com/Aoidos-Games/aoidos-historia/pull/11)）
- 依赖：002、005、006

## 目标与范围

修复 GitHub 议题 [#5](https://github.com/Aoidos-Games/aoidos-historia/issues/5) 至 [#10](https://github.com/Aoidos-Games/aoidos-historia/issues/10) 的桌面表现、模组发布和 CI 验收问题。

## 设计与实施

- [剧本发现](../architecture/scenarios/loading.md)与[语言选择](../architecture/i18n/language-resolution.md)定义首屏与返回菜单的标题解析和诊断。
- [工坊契约](../architecture/scenarios/workshop.md)记录旧模板重开、暂存回收和后台发布。
- [脚本契约](../architecture/scenarios/script-api.md)、[工具链](../standards/toolchain.md)与[持续集成](../standards/ci.md)记录声明校验、窗口冒烟、依赖审计和门禁行为。

## 验收与验证

| 议题 | 验收 | 实际结果 |
| --- | --- | --- |
| #5、#7 | 首次菜单和退出会话后显示本地化标题。区域标签解析一致，损坏词表和非法参数给出诊断。 | 回归测试覆盖首屏、返回菜单、区域语言回退及重名词表。运行二进制传入 `en us` 得到用法提示和退出状态 1。 |
| #6 | 启用 GitHub Actions 的 `Merge gate`。主分支每次推送完整验证，Nightly 三平台同次运行。 | 通过 `gh` 核验 [main-locked](https://github.com/Aoidos-Games/aoidos-historia/rules/28655164) 的必需检查。`actionlint`、14 项 PR 路径分流和 512 项门禁状态组合通过。三平台同次调度已配置，托管运行待验证。 |
| #8 | 旧模板可编辑，手改入口保留包编辑模式。发布锁保护暂存回收，后台失败保留原草稿。 | 回归覆盖旧包重开、原始词表文件名、活跃发布锁、遗留目录回收、额外文件保留，以及后台发布的完成和失败路径。 |
| #9 | 依赖审计覆盖公告、许可证、版本和来源。更新由 Dependabot 定期检查，安全问题可私下报告。 | `cargo dependency-audit` 四项均通过。隔离临时包的历史公告依赖触发审计失败。远端私密漏洞报告已启用。 |
| #10 | 文档链接历史运行。Linux 冒烟验证真实窗口和无图形适配器失败。命令变体与声明有契约测试。 | macOS 原生窗口输出第 5 分钟 2 条时间线记录。强制选择缺少适配器的后端时返回 1 并输出诊断。移除声明使 `cargo lint --check` 失败，新增单边命令触发契约测试失败。VS Code 工作区加载项目声明并关闭 Rojo 与 Studio 集成。Luau LSP 以该配置验证两个内置剧本和契约夹具。 |

## 结果与剩余项

macOS ARM64 上 `cargo quality` 通过 85 项 Rust 测试及格式、分层、Clippy、Luau 静态与包检查。`cargo sanitize` 通过 63 项，`cargo ub-check` 通过 24 项。 `cargo luau-coverage` 中工具链夹具与两个内置剧本均达到门槛。

独立分领域检查发现并修复了原始词表文件名、扫描与完整加载判定、发布暂存归属和审计路径覆盖问题。独立 `brooks-review` 复核了完整差异和补充修正，确认旧版暂存目录中额外文件得到保留，脚本夹具继续检查事件形状。

托管验收证据：PR #11 已合入 `main`（`e8eb907`）；[Nightly 47241382599](https://github.com/Aoidos-Games/aoidos-historia/actions/runs/47241382599) 全部 9 个作业通过（含 Ubuntu/Windows/macOS-26、依赖审计、Linux Xvfb + lavapipe 桌面冒烟、Miri、AddressSanitizer 与 Rust/Luau 覆盖率）；[PR CI 47242291737](https://github.com/Aoidos-Games/aoidos-historia/actions/runs/47242291737) 与 [main CI 47242917007](https://github.com/Aoidos-Games/aoidos-historia/actions/runs/47242917007) 均通过。CI 的进一步拆分优化与 `main` 推送依赖审计接入见[任务 009](009-ci-split-and-selectors.md)。
