mod anchors;
mod catalogs;
mod world;

#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;
use std::fs;
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use crate::anchors::AnchorProgram;
use crate::locale::lookup;
use crate::scene::Scene;
use historia_core::{DomainError, Id, Session, SessionCheckpoint, TriggerRules, World};
use serde::{Deserialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};

/// 工作坊临时暂存子目录名，包发现阶段会忽略该目录。
pub const STAGING_DIR: &str = ".workshop";
/// 受管剧本包的清单文件名。
pub const MANIFEST_FILE: &str = "scenario.toml";
/// 受管剧本包的世界数据文件名。
pub const WORLD_FILE: &str = "world.toml";
/// API v3 剧本包的可选锚点声明文件名。
pub const ANCHORS_FILE: &str = "anchors.toml";
/// 受管剧本包的可选场景文件名。
pub const SCENE_FILE: &str = "scene.toml";
/// 受管剧本包的词表子目录名。
pub const LOCALE_DIR: &str = "locales";
/// 受支持的包清单格式版本。
pub const SCHEMA_VERSION: u32 = 1;
const API_VERSION: u32 = 3;
const ANCHORS_API_VERSION: u32 = 3;
/// 包中单个 UTF-8 文件的读取上限。
pub const MAX_TEXT_BYTES: usize = 1024 * 1024;

/// 已校验的剧本数据、词表与入口源码。
#[derive(Clone, Debug)]
pub struct Scenario {
    pub id: Id,
    pub version: String,
    pub api_version: u32,
    pub title_key: String,
    pub default_locale: String,
    pub world: World,
    pub triggers: TriggerRules,
    pub catalogs: BTreeMap<String, BTreeMap<String, String>>,
    pub entry_path: PathBuf,
    pub source: String,
    pub scene: Scene,
    pub(crate) anchors: Arc<AnchorProgram>,
    digest: String,
}

/// 与已校验剧本来自同一次读取的源文件内容和路径。
#[derive(Debug)]
pub struct PackageSources {
    editor_schema: Option<u32>,
    paths: Vec<PathBuf>,
    world: String,
    anchors: Option<String>,
    catalogs: BTreeMap<String, (PathBuf, String)>,
}

impl PackageSources {
    /// 返回清单声明的可选编辑模板版本。
    pub fn editor_schema(&self) -> Option<u32> {
        self.editor_schema
    }

    /// 返回包加载阶段校验过的受管相对文件路径清单。
    pub fn paths(&self) -> &[PathBuf] {
        &self.paths
    }

    /// 返回世界数据的原始 TOML 文本。
    pub fn world(&self) -> &str {
        &self.world
    }

    /// 返回受管锚点声明的原始 TOML 文本。
    pub fn anchors(&self) -> Option<&str> {
        self.anchors.as_deref()
    }

    /// 依次提供语言、受管相对路径和原始词表文本。
    pub fn catalogs(&self) -> impl Iterator<Item = (&str, &Path, &str)> {
        self.catalogs
            .iter()
            .map(|(locale, (path, text))| (locale.as_str(), path.as_path(), text.as_str()))
    }
}

impl Scenario {
    /// 按语言路由查找词条，最后查找包的默认语言。
    pub fn text(&self, language: &str, key: &str) -> Option<&str> {
        lookup(language, &self.default_locale, |locale| {
            self.catalogs.get(locale)?.get(key).map(String::as_str)
        })
    }

    /// 返回实际校验和加载的文件内容摘要。
    pub fn content_digest(&self) -> &str {
        &self.digest
    }

    /// 用本包的初始世界、事件规则和种子创建会话。
    ///
    /// # Errors
    /// 剧本声明不合法或初始排程超限时返回领域错误。
    pub fn new_session(&self, seed: u64) -> Result<Session, DomainError> {
        Session::with_triggers(self.world.clone(), self.triggers.clone(), seed)
    }

