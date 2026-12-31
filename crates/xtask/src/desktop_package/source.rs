//! 本地桌面包的 Git 来源与剧本文件边界检查。

use super::plain_metadata;
use crate::{Result, command};
use std::path::{Path, PathBuf};
use std::process::Command;

fn repository(root: &Path) -> Command {
    let mut git = Command::new("git");
    // 只读取工作区自己的对象与索引。父进程可能在另一个检出中调用 Cargo。
    git.current_dir(root)
        .args(["--git-dir=.git", "--work-tree=."])
        .env_remove("GIT_INDEX_FILE")
        .env_remove("GIT_COMMON_DIR")
        .env_remove("GIT_GRAFT_FILE")
        .env_remove("GIT_OBJECT_DIRECTORY")
        .env_remove("GIT_ALTERNATE_OBJECT_DIRECTORIES")
        .env("GIT_NO_REPLACE_OBJECTS", "1");
    git
}

/// 核实当前提交，并在候选模式下要求干净且属于远程 main 历史。
pub(super) fn check(root: &Path, expected: Option<&str>, staging: Option<&Path>) -> Result<String> {
    let out = command::output(repository(root).args(["rev-parse", "--verify", "HEAD"]))?;
    let head = String::from_utf8(out.stdout)?.trim_end().to_owned();
    if !is_full_sha(&head) {
        return Err(format!("Git 返回的完整 HEAD 无效 {head:?}").into());
    }

    let Some(expected) = expected else {
        return Ok(head);
    };
    if !is_full_sha(expected) {
        return Err("候选源提交必须是 40 或 64 位小写完整 SHA".into());
    }
    if head != expected {
        return Err(format!("当前 HEAD {head} 与预期源提交 {expected} 不匹配").into());
    }

    let index = command::output(repository(root).args(["ls-files", "-v", "-z"]))?;
    check_index_flags(&index.stdout)?;
    let mut status = repository(root);
    status.args([
        "status",
        "--porcelain=v1",
        "-z",
        "--untracked-files=all",
        "--ignore-submodules=none",
        "--",
        ".",
    ]);
    if let Some(staging) = staging
        && let Ok(relative) = staging.canonicalize()?.strip_prefix(root.canonicalize()?)
    {
        // 输出可位于仓库内的非忽略目录。只跳过本次独占的暂存树，仍检查它的所有同级项。
        let path = relative.to_str().ok_or("暂存目录需要 UTF-8 路径")?;
        let path = path.replace(std::path::MAIN_SEPARATOR, "/");
        status.arg(format!(":(exclude,top,literal){path}"));
    }
    if !command::output(&mut status)?.stdout.is_empty() {
        return Err("候选源工作区不干净：存在暂存、跟踪文件改动或未忽略未跟踪文件".into());
    }

    // 旧式 grafts 独立于替换引用，可能让两个无关提交呈现祖先关系。
    let grafts =
        command::output(repository(root).args(["rev-parse", "--git-path", "info/grafts"]))?;
    let grafts = String::from_utf8(grafts.stdout)?;
    if root
        .join(grafts.trim_end_matches(['\r', '\n']))
        .try_exists()?
    {
        return Err("候选源存在 info/grafts，请在没有历史重写的完整检出中打包".into());
    }
    let ancestry = repository(root)
        .args([
            "merge-base",
            "--is-ancestor",
            "HEAD",
            "refs/remotes/origin/main",
        ])
        .output()?;
    if !ancestry.status.success() {
        let detail = String::from_utf8_lossy(&ancestry.stderr);
        return Err(format!(
            "HEAD 不在 refs/remotes/origin/main 的历史中，或该远程跟踪引用不可用 {}",
            detail.trim()
        )
        .into());
    }
    Ok(head)
}

fn check_index_flags(index: &[u8]) -> Result {
    // ls-files -v 用 S 标出 skip-worktree，所有小写标记表示 assume-unchanged。
    for record in index
        .split(|byte| *byte == 0)
        .filter(|item| !item.is_empty())
    {
        if record[0] == b'S' || record[0].is_ascii_lowercase() {
            return Err(format!(
                "候选源禁止 skip-worktree 或 assume-unchanged 标记，{}",
                String::from_utf8_lossy(record)
            )
            .into());
        }
    }
    Ok(())
}

/// 返回 Git 索引中已跟踪且安全存在的 scenarios 文件。
pub(super) fn scenario_files(root: &Path) -> Result<Vec<PathBuf>> {
    let output =
        command::output(repository(root).args(["ls-files", "--stage", "-z", "--", "scenarios"]))?;

    let files = parse_scenario_records(&output.stdout)?;
    for relative in &files {
        let mut path = root.to_owned();
        for part in relative.iter() {
            path.push(part);
            plain_metadata(&path)?;
        }
        if !path.is_file() {
            return Err(format!("缺少 Git 跟踪的剧本文件 {}", relative.display()).into());
        }
    }
    Ok(files)
}

fn parse_scenario_records(input: &[u8]) -> Result<Vec<PathBuf>> {
    let records = input
        .split(|byte| *byte == 0)
        .filter(|record| !record.is_empty());
    let mut files = Vec::new();
    for record in records {
        let tab = record
            .iter()
            .position(|byte| *byte == b'\t')
            .ok_or("git ls-files --stage 返回了无效记录")?;
        let metadata = std::str::from_utf8(&record[..tab])?;
        let path_text = std::str::from_utf8(&record[tab + 1..])?;
        let mut fields = metadata.split(' ');
        let mode = fields.next().unwrap_or_default();
        fields
            .next()
            .filter(|id| !id.is_empty())
            .ok_or("Git 索引记录缺少对象标识")?;
        let stage = fields.next().ok_or("Git 索引记录缺少 stage")?;
        if fields.next().is_some() || stage != "0" {
            return Err(format!("剧本文件存在未合并索引记录 {path_text:?}").into());
        }
        if mode != "100644" && mode != "100755" {
            return Err(format!("剧本文件不是普通文件，索引模式为 {mode} {path_text:?}").into());
        }

        files.push(safe_relative_path(path_text)?);
    }
    files.sort();
    if files.windows(2).any(|pair| pair[0] == pair[1]) {
        return Err("Git 索引包含重复剧本路径".into());
    }
    Ok(files)
}

fn is_full_sha(value: &str) -> bool {
    matches!(value.len(), 40 | 64)
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn safe_relative_path(value: &str) -> Result<PathBuf> {
    if value.is_empty()
        || value.contains('\\')
        || value.chars().any(char::is_control)
        || value
            .chars()
            .any(|character| "<>:\"|?*".contains(character))
    {
        return Err(format!("剧本路径不是安全的 UTF-8 相对路径 {value:?}").into());
    }
    let mut parts = value.split('/');
    if parts.next() != Some("scenarios") {
        return Err(format!("剧本路径不在 scenarios/ 下 {value:?}").into());
    }
    if parts.clone().next().is_none() {
        return Err(format!("缺少剧本文件名 {value:?}").into());
    }
    for part in parts {
        if part.is_empty() || part == "." || part == ".." || part.ends_with(['.', ' ']) {
            return Err(format!("剧本路径包含异常组件 {value:?}").into());
        }
    }
    Ok(Path::new(value).to_path_buf())
}

#[cfg(test)]
mod tests;
