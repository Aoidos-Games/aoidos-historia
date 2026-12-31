use super::{check_index_flags, is_full_sha, parse_scenario_records, safe_relative_path};

#[test]
fn candidates_require_fully_visible_index_files() -> crate::Result {
    check_index_flags(b"H first\0H second\0")?;
    for flag in ["S", "h", "s"] {
        let records = format!("H ok\0{flag} changed\0");
        let err = check_index_flags(records.as_bytes())
            .err()
            .ok_or("索引标记未被拒绝")?;
        assert!(err.to_string().contains("changed"), "{err}");
    }
    Ok(())
}

#[test]
fn full_sha_accepts_only_lowercase_hex_with_supported_lengths() {
    assert!(is_full_sha(&"a".repeat(40)));
    assert!(is_full_sha(&"0f".repeat(32)));
    assert!(!is_full_sha(&"A".repeat(40)));
    assert!(!is_full_sha(&"a".repeat(39)));
    assert!(!is_full_sha(&"a".repeat(41)));
    assert!(!is_full_sha(&format!("{}g", "a".repeat(39))));
}

#[test]
fn scenario_paths_accept_unicode_and_reject_unsafe_components() {
    assert!(
        safe_relative_path(
            &mut super::FilePaths::default(),
            "scenarios/中文/故事/main.luau"
        )
        .is_ok()
    );
    for rejected in [
        "",
        "scenario/main.luau",
        "scenarios",
        "scenarios//main.luau",
        "scenarios/./main.luau",
        "scenarios/../main.luau",
        "scenarios\\main.luau",
        "scenarios/a\nb.luau",
        "scenarios/a\tb.luau",
        "scenarios/a\u{1b}b.luau",
        "scenarios/name:stream",
        "scenarios/trailing.",
        "scenarios/NUL.txt",
        "scenarios/aux/a",
        "scenarios/trailing ",
    ] {
        assert!(
            safe_relative_path(&mut super::FilePaths::default(), rejected).is_err(),
            "应拒绝 {rejected:?}"
        );
    }
}

#[test]
fn staged_directories_cannot_change_case_between_files() -> crate::Result {
    let records = concat!(
        "100644 abc 0\tscenarios/a/Images/x\0",
        "100644 abc 0\tscenarios/a/images/y\0"
    );
    let err = parse_scenario_records(records.as_bytes())
        .err()
        .ok_or("目录大小写不一致")?;
    assert!(err.to_string().contains("大小写冲突"), "{err}");
    Ok(())
}

#[test]
fn staged_directories_cannot_use_equivalent_unicode_spellings() -> crate::Result {
    let records = concat!(
        "100644 abc 0\tscenarios/a/café/x\0",
        "100644 abc 0\tscenarios/a/cafe\u{301}/y\0"
    );
    let err = parse_scenario_records(records.as_bytes())
        .err()
        .ok_or("索引接受了同一目录的两种 Unicode 拼写")?;
    assert!(err.to_string().contains("规范等价"), "{err}");
    Ok(())
}

#[test]
fn staged_scenario_records_reject_conflicts_and_non_regular_modes() -> crate::Result {
    let valid = "100644 abcdef 0\tscenarios/中文/main.luau\0";
    let parsed = parse_scenario_records(valid.as_bytes())?;
    assert_eq!(parsed[0].to_string_lossy(), "scenarios/中文/main.luau");

    for invalid in [
        b"100644 abcdef 1\tscenarios/main.luau\0".as_slice(),
        b"100644 abcdef 2\tscenarios/main.luau\0".as_slice(),
        b"120000 abcdef 0\tscenarios/link.luau\0".as_slice(),
        b"160000 abcdef 0\tscenarios/submodule\0".as_slice(),
    ] {
        let message = parse_scenario_records(invalid)
            .err()
            .ok_or("未拒绝异常索引")?
            .to_string();
        assert!(
            message.contains("未合并") || message.contains("普通文件"),
            "{message}"
        );
    }
    Ok(())
}