    /// 用本包恢复会话并校验持久化的锚点阶段、排程和待选来源。调用方负责先核对存档身份和内容摘要。
    ///
    /// # Errors
    /// 检查点与包声明不符或包含无效锚点状态时返回领域错误。
    pub fn restore_session(&self, checkpoint: SessionCheckpoint) -> Result<Session, DomainError> {
        self.anchors.validate_checkpoint(&checkpoint)?;
        Session::restore(self.world.clone(), self.triggers.clone(), checkpoint)
    }
}

/// 构造选择提示使用的剧本词条键。
pub fn choice_key(choice: &Id) -> String {
    format!("choice.{choice}")
}

/// 构造选项标签使用的剧本词条键。
pub fn option_key(option: &Id) -> String {
    format!("option.{option}")
}

/// 从清单发现的剧本身份与标题键。
#[derive(Debug, PartialEq, Eq)]
pub struct ScenarioSummary {
    pub root: PathBuf,
    pub id: Id,
    pub version: String,
    pub title_key: String,
    pub default_locale: String,
    pub titles: BTreeMap<String, String>,
    pub title_diagnostics: Vec<String>,
}

impl ScenarioSummary {
    /// 按语言路由查找轻量菜单标题，最后查找包的默认语言。
    pub fn title(&self, language: &str) -> Option<&str> {
        lookup(language, &self.default_locale, |locale| {
            self.titles.get(locale).map(String::as_str)
        })
    }
}

/// 不透明的 TOML 解析错误包装，避免向公开 API 暴露第三方错误类型。
#[derive(Debug)]
pub struct TomlError(Box<toml::de::Error>);

impl fmt::Display for TomlError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

impl Error for TomlError {}

/// 保留来源路径的单包或发现目录诊断。
#[derive(Debug)]
pub enum PackageError {
    Io {
        path: PathBuf,
        source: io::Error,
    },
    Toml {
        path: PathBuf,
        source: TomlError,
    },
    Version {
        path: PathBuf,
        field: &'static str,
        found: u32,
        supported: u32,
    },
    Invalid {
        path: PathBuf,
        detail: String,
    },
    Domain {
        path: PathBuf,
        source: DomainError,
    },
    DuplicateVersion {
        path: PathBuf,
        other: PathBuf,
        id: Id,
        version: String,
    },
}

impl fmt::Display for PackageError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, source } => write!(formatter, "{}: {source}", path.display()),
            Self::Toml { path, source } => write!(formatter, "{}: {source}", path.display()),
            Self::Version {
                path,
                field,
                found,
                supported,
            } => write!(
                formatter,
                "{}: unsupported {field} {found}, expected {supported}",
                path.display()
            ),
            Self::Invalid { path, detail } => write!(formatter, "{}: {detail}", path.display()),
            Self::Domain { path, source } => write!(formatter, "{}: {source}", path.display()),
            Self::DuplicateVersion {
                path,
                other,
                id,
                version,
            } => write!(
                formatter,
                "{}: duplicate scenario {id} version {version}, also at {}",
                path.display(),
                other.display()
            ),
        }
    }
}

impl Error for PackageError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::Toml { source, .. } => Some(source),
            Self::Domain { source, .. } => Some(source),
            _ => None,
        }
    }
}

/// 校验包目录并读取 UTF-8 入口。在脚本宿主中编译入口。
///
/// # Errors
/// 文件无法读取、版本不受支持或数据校验失败时返回带来源路径的诊断。
pub fn load(path: &Path) -> Result<Scenario, PackageError> {
    let root = canonical_directory(path)?;
    let mut files = PackageFiles::new(&root);
    let layout = collect_layout(&mut files)?;
    let (scenario, _) = read_scenario(&mut files, layout)?;
    Ok(scenario)
}

