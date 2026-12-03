//! 执行子进程并保留退出状态和可用的诊断。

use std::fmt;
use std::process::{Child, Command, ExitStatus, Output, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use crate::Result;

#[derive(Debug)]
pub(crate) struct Failure {
    pub(crate) status: ExitStatus,
    command: String,
    diagnostic: String,
}

impl fmt::Display for Failure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{} failed ({}){}",
            self.command, self.status, self.diagnostic
        )
    }
}

impl std::error::Error for Failure {}

fn description(command: &Command) -> String {
    let arguments = command.get_args().collect::<Vec<_>>();
    format!("{:?} {arguments:?}", command.get_program())
}

fn require_success(command: &Command, status: ExitStatus, diagnostic: String) -> Result {
    if status.success() {
        return Ok(());
    }
    Err(Box::new(Failure {
        status,
        command: description(command),
        diagnostic,
    }))
}

pub(crate) fn run(command: &mut Command) -> Result {
    let status = command
        .status()
        .map_err(|error| format!("Could not start {}: {error}", description(command)))?;
    require_success(command, status, String::new())
}

pub(crate) fn output(command: &mut Command) -> Result<Output> {
    let output = command
        .output()
        .map_err(|error| format!("Could not start {}: {error}", description(command)))?;
    if !output.status.success() {
        require_success(
            command,
            output.status,
            format!(
                "\n{}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            ),
        )?;
    }
    Ok(output)
}

pub(crate) fn timed(command: &mut Command, timeout: Duration) -> Result {
    let description = description(command);
    let started = Instant::now();
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // 安装可能启动编译器与构建脚本。单独的进程组让超时清理覆盖整个安装。
        command.process_group(0);
    }
    let mut child = command
        .stdin(Stdio::null())
        .spawn()
        .map_err(|error| format!("Could not start {description}: {error}"))?;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return require_success(command, status, String::new()),
            Ok(None) if started.elapsed() < timeout => thread::sleep(Duration::from_millis(100)),
            outcome => {
                let stopped = stop_tree(&mut child);
                return Err(format!(
                    "{description}: {}. Child cleanup: {stopped:?}",
                    match outcome {
                        Err(error) => format!("could not query process status: {error}"),
                        _ => format!("timed out after {timeout:?}"),
                    }
                )
                .into());
            }
        }
    }
}

fn stop_tree(child: &mut Child) -> Result<ExitStatus> {
    let pid = child.id();
    let tree = if cfg!(windows) {
        Command::new("taskkill.exe")
            .args(["/F", "/T", "/PID", &pid.to_string()])
            .output()
    } else {
        Command::new("/bin/kill")
            .args(["-KILL", "--", &format!("-{pid}")])
            .output()
    };
    match tree {
        Ok(output) if output.status.success() => Ok(child.wait()?),
        // 子进程可以在查询状态与终止进程树之间自然退出。
        _ if let Some(status) = child.try_wait()? => Ok(status),
        error => {
            child.kill()?;
            child.wait()?;
            Err(format!("Could not terminate descendants of PID {pid}: {error:?}").into())
        }
    }
}

#[cfg(all(test, not(miri)))]
mod tests;
