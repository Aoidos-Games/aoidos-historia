//! 读取并校验桌面用户配置，保留未识别的字段名供启动入口报告。

use std::env;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use historia_luau::normalize_locale;
use toml::{Table, Value};

use crate::APP_DIRECTORY;

#[cfg(test)]
mod tests;

const SCHEMA_VERSION: i64 = 1;
const DEFAULT_LANGUAGE: &str = "zh-Hans";
const LANGUAGE_TAG: &str = "a valid language tag string such as \"zh-Hans\" or \"en-US\"";
const DIRECTORY_PATH: &str =
    "a nonempty absolute or relative directory path string without NUL characters";

#[derive(Debug)]
pub(super) struct Settings {
    pub language: String,
    pub save_dir: Option<PathBuf>,
    pub scenarios_dir: Option<PathBuf>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: DEFAULT_LANGUAGE.to_owned(),
            save_dir: None,
            scenarios_dir: None,
        }
    }
}

impl Settings {
    pub fn with_cli(self, language: Option<String>, save_dir: Option<PathBuf>) -> Self {
        Self {
            language: language.unwrap_or(self.language),
            save_dir: save_dir.or(self.save_dir),
            ..self
        }
    }
}

#[derive(Debug, Default)]
pub(super) struct UserConfig {
    pub settings: Settings,
    pub unknown_fields: Vec<String>,
}

#[derive(Debug)]
pub(super) struct ConfigError {
    path: PathBuf,
    kind: ConfigErrorKind,
}

#[derive(Debug)]
enum ConfigErrorKind {
    Read(io::Error),
    Parse(toml::de::Error),
    Field {
        name: &'static str,
        expected: &'static str,
    },
    UnsupportedVersion(i64),
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Configuration {}: ", self.path.display())?;
        match &self.kind {
            ConfigErrorKind::Read(error) => write!(f, "cannot read file: {error}"),
            ConfigErrorKind::Parse(error) => write!(f, "invalid TOML: {error}"),
            ConfigErrorKind::Field { name, expected } => {
                write!(f, "field {name:?} must be {expected}")
            }
            ConfigErrorKind::UnsupportedVersion(version) => write!(
                f,
                "unsupported schema_version {version}, expected {SCHEMA_VERSION}"
            ),
        }
    }
}

impl UserConfig {
    pub fn load(path: Option<&Path>) -> Result<Self, ConfigError> {
        let Some(path) = path else {
            return Ok(Self::default());
        };
        let to_error = |kind| ConfigError {
            path: path.to_owned(),
            kind,
        };
        let source = match fs::read_to_string(path) {
            Ok(source) => source,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(to_error(ConfigErrorKind::Read(error))),
        };
        Self::parse(&source, path).map_err(to_error)
    }

    fn parse(source: &str, path: &Path) -> Result<Self, ConfigErrorKind> {
        let mut fields: Table = toml::from_str(source).map_err(ConfigErrorKind::Parse)?;
        let version = fields
            .remove("schema_version")
            .and_then(|value| value.as_integer())
            .ok_or(ConfigErrorKind::Field {
                name: "schema_version",
                expected: "an integer",
            })?;
        if version != SCHEMA_VERSION {
            return Err(ConfigErrorKind::UnsupportedVersion(version));
        }

        let language = take_string(&mut fields, "language", LANGUAGE_TAG)?
            .map(|language| {
                normalize_locale(&language).ok_or(ConfigErrorKind::Field {
                    name: "language",
                    expected: LANGUAGE_TAG,
                })
            })
            .transpose()?
            .unwrap_or_else(|| DEFAULT_LANGUAGE.to_owned());
        let save_dir = take_directory(&mut fields, "save_dir", path)?;
        let scenarios_dir = take_directory(&mut fields, "scenarios_dir", path)?;
        Ok(Self {
            settings: Settings {
                language,
                save_dir,
                scenarios_dir,
            },
            unknown_fields: fields.into_iter().map(|(name, _)| name).collect(),
        })
    }
}

pub(super) fn default_path() -> Option<PathBuf> {
    platform_path(env::consts::OS, |name| env::var_os(name).map(PathBuf::from))
}

fn platform_path(os: &str, lookup: impl Fn(&str) -> Option<PathBuf>) -> Option<PathBuf> {
    let absolute = |name| lookup(name).filter(|path| path.is_absolute());
    let base = match os {
        "windows" => absolute("APPDATA")?,
        "macos" => absolute("HOME")?
            .join("Library")
            .join("Application Support"),
        "linux" => absolute("XDG_CONFIG_HOME")
            .or_else(|| absolute("HOME").map(|home| home.join(".config")))?,
        _ => return None,
    };
    Some(base.join(APP_DIRECTORY).join("config.toml"))
}

fn take_string(
    fields: &mut Table,
    name: &'static str,
    expected: &'static str,
) -> Result<Option<String>, ConfigErrorKind> {
    match fields.remove(name) {
        Some(Value::String(text)) => Ok(Some(text)),
        Some(_) => Err(ConfigErrorKind::Field { name, expected }),
        None => Ok(None),
    }
}

fn take_directory(
    fields: &mut Table,
    name: &'static str,
    config_path: &Path,
) -> Result<Option<PathBuf>, ConfigErrorKind> {
    let Some(text) = take_string(fields, name, DIRECTORY_PATH)? else {
        return Ok(None);
    };
    let directory = PathBuf::from(&text);
    if text.is_empty()
        || text.contains('\0')
        || (!directory.is_absolute()
            && matches!(
                directory.components().next(),
                Some(Component::Prefix(_) | Component::RootDir)
            ))
    {
        return Err(ConfigErrorKind::Field {
            name,
            expected: DIRECTORY_PATH,
        });
    }
    let base = config_path.parent().unwrap_or_else(|| Path::new(""));
    Ok(Some(base.join(directory)))
}