/// 加载剧本并保留作者重写包时所需的受管路径和原始文本。
///
/// # Errors
/// 与 [`load`] 相同。
pub fn load_with_sources(path: &Path) -> Result<(Scenario, PackageSources), PackageError> {
    let root = canonical_directory(path)?;
    let mut files = PackageFiles::new(&root);
    let layout = collect_layout(&mut files)?;
    let paths = layout.managed_paths();
    let editor_schema = layout.manifest.editor_schema;
    let has_anchors = layout.has_anchors;
    let (scenario, catalog_paths) = read_scenario(&mut files, layout)?;
    let world = files.take_text(Path::new(WORLD_FILE))?;
    let anchors = has_anchors
        .then(|| files.take_text(Path::new(ANCHORS_FILE)))
        .transpose()?;
    let catalogs = catalog_paths
        .into_iter()
        .map(|(locale, path)| {
            let text = files.take_text(&path)?;
            Ok((locale, (path, text)))
        })
        .collect::<Result<_, PackageError>>()?;
    let sources = PackageSources {
        editor_schema,
        paths,
        world,
        anchors,
        catalogs,
    };
    Ok((scenario, sources))
}

fn read_scenario(
    files: &mut PackageFiles<'_>,
    layout: PackageLayout,
) -> Result<(Scenario, BTreeMap<String, PathBuf>), PackageError> {
    let root = files.root;
    let loaded_catalogs = catalogs::load(
        files,
        layout.locale_files,
        &layout.manifest.default_locale,
        &layout.manifest.title_key,
    )?;
    let catalogs = loaded_catalogs.messages;
    let catalog_paths = loaded_catalogs.paths;
    let (mut world, triggers) = world::load(
        files,
        catalogs[&layout.manifest.default_locale].keys().cloned(),
        layout.manifest.api_version,
    )?;
    if layout.manifest.api_version < 2 && triggers != TriggerRules::default() {
        return Err(invalid(
            &root.join(MANIFEST_FILE),
            "conditional and random events require api_version = 2",
        ));
    }
    catalogs::validate_choice_keys(
        root,
        &catalog_paths,
        &layout.manifest.default_locale,
        &world,
    )?;
    let anchors = if layout.has_anchors {
        anchors::load(files, &mut world, &triggers)?
    } else {
        AnchorProgram::default()
    };
    let source = files.text(&layout.manifest.entry_path)?.to_owned();
    let scene = if layout.has_scene {
        load_scene(files)?
    } else {
        Scene::default()
    };
    let digest = files.digest();
    let scenario = Scenario {
        id: layout.manifest.id,
        version: layout.manifest.version,
        api_version: layout.manifest.api_version,
        title_key: layout.manifest.title_key,
        default_locale: layout.manifest.default_locale,
        world,
        triggers,
        catalogs,
        entry_path: layout.manifest.entry_path,
        source,
        scene,
        anchors: Arc::new(anchors),
        digest,
    };
    Ok((scenario, catalog_paths))
}

/// 按目录路径顺序发现直接子目录的清单，并隔离各包的发现错误。
///
/// # Errors
/// 无法扫描根目录时返回外层错误。无效清单和重复版本在结果中逐项报告。
pub fn discover(root: &Path) -> Result<Vec<Result<ScenarioSummary, PackageError>>, PackageError> {
    let root = canonical_directory(root)?;
    let (paths, errors) = directory_paths(&root)?;
    let mut results: Vec<_> = errors.into_iter().map(Err).collect();
    let mut versions = BTreeMap::<_, Vec<_>>::new();

    for path in paths {
        if path.file_name().is_some_and(|name| name == STAGING_DIR) {
            continue;
        }
        let summary = match discover_one(&root, &path) {
            Ok(Some(summary)) => summary,
            Ok(None) => continue,
            Err(error) => {
                results.push(Err(error));
                continue;
            }
        };
        versions
            .entry((summary.id.clone(), summary.version.clone()))
            .or_default()
            .push((results.len(), path));
        results.push(Ok(summary));
    }

    // 每一份重复清单都必须从可选集合移除，即使它最先被发现。
    for ((id, version), copies) in versions {
        let [(_, first), (_, second), ..] = copies.as_slice() else {
            continue;
        };
        for (index, path) in &copies {
            let other = if path == first { second } else { first };
            results[*index] = Err(PackageError::DuplicateVersion {
                path: path.clone(),
                other: other.clone(),
                id: id.clone(),
                version: version.clone(),
            });
        }
    }
    Ok(results)
}

