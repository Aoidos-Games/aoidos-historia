use std::collections::BTreeMap;

use super::{inventory_difference, safe_top_name};

#[test]
fn top_level_names_accept_only_safe_ascii_names() {
    for name in [
        "aoidos-historia-0.1.0-x86_64-unknown-linux-gnu",
        "release_1.2",
    ] {
        assert!(safe_top_name(name), "应接受 {name:?}");
    }
    for name in [
        "",
        ".",
        "..",
        "目录",
        "folder name",
        "a/b",
        "a\\b",
        "-bad\nname",
    ] {
        assert!(!safe_top_name(name), "应拒绝 {name:?}");
    }
}

#[test]
fn inventory_difference_reports_missing_extra_and_changed_files() {
    let expected = BTreeMap::from([
        ("keep.txt".to_owned(), "a".repeat(64)),
        ("changed.txt".to_owned(), "b".repeat(64)),
        ("missing.txt".to_owned(), "c".repeat(64)),
    ]);
    let actual = BTreeMap::from([
        ("keep.txt".to_owned(), "a".repeat(64)),
        ("changed.txt".to_owned(), "d".repeat(64)),
        ("extra.txt".to_owned(), "e".repeat(64)),
    ]);
    let difference = inventory_difference(&expected, &actual);
    assert!(difference.contains("missing.txt"));
    assert!(difference.contains("extra.txt"));
    assert!(difference.contains("changed.txt"));
}

#[cfg(not(miri))]
mod filesystem {
    use std::fs;

    use super::super::{inventory, verify_unpacked};
    use super::*;
    use crate::Result;
    use crate::tools::Staging;

    #[test]
    fn wrong_container_cannot_pass_as_a_platform_archive() -> Result {
        let root = Staging::create(&std::env::temp_dir(), "historia wrong extension")?;
        for (name, header) in [
            ("release.zip", [0x1f, 0x8b, 8, 0]),
            ("release.tar.gz", *b"PK\x03\x04"),
        ] {
            let archive = root.path().join(name);
            fs::write(&archive, header)?;
            let error = super::super::verify_archive_file(&archive)
                .err()
                .ok_or("归档格式错误")?;
            assert!(error.to_string().contains("文件头"), "{error}");
        }
        Ok(())
    }

    #[test]
    fn inventory_uses_utf8_slash_paths_and_detects_content_changes() -> Result {
        let root = Staging::create(&std::env::temp_dir(), "historia archive inventory")?;
        let nested = root.path().join("剧本 中文");
        fs::create_dir(&nested)?;
        let file = nested.join("角色 文件.txt");
        fs::write(&file, "first")?;

        let first = inventory(root.path())?;
        assert_eq!(first.len(), 1);
        assert!(first.contains_key("剧本 中文/角色 文件.txt"));

        fs::write(&file, "second")?;
        let second = inventory(root.path())?;
        assert_ne!(first, second);
        assert!(inventory_difference(&first, &second).contains("角色 文件.txt"));

        fs::write(nested.join("extra.bin"), b"extra")?;
        let with_extra = inventory(root.path())?;
        assert!(inventory_difference(&second, &with_extra).contains("extra.bin"));
        Ok(())
    }

    #[test]
    fn verify_unpacked_checks_single_directory_and_file_inventory() -> Result {
        let parent = Staging::create(&std::env::temp_dir(), "historia verify unpacked")?;
        let package = parent.path().join("release_1.2");
        fs::create_dir(&package)?;
        fs::write(package.join("app"), b"app")?;
        let expected = inventory(&package)?;
        verify_unpacked(parent.path(), "release_1.2", &expected, None)?;

        fs::write(package.join("extra"), b"extra")?;
        let error = verify_unpacked(parent.path(), "release_1.2", &expected, None)
            .err()
            .ok_or("应拒绝多余文件")?;
        assert!(error.to_string().contains("多余"));
        Ok(())
    }

    #[test]
    fn verify_unpacked_rejects_unsafe_names_and_extra_parent_entries() -> Result {
        let parent = Staging::create(&std::env::temp_dir(), "historia verify parent")?;
        let package = parent.path().join("release");
        fs::create_dir(&package)?;
        let expected = inventory(&package)?;
        for unsafe_name in ["../release", "release/child", "release\\child", ""] {
            let err = verify_unpacked(parent.path(), unsafe_name, &expected, None)
                .err()
                .ok_or("未拒绝目录名")?;
            assert!(err.to_string().contains("不安全"), "{err}");
        }
        fs::create_dir(package.join("extra"))?;
        let err = verify_unpacked(parent.path(), "release", &expected, None)
            .err()
            .ok_or("未拒绝多余目录")?;
        assert!(err.to_string().contains("空目录"), "{err}");
        fs::write(parent.path().join("unexpected"), b"extra")?;
        let err = verify_unpacked(parent.path(), "release", &expected, None)
            .err()
            .ok_or("未拒绝同级项")?;
        assert!(err.to_string().contains("只能包含"), "{err}");
        Ok(())
    }

