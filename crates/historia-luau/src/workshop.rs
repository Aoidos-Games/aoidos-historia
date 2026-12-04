//! 内置工作坊的场景编辑、模板草稿与安全发布。

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use historia_core::{Id, Minute};
use serde::{Deserialize, Serialize};

use crate::package::{self, PackageError, Scenario};
use crate::{Script, ScriptError};

mod source;

pub use source::{
    SourceCheck, SourceFingerprint, VerifiedSource, check_source, source_fingerprint,
};

/// 当前内置编辑模板的兼容标记。
pub const EDITOR_SCHEMA: u32 = 1;
pub(super) const STAGING_DIR: &str = ".workshop";
const STAGE_MARKER: &str = ".aoidos-workshop-stage";
const MAX_OBJECTS: usize = 48;
const COLUMNS: u8 = 8;
const ROWS: u8 = 6;

/// 场景中可摆放的美术占位物件。
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub enum Prefab {
    Building,
    Tree,
    Wall,
    Boat,
}

/// 一个占用网格单元的场景物件。
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Placement {
    pub kind: Prefab,
    pub x: u8,
    pub y: u8,
}

/// 使用 8×6 网格描述的可编辑场景。
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scene {
    #[serde(default)]
    pub objects: Vec<Placement>,
}

impl Scene {
    /// 返回渡口模板场景。
    pub fn ferry() -> Self {
        Self {
            objects: vec![
                Placement {
                    kind: Prefab::Building,
                    x: 3,
                    y: 2,
                },
                Placement {
                    kind: Prefab::Boat,
                    x: 6,
                    y: 4,
                },
                Placement {
                    kind: Prefab::Tree,
                    x: 1,
                    y: 1,
                },
                Placement {
                    kind: Prefab::Tree,
                    x: 6,
                    y: 1,
                },
            ],
        }
    }

    /// 返回村落模板场景。
    pub fn village() -> Self {
        Self {
            objects: vec![
                Placement {
                    kind: Prefab::Building,
                    x: 2,
                    y: 2,
                },
                Placement {
                    kind: Prefab::Building,
                    x: 5,
                    y: 2,
                },
                Placement {
                    kind: Prefab::Wall,
                    x: 3,
                    y: 4,
                },
                Placement {
                    kind: Prefab::Tree,
                    x: 0,
                    y: 1,
                },
                Placement {
                    kind: Prefab::Tree,
                    x: 7,
                    y: 1,
                },
            ],
        }
    }

    /// 检查边界、占位数量与网格单元唯一性。
    pub fn validate(&self) -> Result<(), String> {
        if self.objects.len() > MAX_OBJECTS {
            return Err(format!("场景物件最多为 {MAX_OBJECTS} 个"));
        }
        let mut cells = BTreeSet::new();
        for placement in &self.objects {
            if placement.x >= COLUMNS || placement.y >= ROWS {
                return Err(format!(
                    "场景位置 ({}, {}) 超出 8×6 网格",
                    placement.x, placement.y
                ));
            }
            if !cells.insert((placement.x, placement.y)) {
                return Err(format!(
                    "场景位置 ({}, {}) 被重复占用",
                    placement.x, placement.y
                ));
            }
        }
        Ok(())
    }
}

/// 可通过工作坊编辑的双选项故事草稿。
#[derive(Clone, Debug)]
pub struct Draft {
    pub id: String,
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
    Package(Arc<Scenario>),
}