fn discover_one(root: &Path, path: &Path) -> Result<Option<ScenarioSummary>, PackageError> {
    let file_type = fs::symlink_metadata(path)
        .map_err(|source| io_error(path, source))?
        .file_type();
    if !file_type.is_dir() && !file_type.is_symlink() {
        return Ok(None);
    }
    let target = contained_path(root, path)?;
    let metadata = fs::metadata(&target).map_err(|source| io_error(path, source))?;
    if !metadata.is_dir() {
        return Ok(None);
    }
    let manifest = Manifest::load(&target)?;
    let (titles, title_diagnostics) = read_titles(&target, &manifest);
    Ok(Some(ScenarioSummary {
        root: path.to_path_buf(),
        id: manifest.id,
        version: manifest.version,
        title_key: manifest.title_key,
        default_locale: manifest.default_locale,
        titles,
        title_diagnostics,
    }))
}

fn read_titles(root: &Path, manifest: &Manifest) -> (BTreeMap<String, String>, Vec<String>) {
    let locale_files = match catalogs::locale_files(root) {
        Ok(files) => files,
        Err(error) => {
            return (BTreeMap::new(), vec![error.to_string()]);
        }
    };
    let mut titles = BTreeMap::new();
    let mut diagnostics = locale_files
        .diagnostics
        .into_iter()
        .map(|error| error.to_string())
        .collect::<Vec<_>>();
    for catalogs::LocaleFile { locale, relative } in locale_files.files {
        match read_toml::<catalogs::CatalogData>(root, &relative) {
            Ok(catalog) if !locale_files.collisions.contains(&locale) => {
                let Some(title) = catalog.messages.get(&manifest.title_key) else {
                    continue;
                };
                titles.insert(locale, title.clone());
            }
            Ok(_) => {}
            Err(error) => diagnostics.push(error.to_string()),
        }
    }
    if !titles.contains_key(&manifest.default_locale) {
        diagnostics.push(format!(
            "{}: missing title key {:?} for default locale {}",
            root.join("locales").display(),
            manifest.title_key,
            manifest.default_locale,
        ));
    }
    (titles, diagnostics)
}

fn directory_paths(directory: &Path) -> Result<(Vec<PathBuf>, Vec<PackageError>), PackageError> {
    let entries = fs::read_dir(directory).map_err(|source| io_error(directory, source))?;
    let mut paths = Vec::new();
    let mut errors = Vec::new();
    for entry in entries {
        match entry {
            Ok(entry) => paths.push(entry.path()),
            Err(source) => errors.push(io_error(directory, source)),
        }
    }
    paths.sort();
    Ok((paths, errors))
}

struct Manifest {
    id: Id,
    version: String,
    api_version: u32,
    default_locale: String,
    title_key: String,
    entry_path: PathBuf,
    editor_schema: Option<u32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ManifestData {
    id: String,
    version: String,
    schema_version: u32,
    api_version: u32,
    default_locale: String,
    title_key: String,
    entry: String,
    #[serde(default)]
    editor_schema: Option<u32>,
}

impl Manifest {
    fn load(root: &Path) -> Result<Self, PackageError> {
        let data: ManifestData = read_toml(root, Path::new(MANIFEST_FILE))?;
        Self::validate(root.join(MANIFEST_FILE), data)
    }

