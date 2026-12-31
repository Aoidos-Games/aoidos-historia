//! 从 Cargo 实际输出定位游戏与构建时用到的包。兼容独立的 target 目录。

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::process::Stdio;

use serde_json::Value;

use super::{APP, plain_metadata};
use crate::{Result, command, paths::Project};

pub(super) struct Build {
    pub executable: PathBuf,
    pub version: String,
    pub dependencies: Vec<Value>,
}

pub(super) fn game(project: &Project, target: &str) -> Result<Build> {
    let messages = command::output(
        project
            .cargo()
            .args([
                "build",
                "--locked",
                "--release",
                "--package",
                "historia-bevy",
                "--bin",
                APP,
                "--target",
                target,
                "--message-format=json-render-diagnostics",
            ])
            .stderr(Stdio::inherit()),
    )?;
    let metadata = command::output(project.cargo().args([
        "metadata",
        "--locked",
        "--format-version",
        "1",
        "--filter-platform",
        target,
    ]))?;
    let build = resolve(&messages.stdout, serde_json::from_slice(&metadata.stdout)?)?;
    if !build.executable.is_absolute()
        || build.executable.file_name()
            != Some(std::ffi::OsStr::new(&format!(
                "{APP}{}",
                std::env::consts::EXE_SUFFIX
            )))
        || !plain_metadata(&build.executable)?.is_file()
    {
        return Err(format!("Cargo 未生成预期的 {APP} 可执行文件").into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if build.executable.metadata()?.permissions().mode() & 0o111 == 0 {
            return Err("桌面程序缺少可执行权限".into());
        }
    }
    Ok(build)
}

fn resolve(messages: &[u8], mut metadata: Value) -> Result<Build> {
    let mut compiled = BTreeSet::new();
    let mut game = None;
    for line in messages
        .split(|byte| *byte == b'\n')
        .filter(|line| !line.is_empty())
    {
        let message = serde_json::from_slice::<Value>(line)?;
        if message["reason"] != "compiler-artifact" {
            continue;
        }
        let id = message["package_id"].as_str().ok_or("构建产物缺少包标识")?;
        compiled.insert(id.to_owned());
        if message["target"]["name"] == APP
            && message["target"]["kind"][0] == "bin"
            && message["profile"]["test"] == false
        {
            let path = message["executable"]
                .as_str()
                .ok_or("桌面程序产物没有路径")?;
            if game.replace((id.to_owned(), PathBuf::from(path))).is_some() {
                return Err("同一构建生成了多个桌面程序".into());
            }
        }
    }
    let (app_id, executable) = game.ok_or("缺少桌面程序构建记录")?;
    let members = metadata["workspace_members"]
        .as_array()
        .ok_or("缺少工作区成员")?
        .iter()
        .filter_map(|value| value.as_str().map(str::to_owned))
        .collect::<BTreeSet<_>>();
    let mut dependencies = Vec::new();
    let mut version = None;
    let packages = metadata["packages"]
        .as_array_mut()
        .ok_or("缺少 Cargo 包元数据")?;
    for package in packages {
        let id = package["id"].as_str().ok_or("Cargo 元数据缺少包标识")?;
        if !compiled.remove(id) {
            continue;
        }
        if !members.contains(id) {
            dependencies.push(package.take());
        } else if id == app_id && package["name"] == "historia-bevy" {
            version = package["version"].as_str().map(str::to_owned);
        }
    }
    if let Some(unknown) = compiled.first() {
        return Err(format!("实际构建的包没有出现在锁定元数据中 {unknown}").into());
    }
    let version = version.ok_or("桌面程序不属于当前工作区的 historia-bevy")?;
    dependencies.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
    Ok(Build {
        executable,
        version,
        dependencies,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn artifact(id: &str, target: &str) -> String {
        json!({
            "reason":"compiler-artifact", "package_id":id, "target":{"kind":["bin"],"name":target},
            "executable":"custom/release/game","profile":{"test":false}
        })
        .to_string()
    }

    fn metadata() -> Value {
        json!({
            "workspace_members":["desktop"],
            "packages":[
                {"id":"unused","name":"unrelated"},
                {"id":"desktop","name":"historia-bevy","version":"0.2.1"},
                {"id":"runtime","name":"runtime"}
            ]
        })
    }

    #[test]
    fn version_and_dependencies_come_from_the_compiled_graph() -> Result {
        let messages = [
            artifact("runtime", "helper"),
            artifact("desktop", APP),
            artifact("runtime", "other"),
        ]
        .join("\n");
        let build = resolve(messages.as_bytes(), metadata())?;
        assert_eq!(build.executable, PathBuf::from("custom/release/game"));
        assert_eq!(build.version, "0.2.1");
        assert_eq!(build.dependencies.len(), 1);
        assert_eq!(build.dependencies[0]["name"], "runtime");
        Ok(())
    }

    #[test]
    fn rejects_uncertain_binary_and_incomplete_metadata() -> Result {
        let app = artifact("desktop", APP);
        for (messages, reason) in [
            (artifact("desktop", "other"), "缺少桌面程序"),
            (format!("{app}\n{app}"), "多个桌面程序"),
            (artifact("runtime", APP), "不属于当前工作区"),
            (
                format!("{app}\n{}", artifact("missing", "helper")),
                "锁定元数据",
            ),
        ] {
            let error = resolve(messages.as_bytes(), metadata())
                .err()
                .ok_or("应拒绝含糊的构建结果")?;
            assert!(error.to_string().contains(reason), "{error}");
        }
        Ok(())
    }
}
