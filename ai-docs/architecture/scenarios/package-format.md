# 包格式

内置与用户剧本共享目录格式、加载器与校验流程。运行一次经历时激活一个剧本包，已安装的其他包可单独新开。首版以目录作为分发单位。

```text
town-letter/
├── scenario.toml
├── world.toml
├── main.luau
└── locales/
    ├── zh-Hans.toml
    └── en.toml
```

| 文件 | 内容 |
| --- | --- |
| `scenario.toml` | 稳定包 ID、内容版本、`schema_version`、`api_version`、默认语言、显示键和入口文件相对路径 |
| `world.toml` | 人物与初始事实、关系、事件定义、选项 ID、初始排程及其本地化引用 |
| `main.luau` | 规则入口函数。接受事件与只读上下文，返回有序命令数组 |
| `locales/` | 按[本地化契约](../i18n/message-catalogs.md)维护的剧本词条 |

`schema_version` 版本化数据格式，`api_version` 版本化宿主与脚本的交互，内容版本识别作者发布。包 ID 和局部 ID 使用稳定 ASCII 标识。包路径相对包根，由宿主规范化并确认仍在包内，报告重复 ID、无效引用、不兼容版本和路径错误。安装集合中同一包 ID 可以有多个已发布版本，同一 ID 和版本出现多份时报告冲突并停止加载该版本。存档按[兼容性规则](../storage/lifecycle.md)恢复。
