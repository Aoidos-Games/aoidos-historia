# Luau 源码布局

| 内容 | 放置位置 |
| --- | --- |
| Rust 实现的 VM 宿主、脚本 API 和装载器 | `crates/historia-luau/src/` |
| 剧本作者共用的宿主类型声明 | `crates/historia-luau/types/historia.d.luau`，随对应的脚本 API 版本发布 |
| 工坊模板与兼容夹具 | `crates/historia-workshop/src/workshop/` 下的生成模板、兼容脚本与 `fixtures/schema-1-package/`（保留 `editor_schema = 1` 模板兼容，包 `schema_version = 2`） |
| 内置剧本源码、定义和词表 | `scenarios/<package>/`。`scenario.toml` 放在包根，每个场景的入口、世界和词表放在 `scenes/<场景>/` |
| 玩家模组 | 应用数据目录下的 `scenarios/<package>/`，与随应用安装的官方剧本目录并列扫描 |
| 运行时与校验夹具 | `tests/luau/fixtures/`，使用同样的包格式 |

桌面目录适配器优先读取可执行文件旁的 `scenarios/`。从已确认的源码仓库根启动时，可回退到仓库内的 `scenarios/`。`--scenarios <目录>` 显式指定唯一搜索根，`--scenario <包目录>` 直接打开一个剧本。默认还检查以下玩家目录，缺失时跳过。

| 平台 | 模组目录 |
| --- | --- |
| Windows | `%LOCALAPPDATA%/aoidos-historia/scenarios/`。[Microsoft Known Folders](https://learn.microsoft.com/en-us/windows/win32/shell/knownfolderid#folderid_localappdata) |
| macOS | `$HOME/Library/Application Support/aoidos-historia/scenarios/`。[Apple 文件系统目录](https://developer.apple.com/library/archive/documentation/FileManagement/Conceptual/FileSystemProgrammingGuide/MacOSXDirectories/MacOSXDirectories.html) |
| Linux | `$XDG_DATA_HOME/aoidos-historia/scenarios/`，变量缺失或为相对路径时使用 `$HOME/.local/share/aoidos-historia/scenarios/`。[XDG Base Directory](https://specifications.freedesktop.org/basedir/#variables) |

版本控制、分发和内容校验以 UTF-8 Luau 源文件为准。开发时用仓库包目录，发行版从安装资源目录加载内置包。每个场景的入口是该场景目录内的单个 `.luau` 文件（如 `scenes/<场景>/main.luau`）。在包内增加 `scripts/` 并由宿主验证模块引用与内容清单的多模块加载属于后续规划。包内代码与数据随内容版本一起发布。工坊自动生成规则入口，写入所发布场景的目录。[工坊与素材库](workshop.md)、[包格式](package-format.md)

宿主在已加载的 `Scenario` 中保留首次普通编译成功的入口源码和字节码。再次装配或复制已编译的场景时，只有源码逐字节一致才复用编译产物。编辑后的不同源码重新编译，覆盖率使用独立插桩编译。每次装配都新建 VM、沙箱和执行预算并验证入口。编译缓存随场景在进程内使用，不写入发布包或存档。

存档携带包 ID、场景 ID、内容版本、该场景的内容摘要和会话数据；读档按这四项重新装配 VM。这样作者可以用文本差异审查每次修改，玩家可以保存干净的原始包版本。[存档兼容性](../storage/lifecycle.md)
