use super::super::super::Target;
use super::super::tests::{fixture, rejects};
use super::validate;
use crate::Result;

#[test]
fn accepts_official_pack_with_distinct_id_and_directory() -> Result {
    let sample = fixture(Target::WINDOWS);
    validate(&sample.scenarios, &sample.files, &sample.executable)
}

#[test]
fn rejects_scenario_order_identity_and_digest_errors() -> Result {
    let mut sample = fixture(Target::WINDOWS);
    let check = |scenarios: &[_], reason: &str| {
        rejects(
            validate(scenarios, &sample.files, &sample.executable),
            reason,
        )
    };
    sample.scenarios.swap(0, 1);
    check(&sample.scenarios, "严格排序")?;
    sample.scenarios.swap(0, 1);
    let first = sample.scenarios[0].scenes[0].clone();
    sample.scenarios[0].scenes.push(first);
    check(&sample.scenarios, "严格排序")?;
    sample.scenarios[0].scenes.pop();
    sample.scenarios[0].scenes[0].digest = "A".repeat(64);
    check(&sample.scenarios, "场景内容摘要")?;
    sample.scenarios[0].id = "bad/id".into();
    check(&sample.scenarios, "ID 无效")
}

#[test]
fn rejects_nonportable_or_unlisted_files_and_path_conflicts_in_either_order() -> Result {
    for (path, reason) in [
        ("scenarios/example/file.", "不可移植"),
        ("scenarios/example/../outside", "文件路径无效"),
        ("scenarios/example/AUX.txt", "不可移植"),
        ("scenarios/example/Scenario.toml", "大小写冲突"),
        ("scenarios/example", "必须属于"),
        ("scenarios/example/scenario.toml/data", "目录路径冲突"),
        ("scenarios/example/SCENARIO.TOML/data", "目录路径冲突"),
        ("licenses/NOTICE.txt", "匹配内容摘要"),
        ("extra.txt", "允许的顶层"),
    ] {
        let mut sample = fixture(Target::WINDOWS);
        sample.files.insert(path.to_owned(), "f".repeat(64));
        rejects(
            validate(&sample.scenarios, &sample.files, &sample.executable),
            reason,
        )?;
    }
    Ok(())
}

#[test]
fn every_license_digest_must_match_and_verification_manifest_is_required() -> Result {
    let mut sample = fixture(Target::WINDOWS);
    let name = format!("licenses/{}.txt", "e".repeat(64));
    sample.files.insert(name.clone(), "f".repeat(64));
    rejects(
        validate(&sample.scenarios, &sample.files, &sample.executable),
        "匹配内容摘要",
    )?;
    sample.files.remove(&name);
    sample.files.remove("scenarios/verification/scenario.toml");
    sample
        .files
        .insert("scenarios/other/scenario.toml".into(), "b".repeat(64));
    rejects(
        validate(&sample.scenarios, &sample.files, &sample.executable),
        "verification/scenario.toml",
    )
}

#[test]
fn manifest_rejects_equivalent_unicode_spellings_without_renaming_files() -> Result {
    for (first, second) in [
        ("café/x", "cafe\u{301}/y"),
        ("cafe\u{301}/x", "CAFÉ/y"),
        ("\u{390}/x", "\u{399}\u{308}\u{301}/y"),
        ("가.txt", "\u{1100}\u{1161}.txt"),
    ] {
        let mut sample = fixture(Target::WINDOWS);
        let file = |relative: &str| format!("scenarios/example/{relative}");
        sample.files.insert(file(first), "f".repeat(64));
        validate(&sample.scenarios, &sample.files, &sample.executable)?;
        sample.files.insert(file(second), "e".repeat(64));
        rejects(
            validate(&sample.scenarios, &sample.files, &sample.executable),
            "规范等价",
        )?;
    }
    Ok(())
}

#[test]
fn rejects_different_spellings_of_the_same_parent_directory() -> Result {
    let mut sample = fixture(Target::WINDOWS);
    for file in [
        "scenarios/example/assets/A/x",
        "scenarios/example/assets/a/y",
    ] {
        sample.files.insert(file.into(), "f".repeat(64));
    }
    rejects(
        validate(&sample.scenarios, &sample.files, &sample.executable),
        "大小写冲突",
    )
}
