#![allow(clippy::expect_used)]

use std::sync::atomic::{AtomicUsize, Ordering};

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

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        loop {
            let nonce = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "historia package test {} {nonce}",
                std::process::id()
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => panic!("cannot create test directory: {error}"),
            }
        }
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn manifest(version: &str, entry: &str) -> String {
    format!(
        r#"
id = "first-encounter"
version = "{version}"
schema_version = 1
api_version = 1
default_locale = "zh-Hans"
title_key = "scene.title"
entry = "{entry}"
"#
    )
}

fn package(parent: &Path) -> PathBuf {
    let root = parent.join("示例 package");
    fs::create_dir_all(root.join("locales")).expect("create locales");
    fs::create_dir_all(root.join("script files")).expect("create scripts");
    fs::write(
        root.join(MANIFEST),
        manifest("1.0.0", "./script files/main.luau"),
    )
    .expect("write manifest");
    fs::write(root.join("world.toml"), WORLD).expect("write world");
    fs::write(root.join("locales/zh-Hans.toml"), DEFAULT_CATALOG).expect("write default catalog");
    fs::write(root.join("script files/main.luau"), "return {}\n").expect("write entry");
    root
}

#[test]
fn loads_nested_entry_and_resolves_catalogs() {
    let scratch = Scratch::new();
    let root = package(&scratch.0);
    let translation = r#"
[messages]
"scene.title" = "Scenario"
"event.arrive" = "At {place}, {person} said {{here}} to {person}."
"#;
    fs::write(root.join("locales/en.toml"), translation).expect("write translation");

    let loaded = load(&root).expect("load valid package");
    assert_eq!(loaded.id.as_str(), "first-encounter");
    assert_eq!(loaded.entry_path, Path::new("script files/main.luau"));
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
    assert_eq!(loaded.text("fr", &loaded.title_key), Some("剧本"));
    assert_eq!(loaded.text("en", "missing"), None);
}

#[test]
fn discovers_manifests_without_reading_package_content_and_isolates_errors() {
    let scratch = Scratch::new();
    for (name, version) in [
        ("a-copy", "1.0.0"),
        ("b-version", "2.0.0"),
        ("c-copy", "1.0.0"),
        ("d-incompatible", "3.0.0"),
    ] {
        let root = scratch.0.join(name);
        fs::create_dir(&root).expect("create package directory");
        let manifest = manifest(version, "main.luau");
        let manifest = if name == "d-incompatible" {
            manifest.replace("schema_version = 1", "schema_version = 2")
        } else {
            manifest
        };
        fs::write(root.join(MANIFEST), manifest).expect("write manifest");
    }
    fs::write(scratch.0.join("README.md"), "ignored").expect("write unrelated file");

    let found = discover(&scratch.0).expect("scan package root");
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
    let scratch = Scratch::new();
    let root = package(&scratch.0);
    let manifest_path = root.join(MANIFEST);
    for (manifest, detail) in [
        (manifest("1.0.0", "../escape.luau"), "relative .luau"),
        (manifest("1.0.0", "/absolute.luau"), "relative .luau"),
        (manifest("1.0.0", "C:/absolute.luau"), "relative .luau"),
        (manifest("1.0.0", "main.lua"), "relative .luau"),
        (
            manifest("1.0.0", "main.luau").replace("first-encounter", "场景"),
            "invalid ID",
        ),
    ] {
        fs::write(&manifest_path, manifest).expect("write invalid manifest");
        assert!(
            matches!(load(&root), Err(PackageError::Invalid { path, detail: actual })
            if path.ends_with(MANIFEST) && actual.contains(detail))
        );
    }
    fs::write(
        &manifest_path,
        manifest("1.0.0", "main.luau").replace("api_version = 1", "api_version = 2"),
    )
    .expect("write unsupported API version");
    assert!(matches!(
        load(&root),
        Err(PackageError::Version {
            field: "api_version",
            ..
        })
    ));

    fs::write(manifest_path, manifest("1.0.0", "main.luau")).expect("restore valid manifest");
    fs::write(root.join("main.luau"), [0xff]).expect("write invalid UTF-8");
    assert!(matches!(load(&root), Err(PackageError::Io { path, source })
        if path.ends_with("main.luau") && source.kind() == io::ErrorKind::InvalidData));
}

#[test]
fn limits_file_size_before_utf8_validation() {
    let scratch = Scratch::new();
    let root = package(&scratch.0);
    let entry = root.join("script files/main.luau");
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
    let scratch = Scratch::new();
    let root = package(&scratch.0);
    let world = root.join("world.toml");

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
    let scratch = Scratch::new();
    let root = package(&scratch.0);
    let default = root.join("locales/zh-Hans.toml");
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
    let scratch = Scratch::new();
    let root = package(&scratch.0);
    let default = root.join("locales/zh-Hans.toml");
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
    let translation = root.join("locales/en.toml");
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

    let scratch = Scratch::new();
    let outside = Scratch::new();
    let root = package(&scratch.0);
    let outside_package = package(&outside.0);
    let entry = root
        .canonicalize()
        .expect("resolve package root")
        .join("script files/main.luau");
    fs::remove_file(&entry).expect("remove script");
    symlink(outside_package.join("script files/main.luau"), &entry).expect("create escaped entry");
    assert!(
        matches!(load(&root), Err(PackageError::Invalid { path, detail })
        if path == entry && detail.contains("outside"))
    );

    let link = scratch.0.join("linked package");
    symlink(outside_package, &link).expect("create escaped discovery directory");
    let found = discover(&scratch.0).expect("scan package root");
    assert!(
        matches!(found.as_slice(), [Err(PackageError::Invalid { path, detail }), Ok(_)]
        if path.ends_with("linked package") && detail.contains("outside"))
    );
}
