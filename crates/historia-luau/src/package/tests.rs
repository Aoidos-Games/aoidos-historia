#![allow(clippy::expect_used)]

mod anchors;

use historia_core::{Fact, Minute};

use super::*;

const WORLD: &str = r#"
protagonist = "main"
people = ["main", "friend"]
events = ["arrive", "leave"]

[facts]
ready = false
visits = 0
contact = "friend"

[choices]
reply = ["stay", "leave"]

[relationships]
friend = -1

[[schedule]]
event = "arrive"
minute = 10

[[schedule]]
event = "leave"
minute = 10
"#;

const DEFAULT_CATALOG: &str = r#"
[messages]
"scene.title" = "剧本"
"event.arrive" = "{person} 在 {place} 说 {{到了}}。"
"choice.reply" = "怎么回复？"
"option.stay" = "留下"
"option.leave" = "离开"
"#;

use yuki_platform::staging::Staging;

pub(super) const SCENE_ID: &str = "main";
pub(super) const SCENE_ENTRY: &str = "scenes/main/script files/main.luau";

pub(super) fn scene_root(package: &Path) -> PathBuf {
    package.join(SCENES_DIR).join(SCENE_ID)
}

pub(super) fn managed_path(name: &str) -> PathBuf {
    Path::new(SCENES_DIR).join(SCENE_ID).join(name)
}

fn manifest(version: &str, entry: &str) -> String {
    format!(
        r#"
id = "first-encounter"
version = "{version}"
schema_version = 2
api_version = 1
default_locale = "zh-Hans"
title_key = "scene.title"
default_scene = "{SCENE_ID}"

[[scenes]]
id = "{SCENE_ID}"
title_key = "scene.title"
entry = "{entry}"
"#
    )
}

fn package(parent: &Path) -> PathBuf {
    let root = parent.join("示例 package");
    let scene = scene_root(&root);
    fs::create_dir_all(scene.join("locales")).expect("create locales");
    fs::create_dir_all(scene.join("script files")).expect("create scripts");
    fs::write(root.join(MANIFEST_FILE), manifest("1.0.0", SCENE_ENTRY)).expect("write manifest");
    fs::write(scene.join("world.toml"), WORLD).expect("write world");
    fs::write(scene.join("locales/zh-Hans.toml"), DEFAULT_CATALOG).expect("write default catalog");
    fs::write(scene.join("script files/main.luau"), "return {}\n").expect("write entry");
    root
}

#[test]
fn loads_nested_entry_and_resolves_catalogs() {
    let scratch = Staging::create(&std::env::temp_dir(), "historia package test")
        .expect("create test directory");
    let root = package(scratch.path());
    let translation = r#"
[messages]
"scene.title" = "Scenario"
"event.arrive" = "At {place}, {person} said {{here}} to {person}."
"#;
    fs::write(scene_root(&root).join("locales/en.toml"), translation).expect("write translation");

    let loaded = load(&root).expect("load valid package");
    assert_eq!(loaded.id.as_str(), "first-encounter");
    assert_eq!(loaded.scene_id.as_str(), SCENE_ID);
    assert_eq!(loaded.entry_path, Path::new(SCENE_ENTRY));
    assert_eq!(loaded.source, "return {}\n");
    assert_eq!(loaded.world.protagonist.as_str(), "main");
    assert_eq!(loaded.world.schedule[0].minute, Minute(10));
    assert_eq!(loaded.world.schedule[0].event.as_str(), "arrive");
    assert_eq!(loaded.world.schedule[1].event.as_str(), "leave");
    assert_eq!(
        loaded
            .world
            .facts
            .get(&Id::new("contact").expect("valid ID")),
        Some(&Fact::Id(Id::new("friend").expect("valid ID")))
    );
    assert!(loaded.world.messages.contains("event.arrive"));
    assert_eq!(loaded.text("en", &loaded.title_key), Some("Scenario"));
    assert_eq!(loaded.text("en", "option.stay"), Some("留下"));
    assert_eq!(loaded.text("fr", &loaded.title_key), Some("Scenario"));
    assert_eq!(loaded.text("en", "missing"), None);
}

#[test]
fn all_package_readers_agree_on_the_scene_digest() {
    let scratch = Staging::create(&std::env::temp_dir(), "historia package test")
        .expect("create test directory");
    let root = package(scratch.path());
    let scenario = load(&root).expect("load runtime package");
    let (authoring, _) = load_with_sources(&root, None).expect("load authoring sources");
    let digest = source_digest(&root, None).expect("hash source files");
    assert_eq!(scenario.content_digest(), digest, "正常游戏加载摘要");
    assert_eq!(authoring.content_digest(), digest, "工坊源文件加载摘要");
}