    fn validate(path: PathBuf, data: ManifestData) -> Result<Self, PackageError> {
        for (field, found, supported) in [
            ("schema_version", data.schema_version, SCHEMA_VERSION),
            ("api_version", data.api_version, API_VERSION),
        ] {
            let versions = if field == "api_version" {
                1..=supported
            } else {
                supported..=supported
            };
            if !versions.contains(&found) {
                return Err(PackageError::Version {
                    path,
                    field,
                    found,
                    supported,
                });
            }
        }
        if data.version.is_empty()
            || data.version.trim() != data.version
            || data.version.chars().any(char::is_control)
        {
            return Err(invalid(&path, "invalid content version"));
        }
        catalogs::validate_key(&path, &data.title_key)?;
        let default_locale = catalogs::validate_language(&path, &data.default_locale)?;
        Ok(Self {
            id: parse_id(&path, "id", data.id)?,
            version: data.version,
            api_version: data.api_version,
            default_locale,
            title_key: data.title_key,
            entry_path: entry_path(&path, &data.entry)?,
            editor_schema: data.editor_schema,
        })
    }
}

fn entry_path(manifest: &Path, value: &str) -> Result<PathBuf, PackageError> {
    let path = Path::new(value);
    if value.contains(['\\', ':'])
        || value.chars().any(char::is_control)
        || path
            .components()
            .any(|component| !matches!(component, Component::Normal(_) | Component::CurDir))
        || path.extension().is_none_or(|extension| extension != "luau")
    {
        return Err(invalid(
            manifest,
            format_args!("entry must be a relative .luau path inside the package: {value:?}"),
        ));
    }
    Ok(path
        .components()
        .filter(|component| matches!(component, Component::Normal(_)))
        .collect())
}

pub(super) fn read_toml<T: DeserializeOwned>(
    root: &Path,
    relative: &Path,
) -> Result<T, PackageError> {
    let text = read_text(root, relative)?;
    parse_toml(root.join(relative), &text)
}

fn parse_toml<T: DeserializeOwned>(path: PathBuf, text: &str) -> Result<T, PackageError> {
    toml::from_str(text).map_err(|source| PackageError::Toml {
        path,
        source: TomlError(Box::new(source)),
    })
}

// 同一次读取既用于解析也用于计算摘要，避免对正在保存的文件再次读取。
pub(super) struct PackageFiles<'a> {
    pub(super) root: &'a Path,
    contents: BTreeMap<String, String>,
}

impl<'a> PackageFiles<'a> {
    fn new(root: &'a Path) -> Self {
        Self {
            root,
            contents: BTreeMap::new(),
        }
    }

    fn normalized_path(&self, relative: &Path) -> Result<String, PackageError> {
        relative
            .iter()
            .map(|component| component.to_str())
            .collect::<Option<Vec<_>>>()
            .map(|parts| parts.join("/"))
            .ok_or_else(|| invalid(&self.root.join(relative), "package path must be UTF-8"))
    }

    pub(super) fn text(&mut self, relative: &Path) -> Result<&str, PackageError> {
        let name = self.normalized_path(relative)?;
        let text = match self.contents.entry(name) {
            std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
            std::collections::btree_map::Entry::Vacant(entry) => {
                entry.insert(read_text(self.root, relative)?)
            }
        };
        Ok(text)
    }

    pub(super) fn toml<T: DeserializeOwned>(&mut self, relative: &Path) -> Result<T, PackageError> {
        let path = self.root.join(relative);
        parse_toml(path, self.text(relative)?)
    }

    fn take_text(&mut self, relative: &Path) -> Result<String, PackageError> {
        self.contents
            .remove(&self.normalized_path(relative)?)
            .ok_or_else(|| invalid(&self.root.join(relative), "package file was not loaded"))
    }

    fn digest(&self) -> String {
        let mut hasher = Sha256::new();
        hasher.update(b"aoidos-historia-scenario-v1\0");
        for (path, content) in &self.contents {
            hasher.update((path.len() as u64).to_le_bytes());
            hasher.update(path.as_bytes());
            hasher.update((content.len() as u64).to_le_bytes());
            hasher.update(content.as_bytes());
        }
        hasher
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }
}

pub(super) fn read_text(root: &Path, relative: &Path) -> Result<String, PackageError> {
    let path = root.join(relative);
    let target = contained_path(root, &path)?;
    let metadata = fs::metadata(&target).map_err(|source| io_error(&path, source))?;
    if !metadata.is_file() {
        return Err(invalid(&path, "expected a regular file"));
    }
    let file = fs::File::open(target).map_err(|source| io_error(&path, source))?;
    let mut bytes = Vec::new();
    // 多读一个字节区分恰好达到上限和超限，文件增长时仍受读取上限约束。
    file.take(MAX_TEXT_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|source| io_error(&path, source))?;
    if bytes.len() > MAX_TEXT_BYTES {
        return Err(invalid(
            &path,
            format_args!("file exceeds maximum size of {MAX_TEXT_BYTES} bytes"),
        ));
    }
    String::from_utf8(bytes).map_err(|source| {
        io_error(
            &path,
            io::Error::new(io::ErrorKind::InvalidData, source.utf8_error()),
        )
    })
}

