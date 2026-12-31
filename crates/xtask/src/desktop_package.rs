//! 本机桌面包入口。完整校验通过后才把归档与清单一起移出暂存目录。

use std::fs;
use std::path::Path;

use manifest::{Manifest, Package, Scene, Target};

use crate::Result;
use crate::paths::Project;
use crate::tools::{Staging, sha256_file};

mod archive;
mod build;
mod candidate;
mod manifest;
mod notices;
mod scenarios;
mod source;
#[cfg(test)]
mod tests;

const APP: &str = "aoidos-historia";
pub(super) const USAGE: &str = "cargo historia-package [build] [--source <完整提交>] [--out <新目录>]\n\
    cargo historia-package verify --dir <交付目录> --source <完整提交> --tag <v版本> --target <目标> --manifest-sha256 <清单摘要> [--unpacked <解包父目录>]\n\
    cargo historia-package collect --dir <三平台目录> --source <完整提交> --tag <v版本> --out <新清单文件>\n\
    cargo historia-package verify-set --dir <三平台目录> --source <完整提交> --tag <v版本> --manifest <汇总清单> --manifest-sha256 <汇总摘要>";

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
    if matches!(
        args,
        ["--help" | "-h"]
            | [
                "build" | "verify" | "collect" | "verify-set",
                "--help" | "-h"
            ]
    ) {
        println!(
            "{USAGE}\nbuild 默认生成本地演练包。指定 --source 构建时要求干净的主分支检出。复验不运行下载的程序，请从可信渠道取得提交、标签和清单摘要。"
        );
        return Ok(());
    }
    if matches!(args, ["verify" | "collect" | "verify-set", ..]) {
        return candidate::run(project.root(), args);
    }
    let options = Options::parse(args)?;
    let target = Target::native()?;
    let commit = source::check(project.root(), options.source, None)?;
    let explicit = options.output.map(|path| project.root().join(path));
    let mode = if options.source.is_some() {
        "candidate"
    } else {
        "local"
    };
    let out = explicit.unwrap_or_else(|| {
        project.root().join("target/historia-package").join(format!(
            "{mode}-{}-{}",
            &commit[..12],
            target.triple
        ))
    });
    let parent = out.parent().ok_or("需要独立的归档输出目录")?;
    require_new(&out)?;
    let files = source::scenario_files(project.root())?;
    let temp = Staging::create(parent, "historia-package")?;
    let content = temp.path().join("content");
    fs::create_dir(&content)?;
    let scenarios = scenarios::stage(project.root(), &content, &files)?;
    let build = build::game(project, target)?;
    let stem = target.stem(&build.version);
    let package = temp.path().join(&stem);
    let delivery = temp.path().join("delivery");
    fs::rename(content, &package)?;
    fs::create_dir(&delivery)?;

    fs::copy(&build.executable, package.join(target.executable))?;
    notices::stage(project, &package, &build.dependencies)?;
    fs::write(
        package.join("README.txt"),
        instructions(target, &build.version, &commit, mode),
    )?;

    let name = target.archive(&build.version);
    let archive = delivery.join(&name);
    let members = archive::create(&package, &archive)?;
    let digest = sha256_file(&archive)?;
    let manifest = Manifest {
        schema: 1,
        kind: mode.to_owned(),
        application: APP.to_owned(),
        version: build.version,
        commit,
        target: target.triple.to_owned(),
        profile: "release".to_owned(),
        executable: target.executable.to_owned(),
        scenarios,
        archive: name,
        size: fs::metadata(&archive)?.len(),
        sha256: digest,
        files: members,
    };
    candidate::validate_contents(&manifest)?;
    let document = candidate::encode(&manifest)?;
    fs::write(delivery.join(format!("{stem}.json")), &document)?;
    if source::check(project.root(), options.source, Some(temp.path()))? != manifest.commit {
        return Err("打包期间 HEAD 已变化，已放弃输出".into());
    }
    publish(&delivery, &out)?;
    println!(
        "归档 {}\n归档 SHA-256 {}\n清单 {}\n清单 SHA-256 {}",
        out.join(&manifest.archive).display(),
        manifest.sha256,
        out.join(format!("{stem}.json")).display(),
        yuki_xtask::tools::sha256_bytes(&document)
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
        Ok(_) => Err(format!("已有输出 {}，请用 --out 指定新路径", path.display()).into()),
    }
}

fn instructions(target: Target, version: &str, commit: &str, mode: &str) -> String {
    let (start, data) = if target == Target::WINDOWS {
        (".\\aoidos-historia.exe", "%LOCALAPPDATA%\\aoidos-historia")
    } else if target == Target::MACOS {
        (
            "./aoidos-historia",
            "$HOME/Library/Application Support/aoidos-historia",
        )
    } else {
        (
            "./aoidos-historia",
            "$XDG_DATA_HOME/aoidos-historia 或 $HOME/.local/share/aoidos-historia",
        )
    };
    let target = target.triple;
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
