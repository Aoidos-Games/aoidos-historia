# 桌面便携包

## 本机打包

先按[依赖管理](dependencies.md#工具供给与主机前置)设置项目工具链并从仓库根目录运行。首次准备补充许可时需要 Curl 和网络。构建使用工作区锁定的 Rust、`Cargo.lock` 和原生目标，默认游戏不启用工坊或灰盒。

| 平台 | 原生目标 | 系统归档工具 |
| --- | --- | --- |
| Windows x64 | `x86_64-pc-windows-msvc` | [系统 tar.exe](https://learn.microsoft.com/en-us/windows/tar/) 以 `-caf` 写 ZIP |
| Linux x64 | `x86_64-unknown-linux-gnu` | `tar -czf` 写 `tar.gz`，需要 gzip |
| macOS ARM64 | `aarch64-apple-darwin` | [bsdtar](https://man.freebsd.org/cgi/man.cgi?query=tar&sektion=1) 以 `-caf` 写 ZIP，关闭扩展文件元数据复制 |

`cargo historia-package` 可以省略 `build`。本地演练允许工作区改动，清单固定写 `kind = local`，即使检出干净也不能当作发布候选。指定 `--source` 时只接受小写的 40 或 64 位完整提交号，校验通过后写 `kind = candidate`。

```sh
cargo historia-package build --out "target/首次 演练"
git fetch origin main
cargo historia-package build --source "$(git rev-parse HEAD)"
```

候选应使用可信、独占的完整检出和构建缓存。来源检查使用仓库自身的 Git 目录与索引，忽略[本地对象替换](https://git-scm.com/docs/git-replace)，候选模式拒绝含有 [`info/grafts`](https://git-scm.com/docs/gitrepository-layout) 的检出。命令不自动拉取远程分支。构建前与交付前均核对 HEAD、`refs/remotes/origin/main` 的历史、[工作区状态](https://git-scm.com/docs/git-status)与[索引标记](https://git-scm.com/docs/git-ls-files)。拒绝暂存改动、跟踪文件改动、未忽略的新文件以及 `skip-worktree` 和 `assume-unchanged`。交付前只额外排除本次命令独占的暂存目录。两次检查之间不得修改源码。仅凭本机清单无法证明候选来自指定的可信运行。

默认输出到 `target/historia-package/<kind>-<提交前12位>-<原生目标>/`。`--out` 接受新目录，使用可信且稳定的父目录。输出包含一份归档和一份同名主干的 JSON 清单。命令在同一文件系统的独立目录准备两者，回读成功后无覆盖提交整个目录。已有同名项、并发抢占或文件系统不支持无覆盖目录重命名时失败。保留原件，换一个新目录重试。退出时尽力清理临时文件。

## 归档与清单

- [Cargo 构建消息](https://doc.rust-lang.org/cargo/reference/external-tools.html#json-messages)提供实际可执行文件和构建组件 ID，结合 [Cargo 元数据](https://doc.rust-lang.org/cargo/commands/cargo-metadata.html)读取 `historia-bevy` 的版本、依赖版本与许可。构建目标固定为 `aoidos-historia` 的 `release` 配置。
- 顶层目录是 `aoidos-historia-<版本>-<原生目标>`。包内仅放程序、`scenarios/`、`README.txt`、`LICENSE`、`THIRD-PARTY-NOTICES.txt` 和 `licenses/`。剧本来自 Git 索引中的普通文件。按[剧本目录约定](../architecture/scenarios/source-layout.md)逐包加载并为每个场景创建脚本，检查 `verification/letter` 入口，拒绝无效路径、符号链接、Windows 重解析点与包身份冲突。
- Git 索引和交付清单共用逐层路径检查。每段先按 [Unicode NFC](https://www.unicode.org/reports/tr15/) 规范化，再按字符转小写、转大写并重新做 NFC 规范化。比较结果相同时只接受完全相同的原拼写，拒绝把文件同时用作目录。只用比较结果检查冲突，保留原始文件名。例如，同一父目录中的 `café/x` 和用 `e` 加组合重音拼写的 `cafe\u{0301}/y` 会发生冲突。此规则覆盖常见的[文件名比较差异](https://developer.apple.com/library/archive/documentation/FileManagement/Conceptual/APFS_Guide/FAQ/FAQ.html)，目标卷仍须实际解包验证。
- 独立交付清单 `schema = 1` 记录 `kind`、`application`、`version`、`commit`、`target`、`profile`、`executable`、`scenarios`、`archive`、`size`、`sha256` 和 `files`。大小以字节计。剧本条目列出版本、场景 ID 和装载器内容摘要。`files` 将包内斜杠相对路径映射到小写 SHA-256。清单版本独立于剧本格式、脚本 API 和 SQLite 结构。
- 打包时只解开本次刚创建的归档，核对容器文件头、唯一顶层目录、所有普通文件路径与摘要以及 Unix 可执行性。归档工具可能写入时间等元数据。验收绑定最终归档的原始字节，重新打包要重新验收。

## 离线复核

先从可信的交接记录取得完整提交、版本标签和对应清单的 SHA-256。用匹配的 `--target` 选平台，格式见上表。标签为 `v` 加桌面 crate 版本，支持预发布后缀。归档主干只使用字母、数字、短横线、下划线和点，暂不接受带 `+` 构建元数据的版本。工具不查询远端标签，也不需要将本机切换到交付提交。

下例用 Bash，`SOURCE` 和 `MANIFEST_SHA256` 来自交接记录。`TAG` 例如 `v0.1.0`。平台目录须只含原归档和对应的 JSON 文件。依赖已备齐时设 `CARGO_NET_OFFLINE=true`，避免 Cargo 在运行工具之前联网。

```sh
export CARGO_NET_OFFLINE=true
TARGET=x86_64-unknown-linux-gnu
cargo historia-package verify --dir "incoming/$TARGET" --source "$SOURCE" --tag "$TAG" --target "$TARGET" --manifest-sha256 "$MANIFEST_SHA256"
```

1. 单平台复核先比对外部提供的清单摘要，再核对候选类型、版本、提交、目标、文件结构、剧本声明和归档的文件头、字节数、SHA-256。保留 `build` 生成的原始 JSON 字节，包含键顺序和换行。字段重复、未知字段、路径冲突、缺少许可或非标准编码都会失败。单份 JSON 上限为 16 MiB。
2. 确认产物来自可信构建后，在仓库外的独立新目录解包。复用上面的 `verify` 命令，追加 `--unpacked <解包父目录>`。它只接受一个指定名称的包目录，复核所有文件与清单的一致性，拒绝符号链接、Windows 重解析点和额外空目录。硬链接按普通文件核对当时的内容，不检查文件还有几个名称。Unix 宿主额外检查 Linux 和 macOS 程序的可执行位。Windows 无法核验该权限，需到目标平台复查。
3. 验证器不解压输入归档，不执行下载的程序和脚本。验收时保持输入与输出目录稳定。摘要验证无法替代构建来源、签名和真实窗口验收。各平台均按[任务 014](../task/014-desktop-release-delivery.md#打包与验收)记录后续检查。

### 汇总三平台

将三份来自同一可信演练的原始交付分别置于 `incoming/<原生目标>/`，目录中只保留表内三项目标。`collect` 在可信端生成汇总清单，`--out` 指向输入目录之外的新文件，父目录须已存在。缺包、额外项、混用提交或版本、各平台官方剧本声明或文件摘要不一致时停止。输出按 Linux、Windows、macOS 固定顺序记录各平台清单和归档的文件名与 SHA-256，以及归档字节数。

```sh
cargo historia-package collect --dir incoming --source "$SOURCE" --tag "$TAG" --out delivery.json
```

记录输出的清单摘要并独立交接。下载者用可信记录中的 `DELIVERY_SHA256` 复验。`verify-set` 先验证给定汇总清单，再用各平台文件重新计算汇总内容并逐字节比较。不要从待验收目录重新生成信任依据。若只验一个平台，可从受信的汇总清单取该目标的 `manifest_sha256` 传给 `verify`。

```sh
cargo historia-package verify-set --dir incoming --source "$SOURCE" --tag "$TAG" --manifest delivery.json --manifest-sha256 "$DELIVERY_SHA256"
```

## 许可与验收

第三方清单覆盖实际参与构建的外部 Cargo 包，包含构建脚本和过程宏。优先收集包声明的许可文件及目录内的许可与声明，按文件摘要去重。随包交付两份中文字体 OFL。Bevy 随附的 Fira Mono 以及部分上游单独提供的许可按[补充清单](../../crates/xtask/src/desktop_package/licenses.json)的版本、上游提交和 SHA-256 读取，缓存在 `.toolchain/archives/notices/`。已备齐依赖与许可时可设环境变量 `CARGO_NET_OFFLINE=true`。离线缓存缺失或校验失败时停止。

`constgebra 0.1.4` 引用包根 Apache-2.0 标准文本，`dispatch 0.2.0` 标注 Cargo 作者并附 MIT 参考文本。升级组件时核对原始声明、附带资源和补充清单，公开前还需复核再分发条件。

独立 Git 仓库来源检查和系统归档往返测试在本地显式运行 `cargo test --locked -p xtask --bin xtask desktop_package:: -- --ignored`。打包命令不启动游戏，不执行发布操作。三平台下载验收、真实窗口、签名状态和发布审批见[任务 014](../task/014-desktop-release-delivery.md)。
