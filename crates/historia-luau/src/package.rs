mod anchors;
mod catalogs;
mod world;

#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fmt;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use aoidos_platform::{
    ContainmentError, PortablePath, canonical_directory as platform_canonical_directory,
    contained_path as platform_contained_path, exists_without_following,
};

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
/// 受管剧本包的可选布局文件名。它描述格子上的素材，不是叙事场景。
pub const SCENE_FILE: &str = "scene.toml";
/// 叙事场景目录名。每个子目录有自己的世界、入口和词表。
pub const SCENES_DIR: &str = "scenes";
/// 受管剧本包的词表子目录名。
pub const LOCALE_DIR: &str = "locales";
/// 受支持的包清单格式版本。
pub const SCHEMA_VERSION: u32 = 2;
const API_VERSION: u32 = 4;
const ANCHORS_API_VERSION: u32 = 3;
const COMBINATORS_API_VERSION: u32 = 4;
/// 包中单个 UTF-8 文件的读取上限。
pub const MAX_TEXT_BYTES: usize = 1024 * 1024;

/// 已校验的剧本数据、词表与入口源码。
#[derive(Clone, Debug)]
pub struct Scenario {
    pub id: Id,
    /// 本次加载的叙事场景。
    pub scene_id: Id,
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
    /// 这一条目录项对应的叙事场景。
    pub scene_id: Id,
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
        scene: Id,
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
            } => {
                if *field == "schema_version" && *found == 1 && *supported == 2 {
                    write!(
                        formatter,
                        "{}: unsupported schema_version 1, expected 2 (migrate flat package to schema_version = 2 with default_scene, [[scenes]], and scenes/<id>/ directories)",
                        path.display()
                    )
                } else {
                    write!(
                        formatter,
                        "{}: unsupported {field} {found}, expected {supported}",
                        path.display()
                    )
                }
            }
            Self::Invalid { path, detail } => write!(formatter, "{}: {detail}", path.display()),
            Self::Domain { path, source } => write!(formatter, "{}: {source}", path.display()),
            Self::DuplicateVersion {
                path,
                other,
                id,
                version,
                scene,
            } => write!(
                formatter,
                "{}: duplicate scenario {id} scene {scene} version {version}, also at {}",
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

/// 校验包目录并读取 `default_scene` 的 UTF-8 入口。
///
/// # Errors
/// 文件无法读取、版本不受支持或数据校验失败时返回带来源路径的诊断。
pub fn load(path: &Path) -> Result<Scenario, PackageError> {
    load_scene(path, None)
}

/// 读取指定叙事场景。`scene` 为空时与 [`load`] 相同。
///
/// # Errors
/// 与 [`load`] 相同。请求的场景未声明时返回 [`PackageError::Invalid`]。
pub fn load_scene(path: &Path, scene: Option<&Id>) -> Result<Scenario, PackageError> {
    let (scenario, _) = read_package(path, scene)?;
    Ok(scenario)
}

/// 按场景 ID 文本读取叙事场景。`scene` 为空时与 [`load`] 相同。
///
/// # Errors
/// 与 [`load_scene`] 相同。场景 ID 不合法时返回 [`PackageError::Invalid`]。
pub fn load_scene_named(path: &Path, scene: Option<&str>) -> Result<Scenario, PackageError> {
    let scene = scene
        .map(|scene| parse_id(path, "scene", scene.to_owned()))
        .transpose()?;
    load_scene(path, scene.as_ref())
}

/// 读取包里的每个场景。
///
/// # Errors
/// 与 [`load`] 相同。任一场景失败时不返回其余场景。
pub fn load_all(path: &Path) -> Result<Vec<Scenario>, PackageError> {
    let root = canonical_directory(path)?;
    let mut files = PackageFiles::new(&root);
    let manifest = Manifest::parse(
        root.join(MANIFEST_FILE),
        files.text(Path::new(MANIFEST_FILE))?,
    )?;
    let scenes = manifest
        .scenes
        .iter()
        .map(|scene| scene.id.clone())
        .collect::<Vec<_>>();
    drop(files);
    scenes
        .iter()
        .map(|scene| load_scene(&root, Some(scene)))
        .collect()
}

/// 加载指定场景，并保留作者重写包时所需的受管路径和原始文本。
///
/// `scene` 为空时加载 `default_scene`。
///
/// # Errors
/// 与 [`load_scene`] 相同。
pub fn load_with_sources(
    path: &Path,
    scene: Option<&Id>,
) -> Result<(Scenario, PackageSources), PackageError> {
    let root = canonical_directory(path)?;
    let mut files = PackageFiles::new(&root);
    let layout = collect_layout(&mut files, scene)?;
    let paths = layout.managed_paths();
    let editor_schema = layout.manifest.editor_schema;
    let has_anchors = layout.has_anchors;
    let world_file = layout.world_file.clone();
    let anchors_file = layout.anchors_file.clone();
    let (scenario, catalog_paths) = read_scenario(&mut files, layout)?;
    let world = files.take_text(&world_file)?;
    let anchors = has_anchors
        .then(|| files.take_text(&anchors_file))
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

fn read_package(
    path: &Path,
    scene: Option<&Id>,
) -> Result<(Scenario, BTreeMap<String, PathBuf>), PackageError> {
    let root = canonical_directory(path)?;
    let mut files = PackageFiles::new(&root);
    let layout = collect_layout(&mut files, scene)?;
    read_scenario(&mut files, layout)
}

fn read_scenario(
    files: &mut PackageFiles<'_>,
    layout: PackageLayout,
) -> Result<(Scenario, BTreeMap<String, PathBuf>), PackageError> {
    let root = files.root;
    let title_key = layout.title_key.clone();
    let loaded_catalogs = catalogs::load(
        files,
        layout.locale_files,
        &layout.manifest.default_locale,
        &title_key,
    )?;
    let catalogs = loaded_catalogs.messages;
    let catalog_paths = loaded_catalogs.paths;
    let (mut world, triggers) = world::load(
        files,
        &layout.world_file,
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
        anchors::load(
            files,
            &layout.anchors_file,
            &mut world,
            &triggers,
            layout.manifest.api_version,
        )?
    } else {
        AnchorProgram::default()
    };
    let source = files.text(&layout.entry_path)?.to_owned();
    let scene = if layout.has_layout {
        load_layout(files, &layout.layout_file)?
    } else {
        Scene::default()
    };
    let digest = files.digest();
    let scenario = Scenario {
        id: layout.manifest.id,
        scene_id: layout.scene_id,
        version: layout.manifest.version,
        api_version: layout.manifest.api_version,
        title_key,
        default_locale: layout.manifest.default_locale,
        world,
        triggers,
        catalogs,
        entry_path: layout.entry_path,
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
        let summaries = match discover_one(&root, &path) {
            Ok(Some(summaries)) => summaries,
            Ok(None) => continue,
            Err(error) => {
                results.push(Err(error));
                continue;
            }
        };
        for summary in summaries {
            versions
                .entry((
                    summary.id.clone(),
                    summary.version.clone(),
                    summary.scene_id.clone(),
                ))
                .or_default()
                .push((results.len(), path.clone()));
            results.push(Ok(summary));
        }
    }

    // 同一包的不同场景不是重复版本。同一场景出现多份时，每一份都从可选集合移除。
    for ((id, version, scene), copies) in versions {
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
                scene: scene.clone(),
            });
        }
    }
    Ok(results)
}

