//! 内置工作坊的场景编辑、模板草稿与安全发布。

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use historia_core::Id;

use historia_luau::{
    MAX_TEXT_BYTES, PackageError, PackageSources, Scenario, Scene, Script, ScriptError, discover,
    load, load_with_sources,
};

mod layouts;
mod serializer;
mod source;
mod staging;
mod template;

pub use layouts::{ferry_scene, village_scene};
pub use source::{
    SourceCheck, SourceFingerprint, VerifiedSource, check_source, source_fingerprint,
};

use serializer::write_package;
use staging::{PublishLock, reserve_stage, staging_directory, unique_stage};
use template::{TEMPLATE, ensure_template};

/// 当前内置编辑模板的兼容标记。
pub const EDITOR_SCHEMA: u32 = 1;

/// 可通过工作坊编辑的双选项故事草稿。
#[derive(Clone, Debug)]
pub struct Draft {
    pub id: String,
    /// 发布时写入 `scenes/<scene_id>/` 的叙事场景。
    pub scene_id: String,
    pub version: String,
    pub title: String,
    pub opening: String,
    pub left_option: String,
    pub right_option: String,
    pub left_ending: String,
    pub right_ending: String,
    pub scene: Scene,
    preserved_catalogs: BTreeMap<String, BTreeMap<String, String>>,
    catalog_paths: BTreeMap<String, PathBuf>,
    mode: DraftMode,
}

#[derive(Clone, Debug)]
enum DraftMode {
    Template,
    Package {
        scenario: Arc<Scenario>,
        sources: Arc<PackageSources>,
    },
}

impl Default for Draft {
    fn default() -> Self {
        Self {
            id: "my-story".to_owned(),
            scene_id: "story".to_owned(),
            version: "0.1.0".to_owned(),
            title: "一个新的故事".to_owned(),
            opening: "你来到一处陌生的地方。接下来要怎么做？".to_owned(),
            left_option: "留下来看看".to_owned(),
            right_option: "继续向前走".to_owned(),
            left_ending: "你选择留下，这段相遇有了新的结局。".to_owned(),
            right_ending: "你选择离开，故事在前方继续。".to_owned(),
            scene: ferry_scene(),
            preserved_catalogs: BTreeMap::new(),
            catalog_paths: BTreeMap::new(),
            mode: DraftMode::Template,
        }
    }
}

/// 工作坊草稿读写、兼容性或发布失败。
#[derive(Debug)]
pub enum WorkshopError {
    Package(PackageError),
    Script(ScriptError),
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    Invalid {
        path: PathBuf,
        detail: String,
    },
    Exists(PathBuf),
    SourceChanged(PathBuf),
}

impl WorkshopError {
    /// 返回供桌面工坊附加到本地化提示后的诊断细节。
    pub fn technical_detail(&self) -> String {
        match self {
            Self::Script(error) => error.technical_detail(),
            error => error.to_string(),
        }
    }
}

impl fmt::Display for WorkshopError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Package(error) => error.fmt(f),
            Self::Script(error) => error.fmt(f),
            Self::Io { path, source } => write!(f, "{}: {source}", path.display()),
            Self::Invalid { path, detail } => write!(f, "{}: {detail}", path.display()),
            Self::Exists(path) => write!(f, "目标版本已存在：{}", path.display()),
            Self::SourceChanged(path) => write!(f, "发布期间来源已变更：{}", path.display()),
        }
    }
}

impl Error for WorkshopError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Package(error) => Some(error),
            Self::Script(error) => Some(error),
            Self::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

impl From<PackageError> for WorkshopError {
    fn from(value: PackageError) -> Self {
        Self::Package(value)
    }
}

impl From<ScriptError> for WorkshopError {
    fn from(value: ScriptError) -> Self {
        Self::Script(value)
    }
}

