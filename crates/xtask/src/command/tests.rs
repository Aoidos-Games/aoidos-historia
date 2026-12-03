use std::{
    env, fs,
    process::Command,
    thread,
    time::{Duration, Instant},
};

use super::{Failure, output, timed};
use crate::Result;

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
            thread::sleep(Duration::from_secs(10));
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
    let directory = env::temp_dir().join(format!("historia 进程 {}", std::process::id()));
    fs::create_dir(&directory)?;
    let mut process = child("stall")?;
    process.env("HISTORIA_TEST_PROCESS_DIRECTORY", &directory);
    let error = timed(&mut process, Duration::from_secs(2))
        .err()
        .ok_or("child should time out")?;
    let diagnostic = error.to_string();
    let ready = directory.join("ready").is_file();
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(directory.join("active.lock"));
    let tree_stopped = lock.is_ok_and(|lock| {
        let started = Instant::now();
        loop {
            if lock.try_lock().is_ok() {
                return true;
            }
            if started.elapsed() >= Duration::from_secs(2) {
                return false;
            }
            thread::sleep(Duration::from_millis(10));
        }
    });
    fs::remove_dir_all(directory)?;
    assert!(diagnostic.contains("timed out"), "{diagnostic}");
    assert!(diagnostic.contains("Child cleanup: Ok"), "{diagnostic}");
    assert!(
        ready && tree_stopped,
        "the grandchild must release its lock"
    );
    Ok(())
}

fn child(mode: &str) -> Result<Command> {
    let mut child = Command::new(env::current_exe()?);
    child
        .args(["--exact", "command::tests::process_fixture", "--nocapture"])
        .env("HISTORIA_TEST_CHILD", mode);
    Ok(child)
}
