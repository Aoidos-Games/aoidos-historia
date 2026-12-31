#![allow(clippy::expect_used, clippy::unwrap_used)]

use yuki_platform::staging::Staging;

use historia_core::{Intent, Phase, Session};
use historia_luau::{ANCHORS_FILE, Placement, Prefab, STAGING_DIR};

use super::staging::STAGE_MARKER;
use super::template::generated_script;
use super::*;

fn story_path(package: &Path, name: &str) -> PathBuf {
    package.join("scenes/story").join(name)
}

#[test]
fn publish_reopen_and_keep_revisions() {
    let scratch = Staging::create(&std::env::temp_dir(), "historia-workshop")
        .expect("create workshop test directory");
    let catalog = scratch.path().join("catalog");
    let draft = Draft::default();
    let path = draft.publish(&catalog).expect("publish");
    assert_eq!(path.file_name().unwrap(), "my-story-0.1.0");
    let (loaded, sources) = load_with_sources(&path, None).expect("load published package");
    assert_eq!(sources.editor_schema(), Some(EDITOR_SCHEMA));
    assert_eq!(loaded.scene, draft.scene);
    let reopened = Draft::open(&path, None).expect("reopen template");
    assert_eq!(reopened.title, draft.title);
    assert_eq!(reopened.left_ending, draft.left_ending);
    assert_eq!(reopened.right_ending, draft.right_ending);
    assert!(matches!(
        draft.publish(&catalog),
        Err(WorkshopError::Exists(_))
    ));
    let mut next = reopened;
    next.version = "0.2.0".to_owned();
    next.publish(&catalog).expect("publish next revision");
    assert!(catalog.join("my-story-0.1.0").exists());
    let abandoned = unique_stage(&catalog.join(STAGING_DIR)).expect("simulate abandoned stage");
    write_package(&draft, &abandoned.0.join("package")).expect("write unpublished duplicate");
    let entries = discover(&catalog).expect("discover only published versions");
    assert_eq!(entries.len(), 2);
    assert!(entries.iter().all(Result::is_ok));
}

#[test]
fn checked_in_schema_one_template_remains_editable_and_republishes_current_template() {
    let scratch = Staging::create(&std::env::temp_dir(), "historia-workshop")
        .expect("create workshop test directory");
    let fixture = Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/src/workshop/fixtures/schema-1-package"
    ));
    let previous_script =
        fs::read_to_string(fixture.join("scenes/story/main.luau")).expect("read old script");
    assert_ne!(previous_script, generated_script());
    let mut reopened = Draft::open(fixture, None).expect("open schema-one package fixture");
    assert!(reopened.can_edit_story());
    reopened.title = "兼容旧模板".to_owned();
    reopened.version = "0.2.0".to_owned();
    let next = reopened
        .publish(scratch.path())
        .expect("publish migrated template");
    let (loaded, sources) = load_with_sources(&next, None).expect("load migrated package");
    assert_eq!(sources.editor_schema(), Some(EDITOR_SCHEMA));
    assert_eq!(loaded.text("zh-Hans", "scene.title"), Some("兼容旧模板"));
    assert_eq!(loaded.source, generated_script());
}

