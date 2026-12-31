# 049 — 跨平台文本统一检出 LF

- 状态：`done`
- 依赖：[009](009-ci-split-and-selectors.md)、[048](048-ci-tools-cache.md)

## 目标与范围

本机默认检出是 LF，但项目原先只为 Rust、Luau 和 TOML 指定了行尾。在 `core.autocrlf=true` 的临时仓库检出基线 `ba44e7b6` 时，151 个文件的字节变化，涉及全部 10 个 `.github` 文件。桌面演练交接脚本的 `case` 语句因此无法通过 `bash -n`。

## 设计与实施

按[仓库文件规范](../standards/repository.md#仓库文件与产物)给全部文本统一 Git 属性，与两个 Kit 的规则一致。保留 CRLF 输入兼容与[剧本内容摘要](../architecture/scenarios/package-format.md)的原始字节约定。只修改仓库策略和文档，不批量改写工作区、不修改用户配置。回退时还原原来的三条属性。

## 验收与验证

- [x] 已有文本按 LF 检出，两份 OTF 字体与 21 份官方剧本文件保持原字节。
- [x] 新文本暂存时正确规范化。二进制和声明 `-text` 的字节夹具保留 CRLF。

在独立临时仓库导入各版本的文件，确认 `git add --renormalize .` 前后索引对象不变。分别以 `git -c core.autocrlf=<值> checkout-index --all --prefix=<空目录>/` 检出，再逐文件比对内容。顺序为 `true`、`false`、`input`。

| 环境或命令 | 预期 | 实际结果 |
| --- | --- | --- |
| Windows，Git 2.56.1.windows.2 | 三组设置下检出一致 | 基线 357 个文件分别有 151、0、0 个与索引不同。变更后 358 个文件三次均一致 |
| Fedora 43 WSL，Git 2.53.0 | 交接脚本语法可解析 | 文件对照与 Windows 相同。基线第一组 `handoff.sh` 在第 5 行报错，退出码 2。改后每次退出码均为 0 |
| 新增文件的 CRLF 输入 | 六类文本与两类字节样本 | 两端三组都将 YAML、Rust、TOML、Luau、Markdown 和 Shell 文本按 LF 暂存，含 NUL 的二进制与显式 `-text` 样本保持原字节。暂存未改写工作区内容 |
| Fedora 的 `true` 检出上运行 `historia-luau` 测试 | 按原字节计算摘要，剧情与顺序一致 | `only_v3_manages_anchor_source_and_hashes_its_original_bytes`、`anchor_windows` 与 `toulon_slice` 分别通过 1、15、6 项 |
| `cargo quality`、`cargo verify-changed --base origin/main` | 验证跨平台配置对工作区的影响 | Windows 两条命令各通过 496 次测试执行。`cargo test-plan --base origin/main` 对根目录配置选择全仓五个包、Miri 两个包和 ASan 四个包 |

## 结果与剩余项

- 主代理修改行尾策略，复测 Git 暂存与检出。临时脚本和样本未加入 CI。
- 两名 `gpt-6.1-terra`（`medium`）分别只读核对兼容与回退、实验与文档记录。现有 CRLF 输入用例均保留，未发现阻塞项。
- 独立终审 `gpt-6.2-sol`（`medium`）核对完整差异，检查工作流脚本、剧本装配、工坊、打包和存档摘要的使用方，对照两端检出及测试日志，未发现新增问题。主代理核对 73 处相对链接和锚点。