impl Draft {
    /// 从任意有效剧本包恢复可编辑标题与场景的草稿。
    ///
    /// `scene` 为空时打开 `default_scene`。
    ///
    /// # Errors
    /// 包内容无法加载或受支持文件无法安全读取时返回错误。
    pub fn open(path: &Path, scene: Option<&Id>) -> Result<Self, WorkshopError> {
        let (scenario, sources) = load_with_sources(path, scene)?;
        Ok(Self::from_scenario(Arc::new(scenario), sources))
    }

    fn from_scenario(scenario: Arc<Scenario>, sources: PackageSources) -> Self {
        let template_compatible = ensure_template(&scenario, sources.editor_schema()).is_ok();
        let text = |key: &str| {
            scenario
                .text(&scenario.default_locale, key)
                .unwrap_or_default()
                .to_owned()
        };
        let title = text(&scenario.title_key);
        Self {
            id: scenario.id.to_string(),
            scene_id: scenario.scene_id.to_string(),
            version: scenario.version.clone(),
            title,
            opening: text(TEMPLATE.opening_key),
            left_option: text(TEMPLATE.left_option_key),
            right_option: text(TEMPLATE.right_option_key),
            left_ending: text(TEMPLATE.left_ending_key),
            right_ending: text(TEMPLATE.right_ending_key),
            scene: scenario.scene.clone(),
            preserved_catalogs: if template_compatible {
                scenario.catalogs.clone()
            } else {
                BTreeMap::new()
            },
            catalog_paths: if template_compatible {
                sources
                    .catalogs()
                    .map(|(locale, path, _)| (locale.to_owned(), path.to_path_buf()))
                    .collect()
            } else {
                BTreeMap::new()
            },
            mode: if template_compatible {
                DraftMode::Template
            } else {
                DraftMode::Package {
                    scenario,
                    sources: Arc::new(sources),
                }
            },
        }
    }

    /// 报告当前草稿是否可编辑双选项故事正文。
    pub fn can_edit_story(&self) -> bool {
        matches!(self.mode, DraftMode::Template)
    }

    /// 组装临时包并通过正式加载和脚本入口校验，返回独立于磁盘的试玩内容。
    ///
    /// # Errors
    /// 草稿、临时文件、包加载或 Luau 入口校验失败时返回错误。
    pub fn prepare_preview(&self) -> Result<Arc<Scenario>, WorkshopError> {
        validate_draft_contents(self, Path::new("<draft>"))?;
        let cleanup = reserve_stage(&std::env::temp_dir(), "aoidos-preview-")?;
        let stage = cleanup.0.join("package");
        write_package(self, &stage)?;
        validation_candidate(&stage).map(Arc::new)
    }

    /// 校验并发布到 `<id>-<version>` 子目录，保留已存在的其他版本。
    ///
    /// # Errors
    /// 草稿字段或场景无效、目标版本已存在、候选包或 Luau 入口校验失败时返回错误。
    pub fn publish(&self, catalog: &Path) -> Result<PathBuf, WorkshopError> {
        self.publish_with_official(catalog, None)
    }

    /// 发布到用户模组目录，并拒绝与指定官方剧本目录中的同身份版本冲突。
    ///
    /// # Errors
    /// 与 [`Draft::publish`] 相同；官方剧本目录中存在同身份版本时也返回错误。
    pub fn publish_with_official(
        &self,
        catalog: &Path,
        official: Option<&Path>,
    ) -> Result<PathBuf, WorkshopError> {
        self.publish_candidate(catalog, official, || Ok(()))
    }