#[test]
fn publish_lock_protects_active_stages_and_cleanup_only_removes_owned_directories() {
    let scratch = Staging::create(&std::env::temp_dir(), "historia-workshop")
        .expect("create workshop test directory");
    let staging = staging_directory(scratch.path()).expect("create staging directory");
    let lock = PublishLock::acquire(&staging).expect("acquire publishing lock");
    let active = staging.join("123-4");
    fs::create_dir(&active).expect("create active stage");
    fs::File::create(active.join(STAGE_MARKER)).expect("mark stage as owned");
    fs::write(active.join("in-progress"), "active").expect("mark active stage");
    let unrelated = staging.join("321-0");
    fs::create_dir(&unrelated).expect("create unrelated numeric directory");
    fs::write(unrelated.join("notes"), "keep").expect("write unrelated data");
    let legacy = staging.join("123-5");
    fs::create_dir(&legacy).expect("create unmarked legacy stage");
    write_package(&Draft::default(), &legacy).expect("write legacy unpublished package");
    let package_with_notes = staging.join("123-6");
    fs::create_dir(&package_with_notes).expect("create numeric directory with authored package");
    write_package(&Draft::default(), &package_with_notes).expect("write package");
    fs::write(package_with_notes.join("author-notes.md"), "keep").expect("write author notes");
    let outside = scratch.path().join("outside");
    fs::create_dir(&outside).expect("create outside directory");
    fs::write(outside.join("keep"), "keep").expect("write outside marker");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, staging.join("456-7"))
        .expect("create stage-shaped symlink");

    assert!(matches!(
        Draft::default().publish(scratch.path()),
        Err(WorkshopError::Invalid { .. })
    ));
    assert!(active.join("in-progress").exists());
    assert!(legacy.exists());
    assert!(unrelated.exists());
    assert!(outside.join("keep").exists());

    drop(lock);
    let _published = Draft::default()
        .publish(scratch.path())
        .expect("publish after active lock releases");
    assert!(!active.exists());
    assert!(!legacy.exists());
    assert!(unrelated.join("notes").exists());
    assert!(package_with_notes.join("author-notes.md").exists());
    assert!(outside.join("keep").exists());
    #[cfg(unix)]
    assert!(staging.join("456-7").symlink_metadata().is_ok());
}

#[test]
fn updating_layout_preserves_a_multiline_handwritten_title() {
    let scratch = Staging::create(&std::env::temp_dir(), "historia-workshop")
        .expect("create workshop test directory");
    let catalog = scratch.path().join("catalog");
    let first = Draft::default()
        .publish(&catalog)
        .expect("publish original");
    let entry = story_path(&first, "main.luau");
    let source = fs::read_to_string(&entry).expect("read generated script");
    fs::write(&entry, format!("{source}\n-- 作者维护的脚本。\n")).expect("edit entry");
    let locale = story_path(&first, "locales/zh-Hans.toml");
    let messages = fs::read_to_string(&locale).expect("read messages");
    fs::write(&locale, messages.replace("一个新的故事", "第一章\\n渡口")).expect("edit title");

    let mut draft = Draft::open(&first, None).expect("open edited package");
    assert!(!draft.can_edit_story());
    draft.version = "0.2.0".to_owned();
    draft.scene = village_scene();
    let next = draft.publish(&catalog).expect("publish updated layout");
    let scenario = load(&next).expect("load updated package");
    assert_eq!(
        scenario.text("zh-Hans", "scene.title"),
        Some("第一章\n渡口")
    );
    assert_eq!(scenario.scene, village_scene());
}

#[test]
fn source_validation_tracks_nested_entries_and_layers_only_edited_fields() {
    let scratch = Staging::create(&std::env::temp_dir(), "historia-workshop")
        .expect("create workshop test directory");
    let path = Draft::default()
        .publish(scratch.path())
        .expect("publish source");
    let manifest_path = path.join("scenario.toml");
    let manifest = fs::read_to_string(&manifest_path).expect("read manifest");
    fs::write(
        &manifest_path,
        manifest
            .replace("main.luau", "rules/main.luau")
            .replace("api_version = 1", "api_version = 2"),
    )
    .expect("edit manifest");
    fs::create_dir(story_path(&path, "rules")).expect("create nested rules");
    let relative_entry = Path::new("scenes/story/rules/main.luau");
    let entry = path.join(relative_entry);
    fs::rename(story_path(&path, "main.luau"), &entry).expect("move entry");
    let SourceCheck::Complete {
        fingerprint,
        result: Ok(original),
    } = check_source(&path, None, None, false)
    else {
        panic!("initial source should verify");
    };
    assert!(matches!(
        check_source(&path, None, Some(&fingerprint), false),
        SourceCheck::Unchanged
    ));

    let replacement = story_path(&path, "rules/next.luau");
    fs::write(&replacement, "return function(").expect("write invalid script");
    fs::rename(&replacement, &entry).expect("replace entry");
    let SourceCheck::Complete {
        result: Err(error), ..
    } = check_source(&path, None, Some(&fingerprint), false)
    else {
        panic!("invalid source should report a diagnostic");
    };
    assert!(
        error.contains(relative_entry.to_string_lossy().as_ref()),
        "{error}"
    );
    let source = format!("{}\n-- 从外部保存\n", generated_script());
    fs::write(&entry, &source).expect("fix script");
    let locale = story_path(&path, "locales/zh-Hans.toml");
    let messages = fs::read_to_string(&locale).expect("read locale");
    fs::write(&locale, messages.replace("一个新的故事", "外部编辑的标题")).expect("edit locale");
    let SourceCheck::Complete {
        result: Ok(updated),
        ..
    } = check_source(&path, None, Some(&fingerprint), false)
    else {
        panic!("fixed source should verify");
    };
    let mut draft = original.draft().clone();
    draft.scene = village_scene();
    draft.version = "0.2.0".to_owned();
    assert!(matches!(
        original.publish(original.draft(), &draft, scratch.path(), None, &path),
        Err(WorkshopError::SourceChanged(stale)) if stale == path
    ));
    assert!(!scratch.path().join("my-story-0.2.0").exists());
    let preview = updated
        .prepare_preview(original.draft(), &draft)
        .expect("prepare edited layout");
    assert_eq!(preview.source, source);
    assert_eq!(preview.api_version, 2);
    assert_eq!(preview.entry_path, relative_entry);
    assert_eq!(
        preview.text("zh-Hans", "scene.title"),
        Some("外部编辑的标题")
    );
    assert_eq!(preview.scene, village_scene());
}

