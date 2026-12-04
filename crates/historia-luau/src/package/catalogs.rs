use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use historia_core::World;
use serde::Deserialize;

use crate::locale::normalize_locale;

use super::{
    PackageError, PackageFiles, choice_key, contained_path, invalid, io_error, option_key,
};

const LOCALES: &str = "locales";

type Catalog = BTreeMap<String, String>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CatalogData {
    messages: Catalog,
}

pub(super) struct LocaleFile {
    pub locale: String,
    pub relative: PathBuf,
}

pub(super) struct LocaleFiles {
    pub files: Vec<LocaleFile>,
    pub collisions: BTreeSet<String>,
    pub diagnostics: Vec<PackageError>,
}

pub(super) struct LoadedCatalogs {
    pub messages: BTreeMap<String, Catalog>,
    pub paths: BTreeMap<String, PathBuf>,
}

pub(super) fn locale_files(root: &Path) -> Result<LocaleFiles, PackageError> {
    let directory = root.join(LOCALES);
    let target = contained_path(root, &directory)?;
    let entries = fs::read_dir(target).map_err(|source| io_error(&directory, source))?;
    let mut paths = entries
        .map(|entry| {
            entry
                .map(|entry| Path::new(LOCALES).join(entry.file_name()))
                .map_err(|source| io_error(&directory, source))
        })
        .collect::<Result<Vec<_>, _>>()?;
    paths.sort();

    let mut files = Vec::new();
    let mut seen = BTreeMap::<String, PathBuf>::new();
    let mut collisions = BTreeSet::new();
    let mut diagnostics = Vec::new();
    for relative in paths {
        if relative
            .extension()
            .is_none_or(|extension| extension != "toml")
        {
            continue;
        }
        let path = root.join(&relative);
        let Some(filename) = relative.file_stem().and_then(|stem| stem.to_str()) else {
            diagnostics.push(invalid(&path, "locale filename must be UTF-8"));
            continue;
        };
        if let Err(error) = validate_language(&path, filename) {
            diagnostics.push(error);
            continue;
        }
        let Some(locale) = normalize_locale(filename) else {
            diagnostics.push(invalid(&path, format_args!("invalid locale {filename:?}")));
            continue;
        };
        if let Some(other) = seen.insert(locale.clone(), relative.clone()) {
            collisions.insert(locale.clone());
            diagnostics.push(invalid(
                &path,
                format_args!(
                    "multiple locale files resolve to {locale}, also at {}",
                    root.join(other).display()
                ),
            ));
        }
        files.push(LocaleFile { locale, relative });
    }
    Ok(LocaleFiles {
        files,
        collisions,
        diagnostics,
    })
}

pub(super) fn load(
    files: &mut PackageFiles<'_>,
    default: &str,
    title_key: &str,
) -> Result<LoadedCatalogs, PackageError> {
    let root = files.root;
    let locale_files = locale_files(root)?;
    if let Some(error) = locale_files.diagnostics.into_iter().next() {
        return Err(error);
    }
    let mut catalogs = BTreeMap::new();
    let mut catalog_paths = BTreeMap::new();
    for LocaleFile { locale, relative } in locale_files.files {
        let catalog: CatalogData = files.toml(&relative)?;
        catalog_paths.insert(locale.clone(), relative);
        catalogs.insert(locale, catalog.messages);
    }

    validate_messages(root, &catalogs, &catalog_paths, default, title_key)?;
    Ok(LoadedCatalogs {
        messages: catalogs,
        paths: catalog_paths,
    })
}

pub(super) fn validate_language(path: &Path, language: &str) -> Result<(), PackageError> {
    normalize_locale(language)
        .map(|_| ())
        .ok_or_else(|| invalid(path, format_args!("invalid locale {language:?}")))
}

pub(super) fn validate_key(path: &Path, key: &str) -> Result<(), PackageError> {
    if key.is_empty() || key.trim() != key || key.chars().any(char::is_control) {
        return Err(invalid(path, format_args!("invalid message key {key:?}")));
    }
    Ok(())
}

pub(super) fn validate_choice_keys(
    root: &Path,
    catalog_paths: &BTreeMap<String, PathBuf>,
    default: &str,
    world: &World,
) -> Result<(), PackageError> {
    for (choice, options) in &world.choices {
        for key in std::iter::once(choice_key(choice)).chain(options.iter().map(option_key)) {
            if !world.messages.contains(&key) {
                return Err(invalid(
                    &catalog_path(root, catalog_paths, default),
                    format_args!("missing required choice message key {key:?}"),
                ));
            }
        }
    }
    Ok(())
}

fn validate_messages(
    root: &Path,
    catalogs: &BTreeMap<String, Catalog>,
    catalog_paths: &BTreeMap<String, PathBuf>,
    default: &str,
    title_key: &str,
) -> Result<(), PackageError> {
    let default_path = catalog_path(root, catalog_paths, default);
    let default_catalog = catalogs
        .get(default)
        .ok_or_else(|| invalid(&default_path, "missing default locale"))?;
    if !default_catalog.contains_key(title_key) {
        return Err(invalid(
            &default_path,
            format_args!("missing title key {title_key:?}"),
        ));
    }

    let mut default_parameters = BTreeMap::new();
    for (key, message) in default_catalog {
        validate_key(&default_path, key)?;
        default_parameters.insert(key, message_parameters(&default_path, key, message)?);
    }

    for (language, catalog) in catalogs {
        if language == default {
            continue;
        }
        let path = catalog_path(root, catalog_paths, language);
        for (key, message) in catalog {
            let expected = default_parameters.get(key).ok_or_else(|| {
                invalid(
                    &path,
                    format_args!("message {key:?} missing from default locale {default}"),
                )
            })?;
            let actual = message_parameters(&path, key, message)?;
            if &actual != expected {
                return Err(invalid(
                    &path,
                    format_args!(
                        "message {key:?} has parameters {actual:?}, expected {expected:?}"
                    ),
                ));
            }
        }
    }
    Ok(())
}

fn catalog_path(root: &Path, paths: &BTreeMap<String, PathBuf>, language: &str) -> PathBuf {
    paths
        .get(language)
        .map(|relative| root.join(relative))
        .unwrap_or_else(|| root.join(LOCALES).join(format!("{language}.toml")))
}

fn message_parameters<'a>(
    path: &Path,
    key: &str,
    message: &'a str,
) -> Result<BTreeSet<&'a str>, PackageError> {
    let malformed = || invalid(path, format_args!("invalid parameter in message {key:?}"));
    let mut braces = message.match_indices(['{', '}']).peekable();
    let mut names = BTreeSet::new();
    while let Some((start, brace)) = braces.next() {
        // 成对的同向花括号是字面量，参数可以换序或重复出现。
        if braces.next_if_eq(&(start + 1, brace)).is_some() {
            continue;
        }
        let Some((end, "}")) = braces.next().filter(|_| brace == "{") else {
            return Err(malformed());
        };
        let name = &message[start + 1..end];
        let mut bytes = name.bytes();
        if !bytes
            .next()
            .is_some_and(|byte| byte.is_ascii_alphabetic() || byte == b'_')
            || !bytes.all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        {
            return Err(malformed());
        }
        names.insert(name);
    }
    Ok(names)
}
