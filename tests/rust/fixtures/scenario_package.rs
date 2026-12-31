//! 复制剧本包到独立暂存目录并修改测试文本。

use std::fs;
use std::io;
use std::path::Path;

use aoidos_platform::normalize_line_endings;
use yuki_platform::staging::Staging;

pub(super) struct ScenarioPackage {
    staging: Staging,
    scene: &'static str,
}

impl ScenarioPackage {
    pub(super) fn copy(source: &Path, label: &str, scene: &'static str) -> io::Result<Self> {
        let staging = Staging::create(&std::env::temp_dir(), label)?;
        copy_dir(source, staging.path())?;
        Ok(Self { staging, scene })
    }

    pub(super) fn path(&self) -> &Path {
        self.staging.path()
    }

    pub(super) fn replace(
        &self,
        relative_path: impl AsRef<Path>,
        original: &str,
        replacement: &str,
    ) -> io::Result<()> {
        let path = self
            .path()
            .join("scenes")
            .join(self.scene)
            .join(relative_path);
        let raw = fs::read_to_string(&path)?;
        let source = normalize_line_endings(&raw);
        assert_eq!(
            source.matches(original).count(),
            1,
            "{} 中应恰好有一处 {original:?}",
            path.display()
        );
        fs::write(path, source.replacen(original, replacement, 1))
    }
}

fn copy_dir(source: &Path, destination: &Path) -> io::Result<()> {
    fs::create_dir_all(destination)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let target = destination.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}