#[test]
fn preserves_other_locales_and_existing_choice_prompt() {
    let scratch = Staging::create(&std::env::temp_dir(), "historia-workshop")
        .expect("create workshop test directory");
    let catalog = scratch.path().join("catalog");
    let first = Draft::default().publish(&catalog).expect("publish");
    fs::write(
        story_path(&first, "locales/zh-Hans.toml"),
        fs::read_to_string(story_path(&first, "locales/zh-Hans.toml"))
            .unwrap()
            .replace("你会怎么做？", "你愿意如何选择？"),
    )
    .expect("edit prompt");
    fs::write(
        story_path(&first, "locales/en_US.toml"),
        "[messages]\n\"scene.title\" = \"A new story\"\n",
    )
    .expect("add translation");
    let mut reopened = Draft::open(&first, None).expect("open compatible package");
    assert_eq!(
        reopened.preserved_catalogs["zh-Hans"]["choice.reply"],
        "你愿意如何选择？"
    );
    reopened.version = "0.2.0".to_owned();
    let second = reopened.publish(&catalog).expect("publish fork");
    assert!(story_path(&second, "locales/en_US.toml").is_file());
    assert!(!story_path(&second, "locales/en-US.toml").exists());
    let loaded = load(&second).expect("load fork");
    assert_eq!(
        loaded.text("zh-Hans", "choice.reply"),
        Some("你愿意如何选择？")
    );
    assert_eq!(loaded.text("en-US", "scene.title"), Some("A new story"));
}

#[test]
fn generated_script_produces_both_endings() {
    let scratch = Staging::create(&std::env::temp_dir(), "historia-workshop")
        .expect("create workshop test directory");
    let scenario_path = Draft::default().publish(scratch.path()).expect("publish");
    let scenario = load(&scenario_path).expect("load");
    for (choice, ending) in [("left", "ending.left"), ("right", "ending.right")] {
        let mut session = Session::new(scenario.world.clone()).expect("session");
        let mut script = Script::new(&scenario).expect("script");
        loop {
            match &session.snapshot().phase {
                Phase::Running => {
                    let minute = session.next_event_minute().expect("opening event");
                    session
                        .apply(Intent::AdvanceTo(minute), &mut script)
                        .expect("advance");
                }
                Phase::AwaitingChoice { instance, .. } => {
                    session
                        .apply(
                            Intent::Choose {
                                instance: *instance,
                                option: Id::new(choice).unwrap(),
                            },
                            &mut script,
                        )
                        .expect("choose");
                }
                Phase::Ended { key: actual, .. } => {
                    assert_eq!(actual.as_str(), ending);
                    break;
                }
            }
        }
    }
}

