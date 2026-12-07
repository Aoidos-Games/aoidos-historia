//! 工作坊草稿与剧本包文件序列化。

use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};

use historia_luau::{
    ANCHORS_FILE, LOCALE_DIR, MANIFEST_FILE, Prefab, SCENE_FILE, SCENES_DIR, SCHEMA_VERSION,
    WORLD_FILE,
};

use super::template::{TEMPLATE, generated_script};
use super::{Draft, DraftMode, EDITOR_SCHEMA, WorkshopError, io_error};

/// 将工作坊草稿写出为只含一个叙事场景的剧本包。
pub(super) fn write_package(draft: &Draft, root: &Path) -> Result<(), WorkshopError> {
    let scene_id = &draft.scene_id;
    if let DraftMode::Package { scenario, sources } = &draft.mode {
        let schema = sources
            .editor_schema()
            .map_or_else(String::new, |schema| format!("editor_schema = {schema}\n"));
        let entry = scene_file(scene_id, &scenario.entry_path);
        write_file(
            root,
            MANIFEST_FILE,
            &manifest(
                draft,
                scenario.api_version,
                &schema,
                &scenario.default_locale,
                &scenario.title_key,
                &entry,
            ),
        )?;
        write_file(
            root,
            scene_file(scene_id, Path::new(WORLD_FILE)),
            sources.world(),
        )?;
        if let Some(anchors) = sources.anchors() {
            write_file(root, scene_file(scene_id, Path::new(ANCHORS_FILE)), anchors)?;
        }
        write_file(root, &entry, &scenario.source)?;
        for (locale, relative, contents) in sources.catalogs() {
            let relative = scene_file(scene_id, relative);
            if locale == scenario.default_locale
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

    let entry = scene_file(scene_id, Path::new(TEMPLATE.entry));
    write_file(
        root,
        MANIFEST_FILE,
        &manifest(
            draft,
            TEMPLATE.api_version,
            &format!("editor_schema = {EDITOR_SCHEMA}\n"),
            TEMPLATE.default_locale,
            TEMPLATE.title_key,
            &entry,
        ),
    )?;
    write_file(
        root,
        scene_file(scene_id, Path::new(WORLD_FILE)),
        &TEMPLATE.world_toml(),
    )?;
    write_file(root, &entry, generated_script())?;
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
        write_file(
            root,
            scene_file(scene_id, &relative),
            &catalog_toml(&messages),
        )?;
    }
    write_scene(draft, root)
}

fn manifest(
    draft: &Draft,
    api_version: u32,
    editor_schema: &str,
    default_locale: &str,
    title_key: &str,
    entry: &Path,
) -> String {
    format!(
        "id = {}\nversion = {}\nschema_version = {SCHEMA_VERSION}\napi_version = {api_version}\n{editor_schema}default_locale = {}\ntitle_key = {}\ndefault_scene = {}\n\n[[scenes]]\nid = {}\ntitle_key = {}\nentry = {}\n",
        quoted(&draft.id),
        quoted(&draft.version),
        quoted(default_locale),
        quoted(title_key),
        quoted(&draft.scene_id),
        quoted(&draft.scene_id),
        quoted(title_key),
        quoted(&manifest_entry(entry)),
    )
}

/// 把已在场景目录内的路径保留下来，其余文件放进 `scenes/<id>/`。
fn scene_file(scene_id: &str, relative: &Path) -> PathBuf {
    let prefix = Path::new(SCENES_DIR).join(scene_id);
    if relative.starts_with(&prefix) {
        relative.to_path_buf()
    } else {
        prefix.join(relative)
    }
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
    write_file(
        root,
        scene_file(&draft.scene_id, Path::new(SCENE_FILE)),
        &output,
    )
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
