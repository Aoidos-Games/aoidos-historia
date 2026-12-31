use super::super::{Package, Scene};
use super::*;

const SOURCE: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const RELEASE: Release<'static> = Release {
    source: SOURCE,
    version: "1.2.3",
};

// 样本只用于清单和摘要契约，不包含可以运行的程序。
fn payload(target: Target) -> &'static [u8] {
    if target == Target::LINUX {
        b"\x1f\x8b\x08\x00linux"
    } else {
        b"PK\x03\x04sample"
    }
}

pub(super) fn fixture(target: Target) -> Manifest {
    let version = RELEASE.version;
    let digest = "c".repeat(64);
    let mut files = std::collections::BTreeMap::new();
    for file in [
        target.executable,
        "README.txt",
        "LICENSE",
        "THIRD-PARTY-NOTICES.txt",
        "licenses/OFL-NotoSansSC.txt",
        "licenses/OFL-NotoSansTC.txt",
        "scenarios/example/scenario.toml",
        "scenarios/verification/scenario.toml",
    ] {
        files.insert(file.to_owned(), "b".repeat(64));
    }
    files.insert(format!("licenses/{digest}.txt"), digest);
    let package = |id: &str, scene: &str| Package {
        id: id.to_owned(),
        version: "0.2.1".to_owned(),
        scenes: vec![Scene {
            id: scene.to_owned(),
            digest: "d".repeat(64),
        }],
    };
    Manifest {
        application: APP.to_owned(),
        archive: target.archive(version),
        commit: SOURCE.to_owned(),
        executable: target.executable.to_owned(),
        files,
        kind: "candidate".to_owned(),
        profile: "release".to_owned(),
        scenarios: vec![
            package("history", "opening"),
            package("verification", "letter"),
        ],
        schema: 1,
        sha256: sha256_bytes(payload(target)),
        size: payload(target).len() as u64,
        target: target.triple.to_owned(),
        version: version.to_owned(),
    }
}

pub(super) fn rejects<T>(result: Result<T>, reason: &str) -> Result {
    let error = result
        .err()
        .ok_or_else(|| format!("未按预期拒绝 {reason}"))?;
    assert!(
        error.to_string().contains(reason),
        "应包含 {reason}，实际错误为 {error}"
    );
    Ok(())
}

#[test]
fn first_version_keeps_original_encoding_and_rejects_duplicate_keys() -> Result {
    let target = Target::WINDOWS;
    let sample = fixture(target);
    let original = serde_json::to_vec_pretty(&serde_json::to_value(&sample)?)?;
    assert_eq!(RELEASE.decode(&original, target)?, sample);
    let text = String::from_utf8(original)?;
    let duplicate = text.replacen(
        "\"files\": {",
        &format!("\"files\": {{\n    \"LICENSE\": \"{}\",", "f".repeat(64)),
        1,
    );
    rejects(RELEASE.decode(duplicate.as_bytes(), target), "标准编码")?;
    let duplicate = text.replacen("\"schema\": 1", "\"schema\": 1, \"schema\": 1", 1);
    rejects(RELEASE.decode(duplicate.as_bytes(), target), "无法解析")
}

#[test]
fn candidate_identity_is_bound_to_expected_source_version_and_target() -> Result {
    let target = Target::LINUX;
    let original = fixture(target);
    let mut wrong = serde_json::to_value(original)?;
    for (field, value, reason) in [
        ("kind", "local", "候选清单"),
        ("profile", "debug", "候选清单"),
        ("commit", &"0".repeat(40), "提交或版本"),
        ("version", "1.2.4", "提交或版本"),
        ("target", Target::MACOS.triple, "目标或文件名"),
        ("archive", "../../copy.tar.gz", "目标或文件名"),
        ("executable", "external", "目标或文件名"),
    ] {
        let correct = wrong[field].take();
        wrong[field] = value.into();
        rejects(RELEASE.decode(&serde_json::to_vec(&wrong)?, target), reason)?;
        wrong[field] = correct;
    }
    Ok(())
}

#[cfg(not(miri))]
mod filesystem;
