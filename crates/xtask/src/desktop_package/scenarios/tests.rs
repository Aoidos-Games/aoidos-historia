use std::fs;
use std::path::{Path, PathBuf};

use super::{inventory, stage};
use crate::Result;
use crate::tools::Staging;

#[test]
fn stage_copies_only_listed_files_and_inventories_official_smoke_scene() -> Result {
    let temporary = Staging::create(&std::env::temp_dir(), "historia desktop scenarios")?;
    let source_checkout = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let source_checkout = source_checkout.canonicalize()?;
    let root = temporary.path().join("source");
    let package = temporary.path().join("package");
    fs::create_dir(&root)?;
    fs::create_dir(&package)?;

    let mut files = Vec::new();
    collect_files(
        &source_checkout.join("scenarios/verification"),
        &source_checkout,
        &mut files,
    )?;
    for relative in &files {
        let destination = root.join(relative);
        fs::create_dir_all(destination.parent().ok_or("源文件没有父目录")?)?;
        fs::copy(source_checkout.join(relative), destination)?;
    }
    let untracked = PathBuf::from("scenarios/verification/untracked.luau");
    let untracked_path = root.join(&untracked);
    fs::write(&untracked_path, "return {}\n")?;

    let catalog = stage(&root, &package, &files)?;
    assert_eq!(catalog.len(), 1);
    assert_eq!(catalog[0]["id"], "verification");
    assert!(
        catalog[0]["scenes"]
            .as_array()
            .is_some_and(|scenes| { scenes.iter().any(|scene| scene["id"] == "letter") })
    );
    assert!(!package.join(untracked).exists());
    Ok(())
}

#[test]
fn inventory_rejects_missing_smoke_scene_and_bad_package() -> Result {
    let temporary = Staging::create(&std::env::temp_dir(), "historia desktop invalid scenarios")?;
    let catalog = temporary.path().join("missing");
    fs::create_dir(&catalog)?;
    let source_checkout = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let source_checkout = source_checkout.canonicalize()?;
    let source_package = source_checkout.join("scenarios/napoleon");
    let mut files = Vec::new();
    collect_files(&source_package, &source_checkout, &mut files)?;
    for relative in &files {
        let destination = catalog.join(relative.strip_prefix("scenarios")?);
        fs::create_dir_all(destination.parent().ok_or("剧本没有父目录")?)?;
        fs::copy(source_checkout.join(relative), destination)?;
    }
    let missing = inventory(&catalog).err().ok_or("漏检冒烟入口")?.to_string();
    assert!(
        missing.contains("verification/letter"),
        "实际错误：{missing}"
    );

    let invalid_catalog = temporary.path().join("invalid");
    fs::create_dir(&invalid_catalog)?;
    fs::create_dir(invalid_catalog.join("unknown"))?;
    fs::write(
        invalid_catalog.join("unknown/scenario.toml"),
        "not = [valid\n",
    )?;
    let error = inventory(&invalid_catalog).err().ok_or("漏检无效清单")?;
    assert!(error.to_string().contains("官方剧本包"), "{error}");
    Ok(())
}

fn collect_files(directory: &Path, root: &Path, files: &mut Vec<PathBuf>) -> Result {
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            collect_files(&path, root, files)?;
        } else if entry.file_type()?.is_file() {
            files.push(path.strip_prefix(root)?.to_path_buf());
        }
    }
    Ok(())
}