    #[test]
    fn verify_unpacked_checks_the_current_contents_of_hard_links() -> Result {
        let temp = Staging::create(&std::env::temp_dir(), "historia hard links")?;
        let parent = temp.path().join("unpacked");
        let package = parent.join("release");
        fs::create_dir_all(&package)?;
        let source = temp.path().join("data");
        fs::write(&source, b"file")?;
        fs::hard_link(&source, package.join("app"))?;
        let expected = inventory(&package)?;
        verify_unpacked(&parent, "release", &expected, None)?;
        fs::write(&source, b"edit")?;
        let err = verify_unpacked(&parent, "release", &expected, None)
            .err()
            .ok_or("硬链接对应内容已经变化")?;
        assert!(err.to_string().contains("摘要不同"), "{err}");
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn verify_unpacked_checks_requested_executable_bit() -> Result {
        use std::os::unix::fs::PermissionsExt;

        let parent = Staging::create(&std::env::temp_dir(), "historia verify executable")?;
        let package = parent.path().join("release");
        fs::create_dir(&package)?;
        let executable = package.join("app");
        fs::write(&executable, b"payload")?;
        let expected = inventory(&package)?;
        fs::set_permissions(&executable, fs::Permissions::from_mode(0o644))?;
        let err = verify_unpacked(parent.path(), "release", &expected, Some("app"))
            .err()
            .ok_or("未检测执行位")?;
        assert!(err.to_string().contains("可执行位"), "{err}");
        fs::set_permissions(&executable, fs::Permissions::from_mode(0o755))?;
        verify_unpacked(parent.path(), "release", &expected, Some("app"))?;
        let err = verify_unpacked(parent.path(), "release", &expected, Some("../app"))
            .err()
            .ok_or("接受了相对跳转")?;
        assert!(err.to_string().contains("路径"), "{err}");
        Ok(())
    }

    #[test]
    fn create_rejects_an_existing_archive_target_without_overwriting() -> Result {
        let package_parent = Staging::create(&std::env::temp_dir(), "historia archive package")?;
        let package = package_parent
            .path()
            .join("aoidos-historia-test-x86_64-test");
        fs::create_dir(&package)?;
        fs::write(package.join("app"), b"app")?;
        let archive_parent =
            Staging::create(&std::env::temp_dir(), "historia archive destination")?;
        let archive = archive_parent.path().join("existing.zip");
        fs::write(&archive, b"preserve me")?;

        let error = super::super::create(&package, &archive)
            .err()
            .ok_or("错误覆盖了已有归档")?;
        assert!(error.to_string().contains("已存在"));
        assert_eq!(fs::read(archive)?, b"preserve me");
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn inventory_rejects_symbolic_links() -> Result {
        use std::os::unix::fs::symlink;

        let root = Staging::create(&std::env::temp_dir(), "historia archive symlink")?;
        fs::write(root.path().join("target"), b"target")?;
        symlink("target", root.path().join("link"))?;
        let error = inventory(root.path()).err().ok_or("应拒绝符号链接")?;
        assert!(error.to_string().contains("符号链接"));
        Ok(())
    }

    #[test]
    #[ignore = "显式本地系统 tar 往返检查，需要当前平台 tar 可用"]
    fn tar_round_trip_handles_unicode_and_spaces_in_parent_paths() -> Result {
        let base = Staging::create(&std::env::temp_dir(), "归档父级 with spaces")?;
        let package_parent = base.path().join("包 staging parent");
        let archive_parent = base.path().join("输出 archive parent");
        fs::create_dir_all(&package_parent)?;
        fs::create_dir_all(&archive_parent)?;
        let package = package_parent.join("aoidos-historia-0.1.0-x86_64-test");
        fs::create_dir(&package)?;
        fs::write(package.join("app"), b"executable payload")?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(package.join("app"), fs::Permissions::from_mode(0o755))?;
        }
        fs::create_dir(package.join("scenarios"))?;
        fs::write(package.join("scenarios/中文 场景.lua"), b"return {}")?;

        let extension = if cfg!(target_os = "linux") {
            "tar.gz"
        } else {
            "zip"
        };
        let archive = archive_parent.join(format!("release.{extension}"));
        let returned = super::super::create(&package, &archive)?;
        assert_eq!(returned, inventory(&package)?);
        assert!(archive.is_file());
        Ok(())
    }
}