fn canonical_directory(path: &Path) -> Result<PathBuf, PackageError> {
    let target = path
        .canonicalize()
        .map_err(|source| io_error(path, source))?;
    let metadata = fs::metadata(&target).map_err(|source| io_error(path, source))?;
    if !metadata.is_dir() {
        return Err(invalid(path, "expected a directory"));
    }
    Ok(target)
}

struct PackageLayout {
    manifest: Manifest,
    locale_files: Vec<catalogs::LocaleFile>,
    has_scene: bool,
    has_anchors: bool,
}

impl PackageLayout {
    fn managed_paths(&self) -> Vec<PathBuf> {
        let mut paths = Vec::with_capacity(self.locale_files.len() + 5);
        paths.push(PathBuf::from(MANIFEST_FILE));
        paths.extend(self.locale_files.iter().map(|file| file.relative.clone()));
        paths.push(PathBuf::from(WORLD_FILE));
        paths.push(self.manifest.entry_path.clone());
        if self.has_scene {
            paths.push(PathBuf::from(SCENE_FILE));
        }
        if self.has_anchors {
            paths.push(PathBuf::from(ANCHORS_FILE));
        }
        paths
    }
}

fn collect_layout(files: &mut PackageFiles<'_>) -> Result<PackageLayout, PackageError> {
    let root = files.root;
    let manifest = Manifest::validate(
        root.join(MANIFEST_FILE),
        files.toml(Path::new(MANIFEST_FILE))?,
    )?;
    let locales = catalogs::locale_files(root)?;
    if let Some(error) = locales.diagnostics.into_iter().next() {
        return Err(error);
    }
    let has_scene = optional_file(&root.join(SCENE_FILE))?;
    let has_anchors =
        manifest.api_version >= ANCHORS_API_VERSION && optional_file(&root.join(ANCHORS_FILE))?;
    Ok(PackageLayout {
        manifest,
        locale_files: locales.files,
        has_scene,
        has_anchors,
    })
}

fn optional_file(path: &Path) -> Result<bool, PackageError> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(io_error(path, error)),
    }
}

/// 读取并计算包受管文件内容的摘要，可与 [`Scenario::content_digest`] 比较。
///
/// # Errors
/// 清单无效、受管布局非法或文件无法读取时返回带来源路径的诊断。
pub fn source_digest(path: &Path) -> Result<String, PackageError> {
    let root = canonical_directory(path)?;
    let mut files = PackageFiles::new(&root);
    let layout = collect_layout(&mut files)?;
    for relative in layout.managed_paths() {
        files.text(&relative)?;
    }
    Ok(files.digest())
}

pub(super) fn contained_path(root: &Path, path: &Path) -> Result<PathBuf, PackageError> {
    let target = path
        .canonicalize()
        .map_err(|source| io_error(path, source))?;
    if !target.starts_with(root) {
        return Err(invalid(path, "path resolves outside its directory"));
    }
    Ok(target)
}

fn load_scene(files: &mut PackageFiles<'_>) -> Result<Scene, PackageError> {
    let scene: Scene = files.toml(Path::new(SCENE_FILE))?;
    scene
        .validate()
        .map_err(|detail| invalid(&files.root.join(SCENE_FILE), detail))?;
    Ok(scene)
}

fn parse_id(path: &Path, field: impl fmt::Display, value: String) -> Result<Id, PackageError> {
    Id::new(value).map_err(|error| invalid(path, format_args!("{field}: {error}")))
}

pub(super) fn invalid(path: &Path, detail: impl fmt::Display) -> PackageError {
    PackageError::Invalid {
        path: path.to_path_buf(),
        detail: detail.to_string(),
    }
}

fn io_error(path: &Path, source: io::Error) -> PackageError {
    PackageError::Io {
        path: path.to_path_buf(),
        source,
    }
}