#[cfg(not(miri))]
#[test]
#[ignore = "显式在临时仓库中核对 Git 候选来源，需要原生 Git"]
fn candidate_checks_original_objects_and_excludes_only_its_own_staging_tree() -> crate::Result {
    use crate::tools::Staging;
    use std::fs;

    let repo = Staging::create(&std::env::temp_dir(), "historia source")?;
    let root = repo.path();
    let git = fixture_git(root);
    git(&["init", "--quiet", "--template=", "--initial-branch=main"])?;
    let file = root.join("source.txt");
    fs::write(&file, "original\n")?;
    git(&["add", "source.txt"])?;
    let original = git(&["commit-tree", &git(&["write-tree"])?, "-m", "original"])?;
    git(&["update-ref", "HEAD", &original])?;
    git(&["update-ref", "refs/remotes/origin/main", &original])?;
    let check = |staging: Option<&std::path::Path>| super::check(root, Some(&original), staging);
    assert_eq!(check(None)?, original);
    for (on, off) in [
        ("--skip-worktree", "--no-skip-worktree"),
        ("--assume-unchanged", "--no-assume-unchanged"),
    ] {
        git(&["update-index", on, "source.txt"])?;
        let error = check(None).err().ok_or("带隐藏索引标记仍通过")?;
        assert!(error.to_string().contains("source.txt"), "{error}");
        git(&["update-index", off, "source.txt"])?;
    }
    {
        let staging = Staging::create(&root.join("交付 目录 [1]"), "historia-package")?;
        fs::write(staging.path().join("bundle"), "pending")?;
        assert_eq!(check(Some(staging.path()))?, original);
        let sibling = Staging::create(&root.join("交付 目录 [1]"), "historia-package")?;
        fs::write(sibling.path().join("other"), "unexpected")?;
        let err = check(Some(staging.path()))
            .err()
            .ok_or("误排除了同级文件")?;
        assert!(err.to_string().contains("工作区不干净"), "{err}");
    }
    fs::write(&file, "different tree\n")?;
    git(&["add", "source.txt"])?;
    let other = git(&["commit-tree", &git(&["write-tree"])?, "-m", "other"])?;
    git(&["replace", &original, &other])?;
    assert_eq!(git(&["rev-parse", "HEAD"])?, original);
    assert!(git(&["status", "--porcelain"])?.is_empty());
    let err = check(None)
        .err()
        .ok_or("替换后的 Git 对象不能代表原始提交")?;
    assert!(err.to_string().contains("工作区不干净"), "{err}");
    Ok(())
}

#[cfg(not(miri))]
fn fixture_git(root: &std::path::Path) -> impl Fn(&[&str]) -> crate::Result<String> + '_ {
    move |args: &[&str]| {
        let mut cmd = super::repository(root);
        // 夹具命令需要保留替换引用行为，以验证普通 Git 看到的工作区确实干净。
        cmd.env_remove("GIT_NO_REPLACE_OBJECTS")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", root.join("no-global-config"))
            .args([
                "-c",
                "user.name=Fixture",
                "-c",
                "user.email=fixture@example.invalid",
            ])
            .args(args);
        Ok(String::from_utf8(crate::command::output(&mut cmd)?.stdout)?
            .trim()
            .to_owned())
    }
}

#[cfg(not(miri))]
#[test]
#[ignore = "显式在临时仓库核对 Git 真实历史，需要原生 Git"]
fn candidate_cannot_gain_main_ancestry_from_grafts() -> crate::Result {
    use crate::tools::Staging;
    use std::fs;

    let repo = Staging::create(&std::env::temp_dir(), "historia ancestry")?;
    let root = repo.path();
    let git = fixture_git(root);
    git(&["init", "--quiet", "--template=", "--initial-branch=main"])?;
    let tree = git(&["write-tree"])?;
    let head = git(&["commit-tree", &tree, "-m", "other root"])?;
    let main = git(&["commit-tree", &tree, "-m", "main root"])?;
    git(&["update-ref", "HEAD", &head])?;
    git(&["update-ref", "refs/remotes/origin/main", &main])?;
    let rejected = || {
        super::check(root, Some(&head), None)
            .err()
            .ok_or("接受了无关历史")
    };
    assert!(
        rejected()?
            .to_string()
            .contains("不在 refs/remotes/origin/main")
    );
    fs::create_dir_all(root.join(".git/info"))?;
    fs::write(root.join(".git/info/grafts"), format!("{main} {head}\n"))?;
    git(&["merge-base", "--is-ancestor", &head, &main])?;
    let error = rejected()?;
    assert!(error.to_string().contains("info/grafts"), "{error}");
    Ok(())
}