impl Default for Draft {
    fn default() -> Self {
        Self {
            id: "my-story".to_owned(),
            version: "0.1.0".to_owned(),
            title: "一个新的故事".to_owned(),
            opening: "你来到一处陌生的地方。接下来要怎么做？".to_owned(),
            left_option: "留下来看看".to_owned(),
            right_option: "继续向前走".to_owned(),
            left_ending: "你选择留下，这段相遇有了新的结局。".to_owned(),
            right_ending: "你选择离开，故事在前方继续。".to_owned(),
            scene: Scene::ferry(),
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
    /// # Errors
    /// 包内容无法加载或受支持文件无法安全读取时返回错误。
    pub fn open(path: &Path) -> Result<Self, WorkshopError> {
        Ok(Self::from_scenario(Arc::new(package::load(path)?)))
    }

    fn from_scenario(scenario: Arc<Scenario>) -> Self {
        let template_compatible = ensure_template(&scenario).is_ok();
        let text = |key: &str| {
            scenario
                .text(&scenario.default_locale, key)
                .unwrap_or_default()
                .to_owned()
        };
        let title = text(&scenario.title_key);
        Self {
            id: scenario.id.to_string(),
            version: scenario.version.clone(),
            title,
            opening: text("event.opening"),
            left_option: text("option.left"),
            right_option: text("option.right"),
            left_ending: text("ending.left"),
            right_ending: text("ending.right"),
            scene: scenario.scene.clone(),
            preserved_catalogs: if template_compatible {
                scenario.catalogs.clone()
            } else {
                BTreeMap::new()
            },
            catalog_paths: if template_compatible {
                scenario.catalog_paths.clone()
            } else {
                BTreeMap::new()
            },
            mode: if template_compatible {
                DraftMode::Template
            } else {
                DraftMode::Package(scenario)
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
    Ok(package::discover(root)?
        .into_iter()
        .find_map(|result| match result {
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

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SceneFile {
    #[serde(default)]
    objects: Vec<Placement>,
}

pub(super) fn load_scene(files: &mut package::PackageFiles<'_>) -> Result<Scene, PackageError> {
    let root = files.root;
    let path = root.join("scene.toml");
    match fs::symlink_metadata(&path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Scene::default()),
        Err(error) => {
            return Err(PackageError::Io {
                path,
                source: error,
            });
        }
        Ok(_) => {}
    }
    let data: SceneFile = files.toml(Path::new("scene.toml"))?;
    let scene = Scene {
        objects: data.objects,
    };
    scene
        .validate()
        .map_err(|detail| package::invalid(&root.join("scene.toml"), detail))?;
    Ok(scene)
}

fn ensure_template(scenario: &Scenario) -> Result<(), WorkshopError> {
    let fail = |detail: &str| WorkshopError::Invalid {
        path: scenario.entry_path.clone(),
        detail: detail.to_owned(),
    };
    if scenario.editor_schema != Some(EDITOR_SCHEMA) || scenario.api_version != 1 {
        return Err(fail("剧本未声明兼容的 editor_schema = 1"));
    }
    if scenario.title_key != "scene.title" || scenario.default_locale != "zh-Hans" {
        return Err(fail("清单不符合工作坊模板"));
    }
    if !known_template_script(&scenario.source) {
        return Err(fail("入口已被手工修改，不能作为模板草稿重新打开"));
    }
    let world = &scenario.world;
    if world.protagonist.as_str() != "player"
        || world.people.len() != 1
        || !world
            .people
            .iter()
            .any(|person| person.as_str() == "player")
        || world.events.len() != 1
        || !world.events.iter().any(|event| event.as_str() == "opening")
        || !world.facts.is_empty()
        || !world.relationships.is_empty()
        || world.choices.len() != 1
        || world
            .choices
            .iter()
            .find(|(choice, _)| choice.as_str() == "reply")
            .is_none_or(|(_, options)| {
                options.iter().map(Id::as_str).collect::<Vec<_>>() != ["left", "right"]
            })
        || world.schedule.len() != 1
        || world.schedule[0].event.as_str() != "opening"
        || world.schedule[0].minute != Minute(0)
    {
        return Err(fail("世界数据不符合工作坊模板"));
    }
    let keys = [
        "scene.title",
        "event.opening",
        "choice.reply",
        "option.left",
        "option.right",
        "ending.left",
        "ending.right",
    ];
    if keys
        .iter()
        .any(|key| scenario.text("zh-Hans", key).is_none())
    {
        return Err(fail("默认语言缺少工作坊模板词条"));
    }
    Ok(())
}

fn known_template_script(source: &str) -> bool {
    source == generated_script()
        || source == include_str!("workshop/fixtures/schema-1-package/main.luau")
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
        if value.trim().is_empty() || value.len() > package::MAX_TEXT_BYTES {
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
    let scenario = package::load(path)?;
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

fn write_package(draft: &Draft, root: &Path) -> Result<(), WorkshopError> {
    fs::create_dir(root.join("locales"))
        .map_err(|source| io_error(&root.join("locales"), source))?;
    if let DraftMode::Package(scenario) = &draft.mode {
        let schema = scenario
            .editor_schema
            .map_or_else(String::new, |schema| format!("editor_schema = {schema}\n"));
        let manifest = format!(
            "id = {}\nversion = {}\nschema_version = 1\napi_version = {}\n{}default_locale = {}\ntitle_key = {}\nentry = {}\n",
            quoted(&draft.id),
            quoted(&draft.version),
            scenario.api_version,
            schema,
            quoted(&scenario.default_locale),
            quoted(&scenario.title_key),
            quoted(&manifest_entry(&scenario.entry_path))
        );
        write_file(root, "scenario.toml", &manifest)?;
        write_file(root, "world.toml", &scenario.world_source)?;
        write_file(root, &scenario.entry_path, &scenario.source)?;
        for (locale, contents) in &scenario.catalog_sources {
            let relative = scenario
                .catalog_paths
                .get(locale)
                .cloned()
                .unwrap_or_else(|| PathBuf::from("locales").join(format!("{locale}.toml")));
            if locale == &scenario.default_locale
                && scenario.text(locale, &scenario.title_key) != Some(draft.title.as_str())
            {
                let mut messages = scenario.catalogs[locale].clone();
                messages.insert(scenario.title_key.clone(), draft.title.clone());
                write_file(root, &relative, &catalog_toml(&messages))?;
            } else {
                write_file(root, &relative, contents)?;
            }
        }
        return write_scene(draft, root);
    }

    let manifest = format!(
        "id = {}\nversion = {}\nschema_version = 1\napi_version = 1\neditor_schema = 1\ndefault_locale = \"zh-Hans\"\ntitle_key = \"scene.title\"\nentry = \"main.luau\"\n",
        quoted(&draft.id),
        quoted(&draft.version)
    );
    write_file(root, "scenario.toml", &manifest)?;
    write_file(
        root,
        "world.toml",
        "protagonist = \"player\"\npeople = [\"player\"]\nevents = [\"opening\"]\n\n[choices]\nreply = [\"left\", \"right\"]\n\n[[schedule]]\nevent = \"opening\"\nminute = 0\n",
    )?;
    write_file(root, "main.luau", &generated_script())?;
    let mut catalogs = draft.preserved_catalogs.clone();
    let default = catalogs.entry("zh-Hans".to_owned()).or_default();
    for (key, value) in [
        ("scene.title", &draft.title),
        ("event.opening", &draft.opening),
        ("option.left", &draft.left_option),
        ("option.right", &draft.right_option),
        ("ending.left", &draft.left_ending),
        ("ending.right", &draft.right_ending),
    ] {
        default.insert(key.to_owned(), value.clone());
    }
    default
        .entry("choice.reply".to_owned())
        .or_insert_with(|| "你会怎么做？".to_owned());
    for (locale, messages) in catalogs {
        let relative = draft
            .catalog_paths
            .get(&locale)
            .cloned()
            .unwrap_or_else(|| PathBuf::from("locales").join(format!("{locale}.toml")));
        write_file(root, relative, &catalog_toml(&messages))?;
    }
    write_scene(draft, root)
}

fn catalog_toml(messages: &BTreeMap<String, String>) -> String {
    let mut output = String::from("[messages]\n");
    for (key, value) in messages {
        output.push_str(&format!("{} = {}\n", quoted(key), quoted(value)));
    }
    output
}

fn manifest_entry(path: &Path) -> String {
    path.components()
        .filter_map(|component| match component {
            std::path::Component::Normal(part) => Some(part.to_string_lossy()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

fn write_scene(draft: &Draft, root: &Path) -> Result<(), WorkshopError> {
    if draft.scene.objects.is_empty() {
        return Ok(());
    }
    let mut output = String::new();
    for object in &draft.scene.objects {
        output.push_str(&format!(
            "[[objects]]\nkind = {}\nx = {}\ny = {}\n\n",
            quoted(match object.kind {
                Prefab::Building => "Building",
                Prefab::Tree => "Tree",
                Prefab::Wall => "Wall",
                Prefab::Boat => "Boat",
            }),
            object.x,
            object.y
        ));
    }
    write_file(root, "scene.toml", &output)
}

fn generated_script() -> String {
    include_str!("workshop/template.luau").to_owned()
}

fn write_file(
    root: &Path,
    relative: impl AsRef<Path>,
    contents: &str,
) -> Result<(), WorkshopError> {
    let path = root.join(relative);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|source| io_error(parent, source))?;
    }
    fs::write(&path, contents).map_err(|source| io_error(&path, source))
}

fn quoted(value: &str) -> String {
    let mut quoted = String::from("\"");
    for character in value.chars() {
        match character {
            '\\' => quoted.push_str("\\\\"),
            '"' => quoted.push_str("\\\""),
            '\u{0008}' => quoted.push_str("\\b"),
            '\t' => quoted.push_str("\\t"),
            '\n' => quoted.push_str("\\n"),
            '\u{000c}' => quoted.push_str("\\f"),
            '\r' => quoted.push_str("\\r"),
            character if character.is_control() => {
                let code = character as u32;
                if code <= 0xffff {
                    quoted.push_str(&format!("\\u{code:04X}"));
                } else {
                    quoted.push_str(&format!("\\U{code:08X}"));
                }
            }
            character => quoted.push(character),
        }
    }
    quoted.push('"');
    quoted
}

fn staging_directory(catalog: &Path) -> Result<PathBuf, WorkshopError> {
    let path = catalog.join(STAGING_DIR);
    match fs::create_dir(&path) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(source) => return Err(io_error(&path, source)),
    }
    let metadata = fs::symlink_metadata(&path).map_err(|source| io_error(&path, source))?;
    if !metadata.is_dir() {
        return Err(invalid(
            &path,
            "expected a local workshop staging directory",
        ));
    }
    Ok(path)
}

fn unique_stage(staging: &Path) -> Result<StageCleanup, WorkshopError> {
    reserve_stage(staging, "")
}

fn reserve_stage(staging: &Path, prefix: &str) -> Result<StageCleanup, WorkshopError> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    for _ in 0..100 {
        let nonce = NEXT.fetch_add(1, Ordering::Relaxed);
        let stage = staging.join(format!("{prefix}{}-{nonce}", std::process::id()));
        match fs::create_dir(&stage) {
            Ok(()) => {
                let cleanup = StageCleanup(stage);
                let marker = cleanup.0.join(STAGE_MARKER);
                fs::File::create_new(&marker).map_err(|source| io_error(&marker, source))?;
                let package = cleanup.0.join("package");
                fs::create_dir(&package).map_err(|source| io_error(&package, source))?;
                return Ok(cleanup);
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(source) => return Err(io_error(&stage, source)),
        }
    }
    Err(invalid(staging, "unable to reserve staging path"))
}

struct PublishLock {
    _file: fs::File,
}
impl PublishLock {
    fn acquire(staging: &Path) -> Result<Self, WorkshopError> {
        let path = staging.join("publish.lock");
        let file = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)
            .map_err(|source| io_error(&path, source))?;
        match file.try_lock() {
            Ok(()) => {
                cleanup_abandoned_stages(staging)?;
                Ok(Self { _file: file })
            }
            Err(fs::TryLockError::WouldBlock) => {
                Err(invalid(&path, "another editor publish is in progress"))
            }
            Err(source) => Err(io_error(&path, source.into())),
        }
    }
}

fn cleanup_abandoned_stages(staging: &Path) -> Result<(), WorkshopError> {
    for entry in fs::read_dir(staging).map_err(|source| io_error(staging, source))? {
        let entry = entry.map_err(|source| io_error(staging, source))?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let Some((pid, nonce)) = name.split_once('-') else {
            continue;
        };
        if pid.is_empty()
            || nonce.is_empty()
            || !pid.bytes().all(|byte| byte.is_ascii_digit())
            || !nonce.bytes().all(|byte| byte.is_ascii_digit())
        {
            continue;
        }
        let path = entry.path();
        let kind = entry
            .file_type()
            .map_err(|source| io_error(&path, source))?;
        if kind.is_dir() && is_abandoned_stage(&path)? {
            fs::remove_dir_all(&path).map_err(|source| io_error(&path, source))?;
        }
    }
    Ok(())
}

fn is_abandoned_stage(path: &Path) -> Result<bool, WorkshopError> {
    let marker = path.join(STAGE_MARKER);
    match fs::symlink_metadata(&marker) {
        Ok(metadata) => return Ok(metadata.is_file() && metadata.len() == 0),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(source) => return Err(io_error(&marker, source)),
    }
    // 旧版直接在数字目录里写包。回收能验证的旧包及尚未写入内容的目录。
    let mut entries = fs::read_dir(path).map_err(|source| io_error(path, source))?;
    if entries
        .next()
        .transpose()
        .map_err(|source| io_error(path, source))?
        .is_none()
    {
        return Ok(true);
    }
    let Ok(scenario) = package::load(path) else {
        return Ok(false);
    };
    let expected = [
        Path::new("scenario.toml"),
        Path::new("world.toml"),
        Path::new("scene.toml"),
        &scenario.entry_path,
    ]
    .into_iter()
    .chain(scenario.catalog_paths.values().map(PathBuf::as_path))
    .map(|relative| path.join(relative))
    .collect::<BTreeSet<_>>();
    let mut directories = vec![path.to_path_buf()];
    while let Some(directory) = directories.pop() {
        for entry in fs::read_dir(&directory).map_err(|source| io_error(&directory, source))? {
            let entry = entry.map_err(|source| io_error(&directory, source))?;
            let child = entry.path();
            let kind = entry
                .file_type()
                .map_err(|source| io_error(&child, source))?;
            if kind.is_file() && expected.contains(&child) {
                continue;
            }
            if kind.is_dir()
                && expected
                    .iter()
                    .any(|file| file != &child && file.starts_with(&child))
            {
                directories.push(child);
            } else {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

struct StageCleanup(PathBuf);

impl Drop for StageCleanup {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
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
