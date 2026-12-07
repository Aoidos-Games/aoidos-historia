# 桌面用户配置

桌面启动时按内置默认值、用户配置、命令行的顺序应用设置，后读取的设置优先。首次启动无需创建配置文件。使用 `--config <文件>` 可指定本次启动读取的文件。指定文件或平台默认文件缺失时，应用静默使用内置默认值。系统未提供有效的平台目录时，也使用内置默认值。

| 平台 | 默认文件 |
| --- | --- |
| Linux | `$XDG_CONFIG_HOME/aoidos-historia/config.toml`。该变量为空、缺失或为相对路径时使用 `$HOME/.config/aoidos-historia/config.toml`。 |
| macOS | `$HOME/Library/Application Support/aoidos-historia/config.toml` |
| Windows | `%APPDATA%/aoidos-historia/config.toml`。玩家剧本和存档默认仍使用 `%LOCALAPPDATA%`。 |

## 版本 1

```toml
schema_version = 1
language = "zh-Hans"
save_dir = "my saves"
scenarios_dir = "my scenarios"
```

| 字段 | 行为 |
| --- | --- |
| `schema_version` | 必填整数，目前支持版本 `1`。 |
| `language` | 可选语言标签，如 `zh-Hans`、`zh-Hant` 或 `en-US`。沿用命令行的规范化及回退规则。默认使用 `zh-Hans`，`--language` 可覆盖。 |
| `save_dir` | 可选存档目录。默认使用平台玩家数据根下的 `saves/`，`--save-dir` 可覆盖。 |
| `scenarios_dir` | 可选玩家剧本目录，与应用自带的官方剧本目录一起扫描。省略时使用平台的[玩家模组目录](../scenarios/source-layout.md)。`--scenarios` 为本次启动指定唯一搜索根。 |

文件内的目录字段须为非空字符串，可用绝对路径或相对于配置文件所在目录的路径。相对命令行路径以启动的工作目录为基准。

应用忽略未知字段，并用运行时日志记录字段名和配置路径。无法读取文件、TOML 语法错误、字段类型错误、无效语言标签或不支持的版本会在启动时通过 stderr 报告，提供文件路径以及适用的字段、预期值或解析细节，随后以非零状态退出。

`--scenario` 和 `--smoke` 仅控制当次启动。单独传入 `--help`、`-h` 或 `--licenses` 时直接输出信息并退出。配置文件由用户编辑，启动覆盖和会话中的语言切换都只作用于当前进程。日志过滤方式见[运行时诊断](../foundation/diagnostics.md)。
