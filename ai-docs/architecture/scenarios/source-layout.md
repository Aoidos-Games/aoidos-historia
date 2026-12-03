# Luau 源码布局

| 内容 | 放置位置 |
| --- | --- |
| Rust 实现的 VM 宿主、脚本 API 和装载器 | `crates/historia-luau/src/` |
| 剧本作者共用的宿主类型声明 | `crates/historia-luau/types/historia.d.luau`，随对应的脚本 API 版本发布 |
| 内置剧本源码、定义和词表 | `scenarios/<package>/`。入口由 `scenario.toml` 指向包内 `.luau` 文件 |
| 玩家安装的剧本 | 应用数据目录下的 `scenarios/<package>/`，与随应用安装的只读剧本目录并列扫描 |
| 运行时与校验夹具 | `tests/luau/fixtures/`，使用同样的包格式 |

版本控制、分发和内容校验以 UTF-8 Luau 源文件为准。开发时用仓库包目录，发行版从安装资源目录加载内置包。首版入口只需 `main.luau`；一个剧本确实需要多个模块时，在该包内增加 `scripts/`，由宿主验证模块引用和内容清单。包内代码与数据随内容版本一起发布。[包格式](package-format.md)

宿主读取已校验的源码，编译产物可留在当前运行进程。存档只携带剧本身份、内容摘要和会话数据；读档使用匹配的剧本包重新装配 VM。这样作者可以用文本差异审查每次修改，玩家可以保存干净的原始包版本。[存档兼容性](../storage/lifecycle.md)
