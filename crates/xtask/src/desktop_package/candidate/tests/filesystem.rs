use super::*;
use crate::tools::Staging;

fn write_target(root: &Path, target: Target, sample: &Manifest) -> Result<String> {
    let dir = root.join(target.triple);
    fs::create_dir_all(&dir)?;
    let file = dir.join(format!("{}.json", target.stem(RELEASE.version)));
    let bytes = encode(sample)?;
    fs::write(file, &bytes)?;
    fs::write(dir.join(&sample.archive), payload(target))?;
    Ok(sha256_bytes(&bytes))
}

#[test]
fn pair_binds_external_digest_and_checks_archive_bytes_and_directory_members() -> Result {
    let root = Staging::create(&std::env::temp_dir(), "historia candidate")?;
    let target = Target::LINUX;
    let sample = fixture(target);
    let digest = write_target(root.path(), target, &sample)?;
    let dir = root.path().join(target.triple);
    let verify = || RELEASE.verify(&dir, target, Some(&digest));
    assert_eq!(verify()?.manifest, sample);
    rejects(
        RELEASE.verify(&dir, target, Some(&"f".repeat(64))),
        "清单 SHA-256",
    )?;
    let archive = dir.join(&sample.archive);
    fs::write(&archive, b"\x1f\x8b\x08\x00LINUX")?;
    rejects(verify(), "归档 SHA-256")?;
    fs::write(&archive, b"\x1f\x8b\x08\x00")?;
    rejects(verify(), "归档大小")?;
    fs::write(dir.join("extra"), b"extra")?;
    rejects(verify(), "额外项")?;
    Ok(())
}

#[test]
fn verified_set_binds_every_pair_and_keeps_previously_published_file() -> Result {
    let root = Staging::create(&std::env::temp_dir(), "historia delivery")?;
    let input = root.path().join("input");
    for target in Target::ALL {
        write_target(&input, target, &fixture(target))?;
    }
    let out = root.path().join("result.json");
    let collect = |file| {
        run(
            root.path(),
            &[
                "collect", "--source", SOURCE, "--dir", "input", "--tag", "v1.2.3", "--out", file,
            ],
        )
    };
    rejects(collect("input/result.json"), "目录之外")?;
    collect("result.json")?;
    let bytes = fs::read(&out)?;
    let digest = sha256_bytes(&bytes);
    let verify = |hash: &str| {
        run(
            root.path(),
            &[
                "verify-set",
                "--source",
                SOURCE,
                "--dir",
                "input",
                "--tag",
                "v1.2.3",
                "--manifest",
                "result.json",
                "--manifest-sha256",
                hash,
            ],
        )
    };
    verify(&digest)?;
    rejects(verify(&"0".repeat(64)), "清单 SHA-256")?;
    rejects(collect("result.json"), "已有输出")?;
    let value: serde_json::Value = serde_json::from_slice(&bytes)?;
    let entries = value["targets"].as_array().ok_or("未生成目标清单")?;
    assert_eq!(entries.len(), 3);
    for (target, entry) in Target::ALL.into_iter().zip(entries) {
        let expected = fixture(target);
        assert_eq!(entry["target"], target.triple);
        assert_eq!(entry["manifest_sha256"], sha256_bytes(&encode(&expected)?));
        assert_eq!(entry["sha256"], expected.sha256);
    }
    // 另一份内部自洽的候选也不能替代汇总时核对过的文件。
    let target = Target::WINDOWS;
    let mut changed = fixture(target);
    changed
        .files
        .insert("README.txt".to_owned(), "e".repeat(64));
    write_target(&input, target, &changed)?;
    rejects(verify(&digest), "汇总清单不一致")?;
    assert_eq!(fs::read(out)?, bytes);
    Ok(())
}

#[test]
fn collection_requires_all_platforms_and_matching_scenario_files_and_identities() -> Result {
    let root = Staging::create(&std::env::temp_dir(), "historia incomplete")?;
    let input = root.path().join("input");
    for target in [Target::WINDOWS, Target::LINUX] {
        write_target(&input, target, &fixture(target))?;
    }
    let collect = || {
        run(
            root.path(),
            &[
                "collect",
                "--source",
                SOURCE,
                "--dir",
                "input",
                "--tag",
                "v1.2.3",
                "--out",
                "summary.json",
            ],
        )
    };
    rejects(collect(), Target::MACOS.triple)?;
    let target = Target::MACOS;
    let mut changed = fixture(target);
    changed.scenarios[0].version = "0.2.2".to_owned();
    write_target(&input, target, &changed)?;
    rejects(collect(), "官方剧本")?;
    let mut changed = fixture(target);
    changed
        .files
        .insert("scenarios/example/extra".to_owned(), "1".repeat(64));
    write_target(&input, target, &changed)?;
    rejects(collect(), "官方剧本")?;
    assert!(!root.path().join("summary.json").try_exists()?);
    Ok(())
}
