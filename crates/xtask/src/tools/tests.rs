use std::fs;

use super::{Staging, verify_regular_file};
use crate::Result;

#[test]
fn verify_regular_file_checks_digest_and_rejects_directories() -> Result {
    let root = Staging::create(&std::env::temp_dir(), "historia verify regular file")?;
    let file = root.path().join("marker");
    fs::write(&file, b"hi")?;

    verify_regular_file(
        &file,
        "8f434346648f6b96df89dda901c5176b10a6d83961dd3c1ac88b59b2dc327aa4",
    )?;

    let mismatch = verify_regular_file(&file, "incorrect-digest")
        .err()
        .ok_or("摘要不匹配的文件不应通过校验")?;
    assert!(
        mismatch.to_string().contains("SHA-256"),
        "实际错误：{mismatch}"
    );

    let directory = root.path().join("subdir");
    fs::create_dir(&directory)?;
    let not_regular = verify_regular_file(
        &directory,
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
    )
    .err()
    .ok_or("目录不应通过普通文件校验")?;
    assert!(
        not_regular.to_string().contains("regular file"),
        "实际错误：{not_regular}"
    );
    Ok(())
}
