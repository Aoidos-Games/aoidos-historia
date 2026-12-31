//! 本机桌面包入口。完整校验通过后才把归档与清单一起移出暂存目录。

use std::fs;
use std::path::Path;

use serde_json::json;

use crate::Result;
use crate::paths::Project;
use crate::tools::{Staging, sha256_file};

mod archive;
mod build;
mod notices;
mod scenarios;
mod source;
#[cfg(test)]
mod tests;

const APP: &str = "aoidos-historia";
pub(super) const USAGE: &str =
    "cargo historia-package [build] [--source <完整提交>] [--out <新目录>]";

#[derive(Default)]
struct Options<'a> {
    source: Option<&'a str>,
    output: Option<&'a Path>,
}

impl<'a> Options<'a> {
    fn parse(args: &[&'a str]) -> Result<Self> {
        let mut args = args.strip_prefix(&["build"]).unwrap_or(args);
        let mut options = Self::default();
        while let [flag, value, rest @ ..] = args {
            if value.is_empty() || value.starts_with('-') {
                return Err(format!("{flag} 缺少参数值\n{USAGE}").into());
            }
            match *flag {
                "--source" if options.source.is_none() => options.source = Some(value),
                "--out" if options.output.is_none() => options.output = Some(Path::new(*value)),
                _ => return Err(format!("未知或重复的打包选项 {flag}\n{USAGE}").into()),
            }
            args = rest;
        }
        if !args.is_empty() {
            return Err(format!("打包参数不完整\n{USAGE}").into());
        }
        Ok(options)
    }
}

fn host_target() -> Result<&'static str> {
    if cfg!(all(
        target_os = "windows",
        target_arch = "x86_64",
        target_env = "msvc"
    )) {
        Ok("x86_64-pc-windows-msvc")
    } else if cfg!(all(
        target_os = "linux",
        target_arch = "x86_64",
        target_env = "gnu"
    )) {
        Ok("x86_64-unknown-linux-gnu")
    } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        Ok("aarch64-apple-darwin")
    } else {
        Err("桌面打包只支持 Windows x64 MSVC、Linux x64 GNU 和 macOS ARM64 本机目标".into())
    }
}

fn plain_metadata(path: &Path) -> Result<fs::Metadata> {
    let metadata = fs::symlink_metadata(path)
        .map_err(|error| format!("无法读取路径 {}，{error}", path.display()))?;
    #[cfg(windows)]
    let is_link = {
        use std::os::windows::fs::MetadataExt;
        metadata.file_attributes() & 0x400 != 0
    };
    #[cfg(not(windows))]
    let is_link = metadata.file_type().is_symlink();
    if is_link {
        return Err(format!("打包路径包含符号链接或重解析点 {}", path.display()).into());
    }
    Ok(metadata)
}

pub(super) fn run(project: &Project, args: &[&str]) -> Result {
    if matches!(args, ["--help" | "-h"]) {
        println!(
            "{USAGE}\n默认生成本地演练包。--source 要求干净检出给定的主分支提交。--out 指定尚不存在的目录。"
        );
        return Ok(());
    }
    let options = Options::parse(args)?;
    let target = host_target()?;
    let commit = source::check(project.root(), options.source, None)?;
    let explicit = options.output.map(|path| project.root().join(path));
    let mode = if options.source.is_some() {
        "candidate"
    } else {
        "local"
    };
    let out = explicit.unwrap_or_else(|| {
        project
            .root()
            .join("target/historia-package")
            .join(format!("{mode}-{}-{target}", &commit[..12]))
    });
    let parent = out.parent().ok_or("需要独立的归档输出目录")?;
    require_new(&out)?;
    let files = source::scenario_files(project.root())?;
    let temp = Staging::create(parent, "historia-package")?;
    let content = temp.path().join("content");
    fs::create_dir(&content)?;
    let scenarios = scenarios::stage(project.root(), &content, &files)?;
    let build = build::game(project, target)?;
    let stem = format!("{APP}-{}-{target}", build.version);
    let package = temp.path().join(&stem);
    let delivery = temp.path().join("delivery");
    fs::rename(content, &package)?;
    fs::create_dir(&delivery)?;

    let executable = format!("{APP}{}", std::env::consts::EXE_SUFFIX);
    fs::copy(&build.executable, package.join(&executable))?;
    notices::stage(project, &package, &build.dependencies)?;
    fs::write(
        package.join("README.txt"),
        instructions(target, &build.version, &commit, mode),
    )?;

    let extension = if cfg!(target_os = "linux") {
        "tar.gz"
    } else {
        "zip"
    };
    let name = format!("{stem}.{extension}");
    let archive = delivery.join(&name);
    let members = archive::create(&package, &archive)?;
    let digest = sha256_file(&archive)?;
    let manifest = json!({
        "schema": 1, "kind": mode, "application": APP, "version": build.version,
        "commit": commit, "target": target, "profile":"release",
        "executable": executable, "scenarios":scenarios,
        "archive": name, "size":fs::metadata(&archive)?.len(), "sha256":digest, "files":members,
    });
    fs::write(
        delivery.join(format!("{stem}.json")),
        serde_json::to_vec_pretty(&manifest)?,
    )?;
    if source::check(project.root(), options.source, Some(temp.path()))? != commit {
        return Err("打包期间 HEAD 已变化，已放弃输出".into());
    }
    publish(&delivery, &out)?;
    println!(
        "归档 {}\nSHA-256 {digest}\n清单 {}",
        out.join(name).display(),
        out.join(format!("{stem}.json")).display()
    );
    Ok(())
}

fn publish(delivery: &Path, out: &Path) -> Result {
    // 交付目录和目标在同一文件系统。仅接受无覆盖提交，平台不支持时保留原件并报错。
    yuki_platform::file_publication::publish_without_replace(delivery, out)
        .map_err(|error| format!("无法独占发布到 {}，{error}", out.display()).into())
}

fn require_new(path: &Path) -> Result {
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
        Ok(_) => Err(format!("已有输出 {}，请用 --out 指定新目录", path.display()).into()),
    }
}

fn instructions(target: &str, version: &str, commit: &str, mode: &str) -> String {
    let (start, data) = match target {
        "x86_64-pc-windows-msvc" => (".\\aoidos-historia.exe", "%LOCALAPPDATA%\\aoidos-historia"),
        "aarch64-apple-darwin" => (
            "./aoidos-historia",
            "$HOME/Library/Application Support/aoidos-historia",
        ),
        _ => (
            "./aoidos-historia",
            "$XDG_DATA_HOME/aoidos-historia 或 $HOME/.local/share/aoidos-historia",
        ),
    };
    let status = if mode == "local" {
        "本地演练，工作区可能含未提交改动。"
    } else {
        "主分支候选，尚待平台验收。"
    };
    format!(
        "往事录 {version} · {target}\n{commit}\n{status}\n\n\
        请完整解包，保留程序旁的 scenarios 目录。从本目录在图形桌面运行 {start} 进入剧本菜单。\n\
        使用 {start} --licenses 查看内置中文字体许可。使用 {start} --smoke --scene letter 执行窗口冒烟。\n\
        玩家数据目录为 {data}。模组放在其中的 scenarios 子目录，存档在 saves 子目录。升级时请保留玩家数据。\n\
        此包包含默认游戏。需要可用的图形驱动，Linux 使用 X11 与 Fontconfig。签名与公证状态以每个平台的验收记录为准。\n\
        项目许可见 LICENSE，第三方材料见 THIRD-PARTY-NOTICES.txt 和 licenses 目录。\n"
    )
}
