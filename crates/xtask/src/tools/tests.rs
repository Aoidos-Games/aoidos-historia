use super::{Staging, publish, verify_file};
use crate::Result;
use std::fs;

#[test]
fn retries_stage_separately_from_an_interrupted_installer() -> Result {
    let root = Staging::create(&std::env::temp_dir(), "historia interrupted install")?;
    let earlier = Staging::create(&root.0, "same-tool")?;
    fs::write(earlier.0.join("in-progress"), b"partial")?;
    let retry = Staging::create(&root.0, "same-tool")?;
    let installed = root.0.join("same-tool");
    publish(retry, &installed, |path| {
        fs::write(path.join(".complete"), b"verified")?;
        Ok(())
    })?;
    assert_eq!(fs::read(earlier.0.join("in-progress"))?, b"partial");
    assert_eq!(fs::read(installed.join(".complete"))?, b"verified");
    Ok(())
}

#[test]
fn failed_preparation_keeps_the_previous_install_and_cleans_staging() -> Result {
    let root = Staging(std::env::temp_dir().join(format!("historia 工具 {}", std::process::id())));
    let staging_path = root.0.join(".install.staging");
    let installed = root.0.join("install");
    fs::create_dir_all(&staging_path)?;
    fs::create_dir_all(&installed)?;
    fs::write(installed.join("previous"), "old installation")?;

    let staging = Staging(staging_path.clone());
    let error = publish(staging, &installed, |directory| {
        let archive = directory.join("partial.zip");
        fs::write(&archive, b"incomplete download")?;
        verify_file(&archive, "incorrect-digest")?;
        Ok(())
    })
    .err()
    .ok_or("invalid archive was accepted")?;
    assert!(error.to_string().contains("SHA-256 mismatch"));
    assert_eq!(
        fs::read_to_string(installed.join("previous"))?,
        "old installation"
    );
    assert!(!staging_path.exists());

    fs::create_dir(&staging_path)?;
    publish(Staging(staging_path.clone()), &installed, |directory| {
        let marker = directory.join(".complete");
        fs::write(&marker, b"hi")?;
        verify_file(
            &marker,
            "8f434346648f6b96df89dda901c5176b10a6d83961dd3c1ac88b59b2dc327aa4",
        )
    })?;
    assert_eq!(fs::read(installed.join(".complete"))?, b"hi");
    assert!(!installed.join("previous").exists());
    assert!(!staging_path.exists());
    Ok(())
}