    fn publish_candidate(
        &self,
        catalog: &Path,
        official: Option<&Path>,
        check_source: impl FnOnce() -> Result<(), WorkshopError>,
    ) -> Result<PathBuf, WorkshopError> {
        validate_draft(self)?;
        fs::create_dir_all(catalog).map_err(|source| io_error(catalog, source))?;
        let catalog = catalog
            .canonicalize()
            .map_err(|source| io_error(catalog, source))?;
        let staging = staging_directory(&catalog)?;
        let _publish_lock = PublishLock::acquire(&staging)?;
        let destination = catalog.join(format!("{}-{}", self.id, self.version));
        for root in std::iter::once(catalog.as_path()).chain(official) {
            if let Some(existing) = conflicting_package(root, &self.id, &self.version)? {
                return Err(WorkshopError::Exists(existing));
            }
        }
        if destination.exists() {
            return Err(WorkshopError::Exists(destination));
        }
        let cleanup = unique_stage(&staging)?;
        let stage = cleanup.0.join("package");
        write_package(self, &stage)?;
        validation_candidate(&stage)?;
        if destination.exists() {
            return Err(WorkshopError::Exists(destination));
        }
        check_source()?;
        fs::rename(&stage, &destination).map_err(|source| {
            if source.kind() == std::io::ErrorKind::AlreadyExists || destination.exists() {
                WorkshopError::Exists(destination.clone())
            } else {
                io_error(&destination, source)
            }
        })?;
        Ok(destination)
    }
}

fn conflicting_package(
    root: &Path,
    id: &str,
    version: &str,
) -> Result<Option<PathBuf>, WorkshopError> {
    if !root.try_exists().map_err(|source| io_error(root, source))? {
        return Ok(None);
    }
    Ok(discover(root)?.into_iter().find_map(|result| match result {
        Ok(summary) if summary.id.as_str() == id && summary.version == version => {
            Some(summary.root)
        }
        Err(PackageError::DuplicateVersion {
            id: occupied_id,
            version: occupied_version,
            path,
            ..
        }) if occupied_id.as_str() == id && occupied_version == version => Some(path),
        _ => None,
    }))
}

fn validate_draft(draft: &Draft) -> Result<(), WorkshopError> {
    let path = PathBuf::from("<draft>");
    Id::new(draft.id.clone()).map_err(|error| invalid(&path, format!("invalid id: {error}")))?;
    let version_parts: Vec<_> = draft.version.split('.').collect();
    if draft.version.len() > 32
        || version_parts.len() != 3
        || version_parts
            .iter()
            .any(|part| part.is_empty() || !part.bytes().all(|byte| byte.is_ascii_digit()))
    {
        return Err(invalid(
            &path,
            "version must contain three dot-separated numeric components (max 32 bytes)",
        ));
    }
    validate_draft_contents(draft, &path)
}

fn validate_draft_contents(draft: &Draft, path: &Path) -> Result<(), WorkshopError> {
    let mut texts = vec![("title", &draft.title)];
    if draft.can_edit_story() {
        texts.extend([
            ("opening", &draft.opening),
            ("left_option", &draft.left_option),
            ("right_option", &draft.right_option),
            ("left_ending", &draft.left_ending),
            ("right_ending", &draft.right_ending),
        ]);
    }
    for (name, value) in texts {
        if value.trim().is_empty() || value.len() > MAX_TEXT_BYTES {
            return Err(invalid(
                path,
                format!("{name} must be non-empty text (max 1 MiB)"),
            ));
        }
    }
    draft
        .scene
        .validate()
        .map_err(|detail| invalid(path, detail))
}

fn validation_candidate(path: &Path) -> Result<Scenario, WorkshopError> {
    let scenario = load(path)?;
    validate_entry_and_session(&scenario, path)?;
    Ok(scenario)
}

fn validate_entry_and_session(scenario: &Scenario, path: &Path) -> Result<(), WorkshopError> {
    Script::new(scenario)?;
    scenario
        .new_session(0)
        .map_err(|error| invalid(path, error.to_string()))?;
    Ok(())
}

fn io_error(path: &Path, source: std::io::Error) -> WorkshopError {
    WorkshopError::Io {
        path: path.to_path_buf(),
        source,
    }
}

fn invalid(path: &Path, detail: impl Into<String>) -> WorkshopError {
    WorkshopError::Invalid {
        path: path.to_path_buf(),
        detail: detail.into(),
    }
}

#[cfg(test)]
mod tests;