#[test]
fn reject_invalid_scene_and_version_components() {
    let scratch = Staging::create(&std::env::temp_dir(), "historia-workshop")
        .expect("create workshop test directory");
    let mut draft = Draft::default();
    draft.scene.objects.push(Placement {
        kind: Prefab::Tree,
        x: 1,
        y: 1,
    });
    assert!(matches!(
        draft.publish(scratch.path()),
        Err(WorkshopError::Invalid { .. })
    ));
    draft.scene.objects = vec![Placement {
        kind: Prefab::Tree,
        x: 8,
        y: 1,
    }];
    assert!(matches!(
        draft.publish(scratch.path()),
        Err(WorkshopError::Invalid { detail, .. }) if detail.contains("超出 8×6 网格")
    ));
    draft.scene = Scene::default();
    for version in [
        "1.2",
        "1.2.3.",
        "1.2.a",
        "1.2.3:fork",
        "12345678901.12345678901.123456789",
    ] {
        draft.version = version.to_owned();
        assert!(
            matches!(
                draft.publish(scratch.path()),
                Err(WorkshopError::Invalid { detail, .. })
                if detail.contains("three dot-separated numeric components")
            ),
            "version {version:?} should be rejected"
        );
    }
}

#[test]
fn refuses_reopening_hand_edited_script() {
    let scratch = Staging::create(&std::env::temp_dir(), "historia-workshop")
        .expect("create workshop test directory");
    let published = Draft::default().publish(scratch.path()).expect("publish");
    fs::write(
        story_path(&published, "main.luau"),
        "return function() return {} end\n",
    )
    .expect("edit script");
    let draft = Draft::open(&published, None).expect("open package preserving authored script");
    assert!(!draft.can_edit_story());
}

#[test]
fn package_mode_preserves_anchor_source_in_preview_and_publish() {
    let scratch = Staging::create(&std::env::temp_dir(), "historia-workshop")
        .expect("create workshop test directory");
    let fixture = Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/luau/fixtures/positive/packages/anchor-window"
    ));
    let source =
        fs::read(fixture.join("scenes/main").join(ANCHORS_FILE)).expect("read anchor fixture");
    let mut draft = Draft::open(fixture, None).expect("open API v3 package");
    assert!(!draft.can_edit_story());
    draft.title = "渡口试玩".to_owned();
    draft.version = "0.2.0".to_owned();

    let preview = draft.prepare_preview().expect("prepare anchor preview");
    let published = draft
        .publish(scratch.path())
        .expect("publish anchor package");
    let loaded = load(&published).expect("load published anchor package");
    assert_eq!(preview.api_version, 3);
    assert_eq!(preview.text("en", &preview.title_key), Some("渡口试玩"));
    assert_eq!(preview.world, loaded.world);
    assert_eq!(
        preview.content_digest(),
        loaded.content_digest(),
        "preview and publish must check the same edited package content"
    );
    assert_eq!(
        fs::read(published.join("scenes/main").join(ANCHORS_FILE))
            .expect("read published anchor source"),
        source,
        "publishing must preserve the original anchor bytes"
    );

    let staging = staging_directory(scratch.path()).expect("find staging directory");
    let unmarked = staging.join("123-7");
    fs::create_dir(&unmarked).expect("create unmarked package directory");
    write_package(&draft, &unmarked).expect("write unmarked API v3 package");
    let owned = staging.join("123-8");
    fs::create_dir_all(owned.join("package")).expect("create owned stage");
    fs::File::create(owned.join(STAGE_MARKER)).expect("mark stage as owned");
    write_package(&draft, &owned.join("package")).expect("write API v3 package in owned stage");
    draft.version = "0.3.0".to_owned();
    draft
        .publish(scratch.path())
        .expect("publish another version");
    assert!(unmarked.join("scenes/main").join(ANCHORS_FILE).is_file());
    assert!(!owned.exists());
}