#[test]
fn normalizes_locale_aliases_for_manifest_catalogs_and_lookup() {
    let scratch = Staging::create(&std::env::temp_dir(), "historia package test")
        .expect("create test directory");
    let root = package(scratch.path());
    let manifest = fs::read_to_string(root.join(MANIFEST_FILE)).expect("read manifest");
    fs::write(
        root.join(MANIFEST_FILE),
        manifest.replace(
            "default_locale = \"zh-Hans\"",
            "default_locale = \"ZH_hans\"",
        ),
    )
    .expect("write aliased locale");
    fs::write(
        scene_root(&root).join("locales/EN_us.toml"),
        "[messages]\n\"scene.title\" = \"Scenario\"\n",
    )
    .expect("write aliased catalog");
    fs::write(
        scene_root(&root).join("locales/en.toml"),
        "[messages]\n\"scene.title\" = \"English\"\n",
    )
    .expect("write base English catalog");
    fs::write(
        scene_root(&root).join("locales/en-GB.toml"),
        "[messages]\n\"scene.title\" = \"British English\"\n",
    )
    .expect("write British English catalog");
    let scenario = load(&root).expect("load aliased package");
    assert_eq!(scenario.default_locale, "zh-Hans");
    assert_eq!(scenario.text("en-US", "scene.title"), Some("Scenario"));
    assert_eq!(scenario.text("EN", "scene.title"), Some("English"));
    assert_eq!(scenario.text("en-AU", "scene.title"), Some("English"));
    assert_eq!(
        scenario.text("en-GB", "scene.title"),
        Some("British English")
    );
    assert_eq!(scenario.text("zh-CN", "scene.title"), Some("剧本"));
    assert_eq!(scenario.text("zh-Hans-CN", "scene.title"), Some("剧本"));
    assert_eq!(scenario.text("fr-CA", "scene.title"), Some("English"));
}

#[test]
fn locale_hierarchy_routes_chinese_regions_without_english_sibling_fallback() {
    let scratch = Staging::create(&std::env::temp_dir(), "historia package test")
        .expect("create test directory");
    let root = package(scratch.path());
    for (locale, title) in [
        ("zh.toml", "通用中文"),
        ("zh-Hans.toml", "简体中文"),
        ("zh-Hant.toml", "繁體中文"),
        ("zh-HK.toml", "香港中文"),
        ("zh-TW.toml", "台灣中文"),
        ("zh-MO.toml", "澳門中文"),
        ("zh-SG.toml", "新加坡中文"),
        ("en.toml", "English"),
        ("en-US.toml", "American English"),
        ("en-GB.toml", "British English"),
    ] {
        let mut catalog = format!("[messages]\n\"scene.title\" = \"{title}\"\n");
        catalog.push_str(
            "\"event.arrive\" = \"{person} 在 {place} 说 {{到了}}。\"\n\
             \"choice.reply\" = \"怎么回复？\"\n\
             \"option.stay\" = \"留下\"\n\
             \"option.leave\" = \"离开\"\n",
        );
        fs::write(scene_root(&root).join("locales").join(locale), catalog)
            .expect("write locale catalog");
    }

    let scenario = load(&root).expect("load package with locale hierarchy");
    let discovered = discover(scratch.path()).expect("discover package");
    let [Ok(summary)] = discovered.as_slice() else {
        panic!("unexpected discovery results: {discovered:?}");
    };
    for (locale, expected) in [
        ("zh", "通用中文"),
        ("zh-CN", "简体中文"),
        ("zh-MY", "简体中文"),
        ("zh-HK", "香港中文"),
        ("zh-hongkong", "香港中文"),
        ("zh-TW", "台灣中文"),
        ("zh-taiwan", "台灣中文"),
        ("zh-MO", "澳門中文"),
        ("zh-macao", "澳門中文"),
        ("zh-SG", "新加坡中文"),
        ("zh-singapore", "新加坡中文"),
        ("zh-china", "简体中文"),
        ("zh-malaysia", "简体中文"),
        ("zh-Hans-HK", "简体中文"),
        ("zh-Hant-CN", "繁體中文"),
        ("zh-Hant", "繁體中文"),
    ] {
        assert_eq!(
            scenario.text(locale, "scene.title"),
            Some(expected),
            "{locale}"
        );
        assert_eq!(summary.title(locale), Some(expected), "{locale}");
    }
    assert_eq!(
        scenario.text("en-US", "scene.title"),
        Some("American English")
    );
    assert_eq!(
        scenario.text("en-GB", "scene.title"),
        Some("British English")
    );
    assert_eq!(scenario.text("fr-CA", "scene.title"), Some("English"));
    assert_eq!(summary.title("fr-CA"), Some("English"));
    assert_eq!(scenario.text("invalid!", "scene.title"), Some("English"));
    assert_eq!(summary.title("invalid!"), Some("English"));
    assert_eq!(scenario.text("en-AU", "scene.title"), Some("English"));
    assert_eq!(summary.title("en-AU"), Some("English"));
}

