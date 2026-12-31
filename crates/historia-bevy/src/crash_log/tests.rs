//! 本地启动验收只在隔离子进程中安装处理器，不打开窗口，也不修改父进程的环境或日志状态。

use std::env;
use std::error::Error;
use std::ffi::OsString;
use std::fs;
use std::io::{self, Write};
use std::path::Path;
use std::process::{Command, ExitCode};

use aoidos_platform::crash::crash_log_path;
use bevy::prelude::AppExit;
use yuki_platform::staging::Staging;

use super::{APP_DIRECTORY, cache_dir};
use crate::start;

const CHILD: &str = "HISTORIA_TEST_CRASH_LOG_CASE";

#[test]
#[ignore = "仅本地显式运行，隔离验证进程级处理器"]
fn desktop_startup() -> Result<(), Box<dyn Error>> {
    if let Some(case) = env::var_os(CHILD) {
        return check_child(case.to_str().ok_or("未知子进程用例")?);
    }
    for (case, stderr_writable) in [
        ("normal", true),
        ("missing", true),
        ("fallback", true),
        ("unavailable", true),
        ("fallback", false),
        ("unavailable", false),
    ] {
        let staging = Staging::create(&env::temp_dir(), "historia-crash-log")?;
        let directory = staging.path();
        let cache = directory.join("中文缓存");
        let temporary = directory.join("temporary");
        fs::create_dir(&temporary)?;
        if matches!(case, "fallback" | "unavailable") {
            fs::write(&cache, "用普通文件阻止创建缓存目录")?;
        }
        let mut child = Command::new(env::current_exe()?);
        child
            .args([
                "--ignored",
                "--exact",
                "crash_log::tests::desktop_startup",
                "--nocapture",
            ])
            .current_dir(directory)
            .env(CHILD, case)
            .env("TMP", &temporary)
            .env("TEMP", &temporary)
            .env("TMPDIR", &temporary);
        for name in ["LOCALAPPDATA", "XDG_CACHE_HOME", "HOME"] {
            if case == "missing" {
                child.env_remove(name);
            } else {
                child.env(name, &cache);
            }
        }
        if !stderr_writable {
            let (reader, writer) = io::pipe()?;
            drop(reader);
            child.stderr(writer);
            fs::write(directory.join("broken-pipe"), "")?;
        }
        let result = child.output()?;
        let diagnostic = String::from_utf8_lossy(&result.stderr);
        assert!(
            result.status.success(),
            "启动验收失败 {case} stderr_writable={stderr_writable} {diagnostic}"
        );
        assert!(directory.join("completed").is_file(), "未完成用例 {case}");
        if !stderr_writable {
            continue;
        }
        assert_eq!(
            diagnostic.contains("将尝试系统临时目录"),
            matches!(case, "fallback" | "unavailable"),
            "缓存诊断不符 {case}"
        );
        assert_eq!(
            diagnostic.contains("将继续启动"),
            case == "unavailable",
            "安装诊断不符 {case}"
        );
    }
    Ok(())
}

fn check_child(case: &str) -> Result<(), Box<dyn Error>> {
    let root = env::current_dir()?;
    let temporary = env::temp_dir();
    assert_eq!(
        temporary.canonicalize()?,
        root.join("temporary").canonicalize()?
    );
    let cached = cache_dir(APP_DIRECTORY).map(|path| path.join("crashes"));
    if case == "missing" {
        assert!(cached.is_none());
    } else {
        assert_eq!(
            cached.as_ref().and_then(|path| path.file_name()),
            Some(std::ffi::OsStr::new("crashes"))
        );
    }
    if root.join("broken-pipe").exists() {
        assert!(io::stderr().lock().write_all(b"probe").is_err());
    } else {
        check_early_exits(cached.as_deref(), &temporary)?;
    }

    let filename = format!("aoidos-historia-crash-{}.log", std::process::id());
    if case == "unavailable" {
        fs::create_dir(temporary.join(&filename))?;
    }
    let expected = match case {
        "normal" => Some(cached.ok_or("缺少缓存目录")?.join(filename)),
        "missing" | "fallback" => Some(temporary.join(filename)),
        "unavailable" => None,
        _ => return Err("未知启动用例".into()),
    };
    let mut runs = 0;
    let args = [OsString::from("--config"), OsString::from("absent.toml")];
    let code = start(&args, |_, _, _| {
        runs += 1;
        assert_eq!(crash_log_path(), expected);
        if let Some(path) = &expected {
            assert!(path.is_file());
        }
        AppExit::Success
    });
    assert_eq!(runs, 1);
    assert_eq!(code, ExitCode::SUCCESS);
    assert_eq!(crash_log_path(), expected);
    fs::write("completed", "")?;
    Ok(())
}

fn check_early_exits(cached: Option<&Path>, temporary: &Path) -> Result<(), Box<dyn Error>> {
    fs::write("invalid.toml", "schema_version = -1")?;
    for (flags, code) in [
        (&["--help"][..], ExitCode::SUCCESS),
        (&["-h"], ExitCode::SUCCESS),
        (&["--licenses"], ExitCode::SUCCESS),
        (&["--invalid"], ExitCode::FAILURE),
        (&["--config", "invalid.toml"], ExitCode::FAILURE),
    ] {
        let args: Vec<_> = flags.iter().map(OsString::from).collect();
        assert_eq!(
            start(&args, |_, _, _| panic!("提前退出不应启动图形应用")),
            code
        );
        assert_eq!(crash_log_path(), None);
        assert!(!cached.is_some_and(Path::exists));
        assert!(fs::read_dir(temporary)?.next().is_none());
    }
    Ok(())
}
