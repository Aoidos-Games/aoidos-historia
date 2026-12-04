use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
    thread,
    time::{Duration, Instant},
};

use super::{Failure, output, timed};
use crate::Result;

static NEXT_TEMP_DIR_ID: AtomicU64 = AtomicU64::new(0);

/// 带唯一计数器的临时测试目录，离开作用域时自动清理。
struct TempDir(PathBuf);

impl TempDir {
    fn create() -> Result<Self> {
        loop {
            let id = NEXT_TEMP_DIR_ID.fetch_add(1, Ordering::Relaxed);
            let path = env::temp_dir().join(format!("historia 进程 {}-{id}", std::process::id()));
            match fs::create_dir(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error.into()),
            }
        }
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn process_fixture() -> Result {
    match env::var("HISTORIA_TEST_CHILD").as_deref() {
        Ok("exit") => {
            println!("fixture stdout");
            eprintln!("fixture stderr");
            std::process::exit(23);
        }
        Ok("stall") => {
            let directory =
                env::var_os("HISTORIA_TEST_PROCESS_DIRECTORY").ok_or("missing test directory")?;
            let mut grandchild = child("grandchild")?.current_dir(directory).spawn()?;
            grandchild.wait()?;
        }
        Ok("grandchild") => {
            let lock = fs::File::create("active.lock")?;
            lock.lock()?;
            fs::write("ready", "")?;
            thread::sleep(Duration::from_secs(30));
        }
        _ => {}
    }
    Ok(())
}

#[test]
fn failed_commands_keep_the_exit_status_and_diagnostics() -> Result {
    let mut process = child("exit")?;
    let error = output(&mut process)
        .err()
        .ok_or("child failure was accepted")?;
    let diagnostic = error.to_string();
    assert_eq!(
        error
            .downcast_ref::<Failure>()
            .and_then(|failure| failure.status.code()),
        Some(23)
    );
    assert!(diagnostic.contains("fixture stdout"));
    assert!(diagnostic.contains("fixture stderr"));
    Ok(())
}

#[test]
fn timed_commands_terminate_the_stalled_process_tree() -> Result {
    // 常规环境下 2 秒足够子/孙进程就绪；若高负载导致启动未完成，则放大超时重试一次，避免 2 秒启动竞争。
    let mut last_diagnostic = String::new();
    for timeout in [Duration::from_secs(2), Duration::from_secs(6)] {
        let directory = TempDir::create()?;
        let mut process = child("stall")?;
        process.env("HISTORIA_TEST_PROCESS_DIRECTORY", directory.path());
        let error = timed(&mut process, timeout)
            .err()
            .ok_or("child should time out")?;
        let diagnostic = error.to_string();
        assert!(diagnostic.contains("timed out"), "{diagnostic}");
        assert!(diagnostic.contains("Child cleanup: Ok"), "{diagnostic}");

        if !directory.path().join("ready").is_file() {
            last_diagnostic = diagnostic;
            continue;
        }
        assert!(
            wait_for_lock_release(
                &directory.path().join("active.lock"),
                Duration::from_secs(5)
            )?,
            "the grandchild must release its lock ({diagnostic})"
        );
        return Ok(());
    }
    Err(format!("grandchild did not become ready before timeout: {last_diagnostic}").into())
}

fn wait_for_lock_release(lock_path: &Path, wait: Duration) -> Result<bool> {
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(lock_path)?;
    let started = Instant::now();
    loop {
        if lock.try_lock().is_ok() {
            return Ok(true);
        }
        if started.elapsed() >= wait {
            return Ok(false);
        }
        thread::sleep(Duration::from_millis(10));
    }
}

fn child(mode: &str) -> Result<Command> {
    let mut child = Command::new(env::current_exe()?);
    child
        .args(["--exact", "command::tests::process_fixture", "--nocapture"])
        .env("HISTORIA_TEST_CHILD", mode);
    Ok(child)
}