#[test]
fn falls_back_to_declared_package_locale_when_shared_english_key_is_missing() {
    let scratch = Staging::create(&std::env::temp_dir(), "historia package test")
        .expect("create test directory");
    let root = package(scratch.path());
    let loaded = load(&root).expect("load package without English catalog");
    let found = discover(scratch.path()).expect("discover package without English catalog");
    let [Ok(summary)] = found.as_slice() else {
        panic!("unexpected discovery results: {found:?}");
    };

    assert_eq!(loaded.text("fr-CA", "scene.title"), Some("剧本"));
    assert_eq!(summary.title("fr-CA"), Some("剧本"));
}

#[test]
fn rejects_locale_files_that_collide_after_normalization() {
    let scratch = Staging::create(&std::env::temp_dir(), "historia package test")
        .expect("create test directory");
    let root = package(scratch.path());
    fs::write(
        scene_root(&root).join("locales/en-US.toml"),
        "[messages]\n\"scene.title\" = \"Scenario\"\n",
    )
    .expect("write first English catalog");
    fs::write(
        scene_root(&root).join("locales/EN_us.toml"),
        "[messages]\n\"scene.title\" = \"Scenario\"\n",
    )
    .expect("write colliding English catalog");
    assert!(load(&root).is_err_and(|error| error.to_string().contains("multiple locale files")));
}

#[test]
fn discovery_reports_locale_collisions_and_malformed_files_without_title_keys() {
    let scratch = Staging::create(&std::env::temp_dir(), "historia package test")
        .expect("create test directory");
    let root = package(scratch.path());
    fs::write(
        scene_root(&root).join("locales/EN_us.toml"),
        "[messages]\n\"another.key\" = \"English\"\n",
    )
    .expect("write catalog without title");
    fs::write(scene_root(&root).join("locales/en-US.toml"), "[messages\n")
        .expect("write malformed colliding catalog");

    let found = discover(scratch.path()).expect("discover package");
    let [Ok(summary)] = found.as_slice() else {
        panic!("unexpected discovery results: {found:?}");
    };
    assert_eq!(summary.title("en-US"), Some("剧本"));
    assert!(
        summary
            .title_diagnostics
            .iter()
            .any(|detail| { detail.contains("multiple locale files resolve to en-US") })
    );
    assert!(
        summary
            .title_diagnostics
            .iter()
            .any(|detail| detail.contains("en-US.toml") && detail.contains("TOML"))
    );
}

#[test]
fn discovers_manifests_without_reading_package_content_and_isolates_errors() {
    let scratch = Staging::create(&std::env::temp_dir(), "historia package test")
        .expect("create test directory");
    for (name, version) in [
        ("a-copy", "1.0.0"),
        ("b-version", "2.0.0"),
        ("c-copy", "1.0.0"),
        ("d-incompatible", "3.0.0"),
    ] {
        let root = scratch.path().join(name);
        fs::create_dir(&root).expect("create package directory");
        let manifest = manifest(version, "scenes/main/main.luau");
        let manifest = if name == "d-incompatible" {
            manifest.replace("schema_version = 2", "schema_version = 3")
        } else {
            manifest
        };
        fs::write(root.join(MANIFEST_FILE), manifest).expect("write manifest");
    }
    fs::write(scratch.path().join("README.md"), "ignored").expect("write unrelated file");

    let found = discover(scratch.path()).expect("scan package root");
    let [Err(first), Ok(other), Err(last), Err(incompatible)] = found.as_slice() else {
        panic!("unexpected discovery results: {found:?}");
    };
    assert!(
        matches!(first, PackageError::DuplicateVersion { path, other, .. }
        if path.ends_with("a-copy") && other.ends_with("c-copy"))
    );
    assert!(
        matches!(last, PackageError::DuplicateVersion { path, other, .. }
        if path.ends_with("c-copy") && other.ends_with("a-copy"))
    );
    assert_eq!(other.id.as_str(), "first-encounter");
    assert_eq!(other.version, "2.0.0");
    assert!(other.root.ends_with("b-version"));
    assert!(matches!(
        incompatible,
        PackageError::Version {
            field: "schema_version",
            ..
        }
    ));
}

