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
- 顶层目录是 `aoidos-historia-<版本>-<原生目标>`。包内仅放程序、`scenarios/`、`README.txt`、`LICENSE`、`THIRD-PARTY-NOTICES.txt` 和 `licenses/`。剧本来自 Git 索引中的普通文件。按[剧本目录约定](../architecture/scenarios/source-layout.md)逐包加载并为每个场景创建脚本，检查 `verification/letter` 入口，拒绝无效路径、链接与包身份冲突。
- 独立交付清单 `schema = 1` 记录 `kind`、`application`、`version`、`commit`、`target`、`profile`、`executable`、`scenarios`、`archive`、`size`、`sha256` 和 `files`。大小以字节计。剧本条目列出版本、场景 ID 和装载器内容摘要。`files` 将包内斜杠相对路径映射到小写 SHA-256。清单版本独立于剧本格式、脚本 API 和 SQLite 结构。
- 打包时只解开本次刚创建的归档，核对容器文件头、唯一顶层目录、所有普通文件路径与摘要以及 Unix 可执行性。归档工具可能写入时间等元数据。验收绑定最终归档的原始字节，重新打包要重新验收。

## 许可与验收

第三方清单覆盖实际参与构建的外部 Cargo 包，包含构建脚本和过程宏。优先收集包声明的许可文件及目录内的许可与声明，按文件摘要去重。随包交付两份中文字体 OFL。Bevy 随附的 Fira Mono 以及部分上游单独提供的许可按[补充清单](../../crates/xtask/src/desktop_package/licenses.json)的版本、上游提交和 SHA-256 读取，缓存在 `.toolchain/archives/notices/`。已备齐依赖与许可时可设环境变量 `CARGO_NET_OFFLINE=true`。离线缓存缺失或校验失败时停止。

`constgebra 0.1.4` 引用包根 Apache-2.0 标准文本，`dispatch 0.2.0` 标注 Cargo 作者并附 MIT 参考文本。升级组件时核对原始声明、附带资源和补充清单，公开前还需复核再分发条件。

独立 Git 仓库来源检查和系统归档往返测试在本地显式运行 `cargo test --locked -p xtask --bin xtask desktop_package:: -- --ignored`。打包命令不启动游戏，不执行发布操作。三平台下载验收、真实窗口、签名状态和发布审批见[任务 014](../task/014-desktop-release-delivery.md)。
