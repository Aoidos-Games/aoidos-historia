use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use historia_core::World;
use serde::Deserialize;

use super::{PackageError, choice_key, contained_path, invalid, io_error, option_key, read_toml};

const LOCALES: &str = "locales";

type Catalog = BTreeMap<String, String>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CatalogData {
    messages: Catalog,
}

pub(super) fn load(
    root: &Path,
    default: &str,
    title_key: &str,
) -> Result<BTreeMap<String, Catalog>, PackageError> {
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

    let mut catalogs = BTreeMap::new();
    for relative in paths {
        if relative
            .extension()
            .is_none_or(|extension| extension != "toml")
        {
            continue;
        }
        let path = root.join(&relative);
        let language = relative
            .file_stem()
            .and_then(|stem| stem.to_str())
            .ok_or_else(|| invalid(&path, "locale filename must be UTF-8"))?;
        validate_language(&path, language)?;
        let catalog: CatalogData = read_toml(root, &relative)?;
        catalogs.insert(language.to_owned(), catalog.messages);
    }

    validate_messages(root, &catalogs, default, title_key)?;
    Ok(catalogs)
}

pub(super) fn validate_language(path: &Path, language: &str) -> Result<(), PackageError> {
    let mut subtags = language.split('-');
    let first = subtags.next().unwrap_or_default();
    if first.is_empty()
        || first.len() > 8
        || !first.bytes().all(|byte| byte.is_ascii_alphabetic())
        || subtags.any(|tag| {
            tag.is_empty() || tag.len() > 8 || !tag.bytes().all(|byte| byte.is_ascii_alphanumeric())
        })
    {
        return Err(invalid(path, format_args!("invalid locale {language:?}")));
    }
    Ok(())
}

pub(super) fn validate_key(path: &Path, key: &str) -> Result<(), PackageError> {
    if key.is_empty() || key.trim() != key || key.chars().any(char::is_control) {
        return Err(invalid(path, format_args!("invalid message key {key:?}")));
    }
    Ok(())
}

pub(super) fn validate_choice_keys(
    root: &Path,
    default: &str,
    world: &World,
) -> Result<(), PackageError> {
    for (choice, options) in &world.choices {
        for key in std::iter::once(choice_key(choice)).chain(options.iter().map(option_key)) {
            if !world.messages.contains(&key) {
                return Err(invalid(
                    &catalog_path(root, default),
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
    default: &str,
    title_key: &str,
) -> Result<(), PackageError> {
    let default_path = catalog_path(root, default);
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
        let path = catalog_path(root, language);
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

fn catalog_path(root: &Path, language: &str) -> PathBuf {
    root.join(LOCALES).join(format!("{language}.toml"))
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