#[test]
fn rejects_invalid_manifest_and_non_utf8_entry() {
    let scratch = Staging::create(&std::env::temp_dir(), "historia package test")
        .expect("create test directory");
    let root = package(scratch.path());
    let manifest_path = root.join(MANIFEST_FILE);
    for (manifest, detail) in [
        (manifest("1.0.0", "../escape.luau"), "relative .luau"),
        (manifest("1.0.0", "/absolute.luau"), "relative .luau"),
        (manifest("1.0.0", "C:/absolute.luau"), "relative .luau"),
        (manifest("1.0.0", "main.lua"), "relative .luau"),
        (
            manifest("1.0.0", "scenes/main/main.luau").replace("first-encounter", "场景"),
            "invalid ID",
        ),
    ] {
        fs::write(&manifest_path, manifest).expect("write invalid manifest");
        assert!(
            matches!(load(&root), Err(PackageError::Invalid { path, detail: actual })
            if path.ends_with(MANIFEST_FILE) && actual.contains(detail))
        );
    }
    fs::write(
        &manifest_path,
        manifest("1.0.0", "main.luau").replace("api_version = 1", "api_version = 5"),
    )
    .expect("write unsupported API version");
    assert!(matches!(
        load(&root),
        Err(PackageError::Version {
            field: "api_version",
            ..
        })
    ));

    fs::write(manifest_path, manifest("1.0.0", "scenes/main/main.luau"))
        .expect("restore valid manifest");
    fs::write(scene_root(&root).join("main.luau"), [0xff]).expect("write invalid UTF-8");
    assert!(matches!(load(&root), Err(PackageError::Io { path, source })
        if path.ends_with("main.luau") && source.kind() == io::ErrorKind::InvalidData));
}

#[test]
fn limits_file_size_before_utf8_validation() {
    let scratch = Staging::create(&std::env::temp_dir(), "historia package test")
        .expect("create test directory");
    let root = package(scratch.path());
    let entry = scene_root(&root).join("script files/main.luau");
    let mut bytes = vec![b' '; MAX_TEXT_BYTES];
    fs::write(&entry, &bytes).expect("write source at size limit");
    let loaded = load(&root).expect("accept source at the limit");
    assert_eq!(loaded.source.len(), MAX_TEXT_BYTES);

    bytes.push(0xff);
    fs::write(entry, bytes).expect("write oversized source");
    assert!(
        matches!(load(&root), Err(PackageError::Invalid { path, detail })
        if path.ends_with("script files/main.luau") && detail.contains(&MAX_TEXT_BYTES.to_string()))
    );
}

#[test]
fn validates_toml_ids_and_domain_references() {
    let scratch = Staging::create(&std::env::temp_dir(), "historia package test")
        .expect("create test directory");
    let root = package(scratch.path());
    let world = scene_root(&root).join("world.toml");

    fs::write(
        &world,
        WORLD.replace("[\"main\", \"friend\"]", "[\"main\", \"main\"]"),
    )
    .expect("write duplicate person");
    assert!(
        matches!(load(&root), Err(PackageError::Invalid { path, detail })
        if path.ends_with("world.toml") && detail.contains("duplicate ID main"))
    );

    fs::write(
        &world,
        WORLD.replace("event = \"arrive\"", "event = \"absent\""),
    )
    .expect("write unknown event reference");
    assert!(
        matches!(load(&root), Err(PackageError::Domain { path, source: DomainError::UnknownEvent(id) })
        if path.ends_with("world.toml") && id.as_str() == "absent")
    );

    fs::write(&world, WORLD.replace("visits = 0", "visits = 2147483648"))
        .expect("write out-of-range fact");
    assert!(matches!(load(&root), Err(PackageError::Toml { path, .. })
        if path.ends_with("world.toml")));
}

