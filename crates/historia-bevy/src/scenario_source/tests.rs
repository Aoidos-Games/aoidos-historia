#![allow(clippy::expect_used)]

use std::fs;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        loop {
            let nonce = NEXT.fetch_add(1, Ordering::Relaxed);
            let path =
                env::temp_dir().join(format!("historia source {} {nonce}", std::process::id()));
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

fn manifest(path: &Path, version: &str) {
    fs::create_dir_all(path).expect("create package directory");
    fs::write(
        path.join("scenario.toml"),
        format!(
            r#"
id = "test-scenario"
version = "{version}"
schema_version = 1
api_version = 1
default_locale = "en"
title_key = "scene.title"
entry = "main.luau"
"#
        ),
    )
    .expect("write manifest");
}

#[test]
fn uses_platform_data_directories_with_absolute_environment_paths() {
    let home = env::current_dir()
        .expect("absolute base path")
        .join("example home");
    let local_app_data = home.join("example local data");
    let xdg_data_home = home.join("example XDG data");
    let lookup = |name: &str| match name {
        "HOME" => Some(home.clone()),
        "LOCALAPPDATA" => Some(local_app_data.clone()),
        "XDG_DATA_HOME" => Some(xdg_data_home.clone()),
        _ => None,
    };
    assert_eq!(
        player_catalog("windows", lookup),
        Some(local_app_data.join("aoidos-historia/scenarios"))
    );
    assert_eq!(
        player_catalog("macos", lookup),
        Some(home.join("Library/Application Support/aoidos-historia/scenarios"))
    );
    assert_eq!(
        player_catalog("linux", lookup),
        Some(xdg_data_home.join("aoidos-historia/scenarios"))
    );
    for invalid_xdg in [
        None,
        Some(PathBuf::new()),
        Some(PathBuf::from("relative data")),
    ] {
        let fallback = |name: &str| match name {
            "XDG_DATA_HOME" => invalid_xdg.clone(),
            "HOME" => Some(home.clone()),
            _ => None,
        };
        assert_eq!(
            player_catalog("linux", fallback),
            Some(home.join(".local/share/aoidos-historia/scenarios"))
        );
    }
    assert_eq!(player_catalog("windows", |_| None), None);
    assert_eq!(
        player_catalog("linux", |_| Some(PathBuf::from("relative"))),
        None
    );
}

#[test]
fn chooses_install_location_and_only_falls_back_inside_checkout() {
    let scratch = Scratch::new();
    let checkout = scratch.0.join("checkout");
    let development = checkout.join("scenarios");
    let foreign = scratch.0.join("foreign working directory");
    let executable = scratch.0.join("installation/aoidos-historia");
    let installed = scratch.0.join("installation/scenarios");
    fs::create_dir_all(&development).expect("create checkout catalog");
    fs::create_dir_all(foreign.join("scenarios")).expect("create foreign catalog");
    assert_eq!(
        primary_catalog(&checkout, Some(&foreign), Some(&executable)),
        installed
    );
    assert_eq!(
        primary_catalog(&checkout, Some(&checkout), Some(&executable)),
        development
    );
    fs::create_dir_all(&installed).expect("create installed catalog");
    for directory in [&foreign, &checkout] {
        assert_eq!(
            primary_catalog(&checkout, Some(directory), Some(&executable)),
            installed
        );
    }
}

#[test]
fn honors_explicit_catalog_override() {
    let scratch = Scratch::new();
    let override_root = scratch.0.join("only my scenarios");
    let source = LocalScenarios::new(Some(override_root.clone()));
    assert_eq!(
        source.smoke_package(),
        override_root.join("tea-at-the-ferry")
    );
    assert!(source.player.is_none());
    assert_eq!(
        source.workshop_catalog().as_deref(),
        Some(override_root.as_path())
    );
    assert!(!source.is_official(&override_root.join("example")));
    assert!(!LocalScenarios::may_exist(&override_root));
    assert!(matches!(source.discover().as_slice(), [Err(error)]
        if error.detail.contains("only my scenarios") && error.conflict.is_none()));
}

#[test]
fn isolates_primary_failure_and_ignores_absent_optional_root() {
    let scratch = Scratch::new();
    let missing = scratch.0.join("missing catalog");
    let available = scratch.0.join("available catalog");
    manifest(&available.join("one"), "1.0.0");
    let source = LocalScenarios {
        primary: missing.clone(),
        player: Some(available.clone()),
        explicit: false,
    };
    assert!(
        matches!(source.discover().as_slice(), [Err(error), Ok(summary)]
        if error.detail.contains("missing catalog") && summary.id.as_str() == "test-scenario")
    );

    let source = LocalScenarios {
        primary: available,
        player: Some(missing),
        explicit: false,
    };
    assert!(matches!(source.discover().as_slice(), [Ok(_)]));
}

#[test]
fn rejects_all_copies_of_a_version_across_sources() {
    let scratch = Scratch::new();
    let primary = scratch.0.join("installation");
    let player = scratch.0.join("player");
    manifest(&primary.join("cross root"), "1.0.0");
    manifest(&primary.join("local first"), "2.0.0");
    manifest(&primary.join("local second"), "2.0.0");
    manifest(&player.join("cross root"), "1.0.0");
    manifest(&player.join("local copy"), "2.0.0");
    manifest(&player.join("other version"), "3.0.0");

    let found = LocalScenarios {
        primary,
        player: Some(player),
        explicit: false,
    }
    .discover();
    let [
        Err(first),
        Err(second),
        Err(third),
        Err(fourth),
        Err(fifth),
        Ok(other),
    ] = found.as_slice()
    else {
        panic!("unexpected discovery results: {found:?}");
    };
    assert_eq!(other.version, "3.0.0");
    for (error, version) in [
        (first, "1.0.0"),
        (second, "2.0.0"),
        (third, "2.0.0"),
        (fourth, "1.0.0"),
        (fifth, "2.0.0"),
    ] {
        assert!(error.detail.contains("duplicate scenario"));
        assert!(matches!(&error.conflict, Some((id, found))
            if id.as_str() == "test-scenario" && found == version));
    }
}

#[test]
fn scans_canonical_aliases_of_a_source_once() {
    let scratch = Scratch::new();
    let primary = scratch.0.join("shared");
    manifest(&primary.join("one"), "1.0.0");
    let player = primary.join("..").join("shared");
    let source = LocalScenarios {
        primary,
        player: Some(player),
        explicit: false,
    };
    assert!(matches!(source.discover().as_slice(), [Ok(_)]));
}
