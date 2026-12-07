//! 解析桌面应用的本地剧本目录并合并清单发现结果。

use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::io;
use std::path::{Path, PathBuf};

use historia_core::Id;
use historia_luau::{PackageError, ScenarioSummary, discover};

use crate::APP_DIRECTORY;

#[cfg(test)]
mod tests;

const CATALOG: &str = "scenarios";
const SMOKE_PACKAGE: &str = "verification";

#[derive(Clone)]
pub(super) struct LocalScenarios {
    primary: PathBuf,
    player: Option<PathBuf>,
    explicit: bool,
}

#[derive(Debug)]
pub(super) struct DiscoveryError {
    pub error: Box<PackageError>,
    pub conflict: Option<(Id, String, Id)>,
}

impl From<PackageError> for DiscoveryError {
    fn from(error: PackageError) -> Self {
        let conflict = match &error {
            PackageError::DuplicateVersion {
                id, version, scene, ..
            } => Some((id.clone(), version.clone(), scene.clone())),
            _ => None,
        };
        Self {
            error: Box::new(error),
            conflict,
        }
    }
}

impl LocalScenarios {
    pub fn new(catalog: Option<PathBuf>) -> Self {
        if let Some(primary) = catalog {
            return Self {
                primary,
                player: None,
                explicit: true,
            };
        }
        let crate_directory = Path::new(env!("CARGO_MANIFEST_DIR"));
        let checkout = crate_directory
            .ancestors()
            .nth(2)
            .unwrap_or(crate_directory);
        let current = env::current_dir().ok();
        let executable = env::current_exe().ok();
        Self {
            primary: primary_catalog(checkout, current.as_deref(), executable.as_deref()),
            player: player_catalog(env::consts::OS, |name| env::var_os(name).map(PathBuf::from)),
            explicit: false,
        }
    }

    pub fn smoke_package(&self) -> PathBuf {
        self.primary.join(SMOKE_PACKAGE)
    }

    pub fn with_player_catalog(mut self, player: Option<PathBuf>) -> Self {
        if !self.explicit {
            self.player = player.or(self.player);
        }
        self
    }

    #[cfg(feature = "workshop")]
    pub fn workshop_catalog(&self) -> Option<PathBuf> {
        if self.explicit {
            Some(self.primary.clone())
        } else {
            self.player.clone()
        }
    }

    pub fn save_directory() -> Option<PathBuf> {
        let player = player_catalog(env::consts::OS, |name| env::var_os(name).map(PathBuf::from))?;
        Some(player.parent()?.join("saves"))
    }

    pub fn official_catalog(&self) -> Option<&Path> {
        (!self.explicit).then_some(self.primary.as_path())
    }

    pub fn is_official(&self, path: &Path) -> bool {
        self.official_catalog()
            .and_then(|catalog| catalog.canonicalize().ok())
            .is_some_and(|primary| path.parent() == Some(primary.as_path()))
    }

    pub fn may_exist(path: &Path) -> bool {
        !matches!(path.try_exists(), Ok(false))
    }

    pub fn discover(&self) -> Vec<Result<ScenarioSummary, DiscoveryError>> {
        let mut scanned = BTreeSet::new();
        let mut results = Vec::new();
        let roots = std::iter::once((&self.primary, false))
            .chain(self.player.iter().map(|path| (path, true)));
        for (root, optional) in roots {
            match root.canonicalize() {
                Ok(path) if scanned.insert(path.clone()) => match discover(&path) {
                    Ok(entries) => results.extend(entries),
                    Err(error) => results.push(Err(error)),
                },
                Ok(_) => {}
                Err(source) if optional && source.kind() == io::ErrorKind::NotFound => {}
                Err(source) => results.push(Err(PackageError::Io {
                    path: root.clone(),
                    source,
                })),
            }
        }
        reject_cross_root_duplicates(&mut results);
        results
            .into_iter()
            .map(|result| result.map_err(Into::into))
            .collect()
    }
}

fn primary_catalog(checkout: &Path, current: Option<&Path>, executable: Option<&Path>) -> PathBuf {
    let installed = executable
        .and_then(Path::parent)
        .unwrap_or(checkout)
        .join(CATALOG);
    // 安装目录存在或出现访问错误时由扫描处理。只有从源码仓库根目录启动才回退到开发剧本。
    if !LocalScenarios::may_exist(&installed)
        && current
            .and_then(|path| path.canonicalize().ok())
            .is_some_and(|current| checkout.canonicalize().is_ok_and(|known| known == current))
    {
        return checkout.join(CATALOG);
    }
    installed
}

fn player_catalog(os: &str, lookup: impl Fn(&str) -> Option<PathBuf>) -> Option<PathBuf> {
    let absolute = |name| lookup(name).filter(|path| path.is_absolute());
    let base = match os {
        "windows" => absolute("LOCALAPPDATA")?,
        "macos" => absolute("HOME")?
            .join("Library")
            .join("Application Support"),
        "linux" => absolute("XDG_DATA_HOME")
            .or_else(|| absolute("HOME").map(|home| home.join(".local").join("share")))?,
        _ => return None,
    };
    Some(base.join(APP_DIRECTORY).join(CATALOG))
}

fn reject_cross_root_duplicates(results: &mut [Result<ScenarioSummary, PackageError>]) {
    let mut versions = BTreeMap::<_, Vec<_>>::new();
    for (index, result) in results.iter().enumerate() {
        let (id, version, scene, path, candidate) = match result {
            Ok(summary) => (
                &summary.id,
                summary.version.as_str(),
                &summary.scene_id,
                &summary.root,
                Some(index),
            ),
            // 已在单个目录内冲突的场景仍占用同一身份，其他目录的副本也不能入选。
            Err(PackageError::DuplicateVersion {
                id,
                version,
                scene,
                path,
                ..
            }) => (id, version.as_str(), scene, path, None),
            Err(_) => continue,
        };
        versions
            .entry((id, version, scene))
            .or_default()
            .push((candidate, path));
    }

    let mut duplicates = Vec::new();
    for ((id, version, scene), copies) in versions {
        let [(_, first), (_, second), ..] = copies.as_slice() else {
            continue;
        };
        for (candidate, path) in copies.iter().copied() {
            if let Some(index) = candidate {
                let other = if path == *first { *second } else { *first };
                duplicates.push((
                    index,
                    PackageError::DuplicateVersion {
                        path: path.clone(),
                        other: other.clone(),
                        id: id.clone(),
                        version: version.to_owned(),
                        scene: scene.clone(),
                    },
                ));
            }
        }
    }
    for (index, error) in duplicates {
        results[index] = Err(error);
    }
}
