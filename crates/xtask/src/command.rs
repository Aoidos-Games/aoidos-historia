//! 复用 `aoidos-xtask` 的子进程执行、退出状态与超时进程树清理能力。

pub(crate) use aoidos_xtask::command::{Failure, output, run, timed};

#[cfg(all(test, not(miri)))]
mod tests;
