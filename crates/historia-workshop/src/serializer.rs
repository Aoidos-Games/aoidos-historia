//! 工作坊草稿与剧本包文件序列化。

use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};

use historia_luau::{
    ANCHORS_FILE, LOCALE_DIR, MANIFEST_FILE, Prefab, SCENE_FILE, SCHEMA_VERSION, WORLD_FILE,
};

use super::template::{TEMPLATE, generated_script};
use super::{Draft, DraftMode, EDITOR_SCHEMA, WorkshopError, io_error};

/// 将工作坊草稿写出为目标目录下的完整剧本包文件。
pub(super) fn write_package(draft: &Draft, root: &Path) -> Result<(), WorkshopError> {
    let locale_directory = root.join(LOCALE_DIR);
    fs::create_dir(&locale_directory).map_err(|source| io_error(&locale_directory, source))?;
    if let DraftMode::Package { scenario, sources } = &draft.mode {
        let schema = sources
            .editor_schema()
            .map_or_else(String::new, |schema| format!("editor_schema = {schema}\n"));
        let manifest = format!(
            "id = {}\nversion = {}\nschema_version = {SCHEMA_VERSION}\napi_version = {}\n{}default_locale = {}\ntitle_key = {}\nentry = {}\n",
            quoted(&draft.id),
            quoted(&draft.version),
            scenario.api_version,
            schema,
            quoted(&scenario.default_locale),
            quoted(&scenario.title_key),
            quoted(&manifest_entry(&scenario.entry_path))
        );
        write_file(root, MANIFEST_FILE, &manifest)?;
        write_file(root, WORLD_FILE, sources.world())?;
        if let Some(anchors) = sources.anchors() {
            write_file(root, ANCHORS_FILE, anchors)?;
        }
        write_file(root, &scenario.entry_path, &scenario.source)?;
        for (locale, relative, contents) in sources.catalogs() {
            if locale == scenario.default_locale
                && scenario.text(locale, &scenario.title_key) != Some(draft.title.as_str())
            {
                let mut messages = scenario.catalogs[locale].clone();
                messages.insert(scenario.title_key.clone(), draft.title.clone());
                write_file(root, relative, &catalog_toml(&messages))?;
            } else {
                write_file(root, relative, contents)?;
            }
        }
        return write_scene(draft, root);
    }

    let manifest = format!(
        "id = {}\nversion = {}\nschema_version = {SCHEMA_VERSION}\napi_version = {}\neditor_schema = {}\ndefault_locale = {}\ntitle_key = {}\nentry = {}\n",
        quoted(&draft.id),
        quoted(&draft.version),
        TEMPLATE.api_version,
        EDITOR_SCHEMA,
        quoted(TEMPLATE.default_locale),
        quoted(TEMPLATE.title_key),
        quoted(TEMPLATE.entry),
    );
    write_file(root, MANIFEST_FILE, &manifest)?;
    write_file(root, WORLD_FILE, &TEMPLATE.world_toml())?;
    write_file(root, TEMPLATE.entry, generated_script())?;
    let mut catalogs = draft.preserved_catalogs.clone();
    let default = catalogs
        .entry(TEMPLATE.default_locale.to_owned())
        .or_default();
    for (key, value) in [
        (TEMPLATE.title_key, &draft.title),
        (TEMPLATE.opening_key, &draft.opening),
        (TEMPLATE.left_option_key, &draft.left_option),
        (TEMPLATE.right_option_key, &draft.right_option),
        (TEMPLATE.left_ending_key, &draft.left_ending),
        (TEMPLATE.right_ending_key, &draft.right_ending),
    ] {
        default.insert(key.to_owned(), value.clone());
    }
    default
        .entry(TEMPLATE.choice_key.to_owned())
        .or_insert_with(|| TEMPLATE.default_choice_prompt.to_owned());
    for (locale, messages) in catalogs {
        let relative = draft
            .catalog_paths
            .get(&locale)
            .cloned()
            .unwrap_or_else(|| PathBuf::from(LOCALE_DIR).join(format!("{locale}.toml")));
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
            Component::Normal(part) => Some(part.to_string_lossy()),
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
    write_file(root, SCENE_FILE, &output)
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