#[test]
fn requires_default_messages_for_every_choice_and_option() {
    let scratch = Staging::create(&std::env::temp_dir(), "historia package test")
        .expect("create test directory");
    let root = package(scratch.path());
    let default = scene_root(&root).join("locales/zh-Hans.toml");
    for key in ["choice.reply", "option.leave"] {
        let assignment = format!("{key:?} =");
        let catalog = DEFAULT_CATALOG
            .lines()
            .filter(|line| !line.starts_with(&assignment))
            .collect::<Vec<_>>()
            .join("\n");
        fs::write(&default, catalog).expect("write default catalog without a required key");
        assert!(
            matches!(load(&root), Err(PackageError::Invalid { path, detail })
            if path.ends_with("locales/zh-Hans.toml") && detail.contains(key))
        );
    }
}

#[test]
fn rejects_missing_and_invalid_translations() {
    let scratch = Staging::create(&std::env::temp_dir(), "historia package test")
        .expect("create test directory");
    let root = package(scratch.path());
    let default = scene_root(&root).join("locales/zh-Hans.toml");
    fs::remove_file(&default).expect("remove default catalog");
    assert!(
        matches!(load(&root), Err(PackageError::Invalid { path, detail })
        if path.ends_with("locales/zh-Hans.toml") && detail.contains("missing default locale"))
    );

    fs::write(
        &default,
        DEFAULT_CATALOG.replace("scene.title", "scene.wrong"),
    )
    .expect("write catalog without title");
    assert!(
        matches!(load(&root), Err(PackageError::Invalid { path, detail })
        if path.ends_with("locales/zh-Hans.toml") && detail.contains("missing title key"))
    );

    fs::write(&default, DEFAULT_CATALOG).expect("restore title");
    let translation = scene_root(&root).join("locales/en.toml");
    for (message, error) in [
        (
            r#""event.absent" = "missing""#,
            "missing from default locale",
        ),
        (r#""event.arrive" = "{person}""#, "expected"),
        (
            r#""event.arrive" = "{person, {place}""#,
            "invalid parameter",
        ),
    ] {
        fs::write(&translation, format!("[messages]\n{message}\n")).expect("write translation");
        assert!(
            matches!(load(&root), Err(PackageError::Invalid { path, detail })
            if path.ends_with("locales/en.toml") && detail.contains(error))
        );
    }
}

#[cfg(unix)]
#[test]
fn rejects_symlinks_leaving_the_package_or_discovery_root() {
    use std::os::unix::fs::symlink;

    let scratch = Staging::create(&std::env::temp_dir(), "historia package test")
        .expect("create test directory");
    let outside = Staging::create(&std::env::temp_dir(), "historia package test")
        .expect("create test directory");
    let root = package(scratch.path());
    let outside_package = package(outside.path());
    let entry = root
        .canonicalize()
        .expect("resolve package root")
        .join(SCENE_ENTRY);
    fs::remove_file(&entry).expect("remove script");
    symlink(outside_package.join(SCENE_ENTRY), &entry).expect("create escaped entry");
    assert!(
        matches!(load(&root), Err(PackageError::Invalid { path, detail })
        if path == entry && detail.contains("outside"))
    );

    let link = scratch.path().join("linked package");
    symlink(outside_package, &link).expect("create escaped discovery directory");
    let found = discover(scratch.path()).expect("scan package root");
    assert!(
        matches!(found.as_slice(), [Err(PackageError::Invalid { path, detail }), Ok(_)]
        if path.ends_with("linked package") && detail.contains("outside"))
    );
}

#[test]
fn multi_scene_package_keeps_isolated_worlds_and_digests() {
    let scratch = Staging::create(&std::env::temp_dir(), "historia package test")
        .expect("create test directory");
    let root = scratch.path().join("verification");
    for (scene, protagonist, title) in [("ferry", "visitor", "渡口"), ("letter", "courier", "来信")]
    {
        let scene_dir = root.join("scenes").join(scene);
        fs::create_dir_all(scene_dir.join("locales")).expect("create scene");
        fs::write(
            scene_dir.join("world.toml"),
            format!(
                "protagonist = \"{protagonist}\"\npeople = [\"{protagonist}\"]\nevents = [\"arrive\"]\n"
            ),
        )
        .expect("write world");
        fs::write(scene_dir.join("main.luau"), "return {}\n").expect("write entry");
        fs::write(
            scene_dir.join("locales/zh-Hans.toml"),
            format!("[messages]\n\"scene.title\" = \"{title}\"\n\"event.arrive\" = \"到了\"\n"),
        )
        .expect("write catalog");
    }
    fs::write(
        root.join(MANIFEST_FILE),
        r#"
id = "verification"
version = "0.1.0"
schema_version = 2
api_version = 1
default_locale = "zh-Hans"
title_key = "scene.title"
default_scene = "ferry"

[[scenes]]
id = "ferry"
title_key = "scene.title"
entry = "scenes/ferry/main.luau"

[[scenes]]
id = "letter"
title_key = "scene.title"
entry = "scenes/letter/main.luau"
"#,
    )
    .expect("write manifest");

    let loaded = load(&root).expect("load default scene");
    assert_eq!(loaded.scene_id.as_str(), "ferry");
    assert_eq!(loaded.world.protagonist.as_str(), "visitor");
    assert_eq!(loaded.text("zh-Hans", "scene.title"), Some("渡口"));

    let letter =
        load_scene(&root, Some(&Id::new("letter").expect("scene id"))).expect("load letter");
    assert_eq!(letter.world.protagonist.as_str(), "courier");
    assert_eq!(letter.text("zh-Hans", "scene.title"), Some("来信"));
    assert_ne!(loaded.content_digest(), letter.content_digest());
    let letter_id = Id::new("letter").expect("scene id");
    let (authoring, _) = load_with_sources(&root, Some(&letter_id)).expect("load letter sources");
    let letter_digest = source_digest(&root, Some(&letter_id)).expect("hash letter");
    assert_eq!(letter.content_digest(), letter_digest);
    assert_eq!(authoring.content_digest(), letter_digest);
    assert_eq!(
        source_digest(&root, None).expect("hash default scene"),
        loaded.content_digest()
    );

    let discovered = discover(scratch.path()).expect("discover scenes");
    let mut ids = discovered
        .into_iter()
        .map(|result| result.expect("scene summary"))
        .map(|summary| summary.scene_id.to_string())
        .collect::<Vec<_>>();
    ids.sort();
    assert_eq!(ids, ["ferry".to_owned(), "letter".to_owned()]);
    let batch = load_all(&root).expect("load every scene");
    assert_eq!(batch.len(), 2);
    for (actual, expected) in batch.iter().zip([&loaded, &letter]) {
        assert_eq!(actual.scene_id, expected.scene_id);
        assert_eq!(actual.content_digest(), expected.content_digest());
        assert_eq!(actual.source, expected.source);
    }

    let missing = Path::new("scenes/letter/main.luau");
    fs::remove_file(root.join(missing)).expect("remove second entry");
    let failure = load_all(&root).expect_err("missing second entry must reject the batch");
    assert!(
        matches!(&failure, PackageError::Io { path, source }
            if path.ends_with(missing) && source.kind() == io::ErrorKind::NotFound),
        "应报告第二个场景缺失的入口文件，实际为 {failure}"
    );
    assert_eq!(
        load(&root).expect("first scene is intact").content_digest(),
        loaded.content_digest()
    );
}

#[test]
fn older_schema_takes_precedence_over_missing_manifest_fields() {
    let result = Manifest::parse(MANIFEST_FILE.into(), "schema_version = 1");
    assert!(matches!(
        result,
        Err(PackageError::Version {
            field: "schema_version",
            found: 1,
            supported: SCHEMA_VERSION,
            path,
        }) if path.ends_with(MANIFEST_FILE)
    ));
}

#[test]
fn schema_migration_guidance_is_limited_to_older_schema_versions() {
    let version_error = |field, found, supported| PackageError::Version {
        path: PathBuf::from(MANIFEST_FILE),
        field,
        found,
        supported,
    };
    let guide = concat!(
        "https://github.com/Aoidos-Games/aoidos-historia/blob/main/",
        "ai-docs/architecture/scenarios/package-format.md#旧包迁移"
    );

    for (found, supported) in [(1, 3), (2, 3)] {
        let error = version_error("schema_version", found, supported);
        assert_eq!(error.schema_migration_guide(), Some(guide));
        let message = error.to_string();
        assert!(message.contains(&format!("schema_version {found}, expected {supported}")));
        assert!(message.contains(&format!("schema_version = {supported}")));
        assert!(message.contains(guide));
    }

    for error in [
        version_error("schema_version", 4, 3),
        version_error("schema_version", 3, 3),
        version_error("api_version", 1, 3),
    ] {
        assert_eq!(error.schema_migration_guide(), None);
        assert!(!error.to_string().contains(guide));
    }
}