fn discover_one(root: &Path, path: &Path) -> Result<Option<Vec<ScenarioSummary>>, PackageError> {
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
    let mut summaries = Vec::with_capacity(manifest.scenes.len());
    for scene in manifest.scenes {
        let (titles, title_diagnostics) = read_titles(
            &target,
            &scene.title_key,
            &manifest.default_locale,
            &scene.directory.join(LOCALE_DIR),
        );
        summaries.push(ScenarioSummary {
            root: path.to_path_buf(),
            id: manifest.id.clone(),
            scene_id: scene.id,
            version: manifest.version.clone(),
            title_key: scene.title_key,
            default_locale: manifest.default_locale.clone(),
            titles,
            title_diagnostics,
        });
    }
    Ok(Some(summaries))
}

fn read_titles(
    root: &Path,
    title_key: &str,
    default_locale: &str,
    locale_dir: &Path,
) -> (BTreeMap<String, String>, Vec<String>) {
    let locale_files = match catalogs::locale_files(root, locale_dir) {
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
                let Some(title) = catalog.messages.get(title_key) else {
                    continue;
                };
                titles.insert(locale, title.clone());
            }
            Ok(_) => {}
            Err(error) => diagnostics.push(error.to_string()),
        }
    }
    if !titles.contains_key(default_locale) {
        diagnostics.push(format!(
            "{}: missing title key {title_key:?} for default locale {default_locale}",
            root.join(locale_dir).display(),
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

#[derive(Clone)]
struct SceneDecl {
    id: Id,
    title_key: String,
    entry_path: PathBuf,
    directory: PathBuf,
}

struct Manifest {
    id: Id,
    version: String,
    api_version: u32,
    default_locale: String,
    scenes: Vec<SceneDecl>,
    default_scene: Id,
    editor_schema: Option<u32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SceneDeclData {
    id: String,
    title_key: String,
    entry: String,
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
    default_scene: String,
    scenes: Vec<SceneDeclData>,
    #[serde(default)]
    editor_schema: Option<u32>,
}

impl Manifest {
    fn load(root: &Path) -> Result<Self, PackageError> {
        let path = root.join(MANIFEST_FILE);
        let text = read_text(root, Path::new(MANIFEST_FILE))?;
        Self::parse(path, &text)
    }

    fn parse(path: PathBuf, text: &str) -> Result<Self, PackageError> {
        let table: toml::Table = parse_toml(path.clone(), text)?;
        // 先检查 schema_version，避免旧平铺包因缺少 default_scene/scenes 误报 TOML 字段缺失。
        if let Some(found) = table
            .get("schema_version")
            .and_then(toml::Value::as_integer)
            .and_then(|value| u32::try_from(value).ok())
            && found != SCHEMA_VERSION
        {
            return Err(PackageError::Version {
                path,
                field: "schema_version",
                found,
                supported: SCHEMA_VERSION,
            });
        }
        let data: ManifestData = parse_toml(path.clone(), text)?;
        Self::validate(path, data)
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
        let root = path
            .parent()
            .map(Path::to_path_buf)
            .ok_or_else(|| invalid(&path, "manifest has no directory"))?;
        let (scenes, default_scene) =
            scene_declarations(&path, &root, data.default_scene, data.scenes)?;
        Ok(Self {
            id: parse_id(&path, "id", data.id)?,
            version: data.version,
            api_version: data.api_version,
            default_locale,
            scenes,
            default_scene,
            editor_schema: data.editor_schema,
        })
    }
}

fn scene_declarations(
    manifest: &Path,
    root: &Path,
    default_scene: String,
    scenes: Vec<SceneDeclData>,
) -> Result<(Vec<SceneDecl>, Id), PackageError> {
    if scenes.is_empty() {
        return Err(invalid(manifest, "package requires [[scenes]]"));
    }
    if optional_file(&root.join(WORLD_FILE))? {
        return Err(invalid(
            &root.join(WORLD_FILE),
            "move world.toml into each scene directory",
        ));
    }
    if optional_file(&root.join(LOCALE_DIR))? {
        return Err(invalid(
            &root.join(LOCALE_DIR),
            "move locales into each scene directory",
        ));
    }
    let mut seen = BTreeSet::new();
    let mut declared = Vec::with_capacity(scenes.len());
    for scene in scenes {
        catalogs::validate_key(manifest, &scene.title_key)?;
        let id = parse_id(manifest, "scenes.id", scene.id)?;
        if !seen.insert(id.clone()) {
            return Err(invalid(manifest, format_args!("duplicate scene {id}")));
        }
        let directory = PathBuf::from(SCENES_DIR).join(id.as_str());
        let entry_path = entry_path(manifest, &scene.entry)?;
        if !entry_path.starts_with(&directory) {
            return Err(invalid(
                manifest,
                format_args!("scene {id} entry must stay inside {}", directory.display()),
            ));
        }
        declared.push(SceneDecl {
            id,
            title_key: scene.title_key,
            entry_path,
            directory,
        });
    }
    let default_scene = parse_id(manifest, "default_scene", default_scene)?;
    if !seen.contains(&default_scene) {
        return Err(invalid(
            manifest,
            format_args!("default_scene {default_scene} is not declared"),
        ));
    }
    Ok((declared, default_scene))
}

fn entry_path(manifest: &Path, value: &str) -> Result<PathBuf, PackageError> {
    let parsed = PortablePath::parse(value).map_err(|_| {
        invalid(
            manifest,
            format_args!("entry must be a relative .luau path inside the package: {value:?}"),
        )
    })?;
    if parsed.extension() != Some("luau") {
        return Err(invalid(
            manifest,
            format_args!("entry must be a relative .luau path inside the package: {value:?}"),
        ));
    }
    Ok(parsed.to_host_path())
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
        PortablePath::from_relative_path(relative)
            .map(|path| path.as_str().to_owned())
            .map_err(|error| invalid(&self.root.join(relative), error))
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
    platform_canonical_directory(path).map_err(|error| map_containment_error(path, error))
}

struct PackageLayout {
    manifest: Manifest,
    scene_id: Id,
    title_key: String,
    entry_path: PathBuf,
    world_file: PathBuf,
    layout_file: PathBuf,
    anchors_file: PathBuf,
    locale_files: Vec<catalogs::LocaleFile>,
    has_layout: bool,
    has_anchors: bool,
}

impl PackageLayout {
    fn managed_paths(&self) -> Vec<PathBuf> {
        let mut paths = Vec::with_capacity(self.locale_files.len() + 5);
        paths.push(PathBuf::from(MANIFEST_FILE));
        paths.extend(self.locale_files.iter().map(|file| file.relative.clone()));
        paths.push(self.world_file.clone());
        paths.push(self.entry_path.clone());
        if self.has_layout {
            paths.push(self.layout_file.clone());
        }
        if self.has_anchors {
            paths.push(self.anchors_file.clone());
        }
        paths
    }
}

fn collect_layout(
    files: &mut PackageFiles<'_>,
    requested: Option<&Id>,
) -> Result<PackageLayout, PackageError> {
    let root = files.root;
    let manifest = Manifest::parse(
        root.join(MANIFEST_FILE),
        files.text(Path::new(MANIFEST_FILE))?,
    )?;
    let (scene_id, title_key, directory, entry_path) = selected_scene(root, &manifest, requested)?;
    let locale_dir = directory.join(LOCALE_DIR);
    let locales = catalogs::locale_files(root, &locale_dir)?;
    if let Some(error) = locales.diagnostics.into_iter().next() {
        return Err(error);
    }
    let world_file = directory.join(WORLD_FILE);
    let layout_file = directory.join(SCENE_FILE);
    let anchors_file = directory.join(ANCHORS_FILE);
    let has_layout = optional_file(&root.join(&layout_file))?;
    let has_anchors =
        manifest.api_version >= ANCHORS_API_VERSION && optional_file(&root.join(&anchors_file))?;
    Ok(PackageLayout {
        manifest,
        scene_id,
        title_key,
        entry_path,
        world_file,
        layout_file,
        anchors_file,
        locale_files: locales.files,
        has_layout,
        has_anchors,
    })
}

fn selected_scene(
    root: &Path,
    manifest: &Manifest,
    requested: Option<&Id>,
) -> Result<(Id, String, PathBuf, PathBuf), PackageError> {
    let manifest_path = root.join(MANIFEST_FILE);
    let manifest_path = manifest_path.as_path();
    let scene_id = match requested {
        Some(scene) => scene.clone(),
        None => manifest.default_scene.clone(),
    };
    let scene = manifest
        .scenes
        .iter()
        .find(|scene| scene.id == scene_id)
        .ok_or_else(|| invalid(manifest_path, format_args!("unknown scene {scene_id}")))?;
    Ok((
        scene.id.clone(),
        scene.title_key.clone(),
        scene.directory.clone(),
        scene.entry_path.clone(),
    ))
}

fn optional_file(path: &Path) -> Result<bool, PackageError> {
    exists_without_following(path).map_err(|error| io_error(path, error))
}

/// 读取并计算指定场景受管文件的摘要，可与 [`Scenario::content_digest`] 比较。
///
/// `scene` 为空时计算 `default_scene`。
///
/// # Errors
/// 清单无效、受管布局非法或文件无法读取时返回带来源路径的诊断。
pub fn source_digest(path: &Path, scene: Option<&Id>) -> Result<String, PackageError> {
    let root = canonical_directory(path)?;
    let mut files = PackageFiles::new(&root);
    let layout = collect_layout(&mut files, scene)?;
    for relative in layout.managed_paths() {
        files.text(&relative)?;
    }
    Ok(files.digest())
}

pub(super) fn contained_path(root: &Path, path: &Path) -> Result<PathBuf, PackageError> {
    platform_contained_path(root, path).map_err(|error| map_containment_error(path, error))
}

fn map_containment_error(path: &Path, error: ContainmentError) -> PackageError {
    match error {
        ContainmentError::Io(source) => io_error(path, source),
        ContainmentError::NotDirectory | ContainmentError::OutsideRoot => invalid(path, error),
    }
}

fn load_layout(files: &mut PackageFiles<'_>, layout_file: &Path) -> Result<Scene, PackageError> {
    let scene: Scene = files.toml(layout_file)?;
    scene
        .validate()
        .map_err(|detail| invalid(&files.root.join(layout_file), detail))?;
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