#[test]
fn package_mode_edits_title_and_scene_without_changing_lua_or_world() {
    let scratch = Staging::create(&std::env::temp_dir(), "historia-workshop")
        .expect("create workshop test directory");
    let official = Draft::default()
        .publish(&scratch.path().join("official"))
        .expect("publish official");
    let script = "-- authored Luau remains untouched\nreturn function(_event: HistoriaEvent, _context: HistoriaContext): { HistoriaCommand }\n\treturn {}\nend\n";
    fs::create_dir_all(story_path(&official, "script files")).expect("create entry directory");
    fs::rename(
        story_path(&official, "main.luau"),
        story_path(&official, "script files/main.luau"),
    )
    .expect("move entry");
    let manifest = fs::read_to_string(official.join("scenario.toml")).expect("read manifest");
    fs::write(
        official.join("scenario.toml"),
        manifest.replace("main.luau", "script files/main.luau"),
    )
    .expect("set nested entry");
    fs::write(story_path(&official, "script files/main.luau"), script).expect("edit source");
    let world = fs::read_to_string(story_path(&official, "world.toml")).expect("read world");
    fs::write(
        story_path(&official, "world.toml"),
        format!("# authored package data\n{world}"),
    )
    .expect("edit world formatting");
    let original_world =
        fs::read_to_string(story_path(&official, "world.toml")).expect("read updated world");

    let mut draft = Draft::open(&official, None).expect("open regular package");
    assert!(!draft.can_edit_story());
    draft.title = "修改后的标题".to_owned();
    draft.scene = village_scene();
    draft.version = "0.2.0".to_owned();
    let fork = draft
        .publish(&scratch.path().join("mods"))
        .expect("publish fork");
    let loaded = load(&fork).expect("load fork");
    assert_eq!(loaded.source, script);
    assert_eq!(
        loaded.entry_path,
        PathBuf::from("scenes/story/script files/main.luau")
    );
    assert!(story_path(&fork, "script files/main.luau").is_file());
    assert_eq!(
        fs::read_to_string(story_path(&fork, "world.toml")).unwrap(),
        original_world
    );
    assert_eq!(loaded.text("zh-Hans", "scene.title"), Some("修改后的标题"));
    assert_eq!(loaded.scene, village_scene());
    let mut same_version = Draft::open(&official, None).expect("reopen official package");
    same_version.version = "0.1.0".to_owned();
    assert!(matches!(
        same_version.publish_with_official(
            &scratch.path().join("official-conflict"),
            Some(&scratch.path().join("official"))
        ),
        Err(WorkshopError::Exists(_))
    ));
}

#[test]
fn package_mode_preserves_locale_filename_aliases_when_republishing() {
    let scratch = Staging::create(&std::env::temp_dir(), "historia-workshop")
        .expect("create workshop test directory");
    let published = Draft::default()
        .publish(&scratch.path().join("official"))
        .expect("publish package");
    let source = fs::read_to_string(story_path(&published, "main.luau")).expect("read source");
    fs::write(
        story_path(&published, "main.luau"),
        format!("{source}\n-- authored package script\n"),
    )
    .expect("make package mode necessary");
    let default_catalog = fs::read_to_string(story_path(&published, "locales/zh-Hans.toml"))
        .expect("read default catalog");
    let english = format!("# Handwritten translation notes\n{default_catalog}");
    fs::write(story_path(&published, "locales/en.toml"), &english).expect("add English catalog");
    fs::rename(
        story_path(&published, "locales/en.toml"),
        story_path(&published, "locales/en_US.toml"),
    )
    .expect("rename English catalog");

    let loaded = load(&published).expect("load aliased locale filename");
    assert_eq!(loaded.text("en-US", "scene.title"), Some("一个新的故事"));
    let mut draft = Draft::open(&published, None).expect("open package mode");
    draft.version = "0.2.0".to_owned();
    let fork = draft
        .publish(&scratch.path().join("mods"))
        .expect("publish package mode fork");
    assert!(story_path(&fork, "locales/en_US.toml").is_file());
    assert!(!story_path(&fork, "locales/en-US.toml").exists());
    assert_eq!(
        fs::read_to_string(story_path(&fork, "locales/en_US.toml")).expect("read copied locale"),
        english
    );
    assert_eq!(
        load(&fork).expect("load fork").text("en-US", "scene.title"),
        Some("一个新的故事")
    );
}

#[cfg(unix)]
#[test]
fn package_scene_rejects_paths_outside_package() {
    let scratch = Staging::create(&std::env::temp_dir(), "historia-workshop")
        .expect("create workshop test directory");
    let published = Draft::default().publish(scratch.path()).expect("publish");
    fs::remove_file(story_path(&published, "scene.toml")).expect("remove scene");
    let outside = scratch.path().join("outside.toml");
    fs::write(&outside, "objects = []\n").expect("outside file");
    std::os::unix::fs::symlink(outside, story_path(&published, "scene.toml"))
        .expect("scene symlink");
    assert!(matches!(
        load(&published),
        Err(PackageError::Invalid { path, detail })
        if path.ends_with("scene.toml") && detail.contains("outside")
    ));
}
