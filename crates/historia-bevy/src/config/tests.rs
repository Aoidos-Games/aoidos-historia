#![allow(clippy::expect_used)]

use std::ffi::OsString;

use crate::parse_args;
use yuki_platform::staging::Staging;

use super::*;

#[test]
fn finds_platform_configuration_paths() {
    let scratch = Staging::create(&std::env::temp_dir(), "historia-config")
        .expect("create config test directory");
    let home = scratch.path().join("home directory");
    let roaming = scratch.path().join("roaming data");
    let xdg = scratch.path().join("XDG configuration");
    let lookup = |key: &str| match key {
        "APPDATA" => Some(roaming.clone()),
        "HOME" => Some(home.clone()),
        "XDG_CONFIG_HOME" => Some(xdg.clone()),
        _ => None,
    };
    assert_eq!(
        platform_path("windows", lookup),
        Some(roaming.join("aoidos-historia").join("config.toml"))
    );
    assert_eq!(
        platform_path("macos", lookup),
        Some(home.join("Library/Application Support/aoidos-historia/config.toml"))
    );
    assert_eq!(
        platform_path("linux", lookup),
        Some(xdg.join("aoidos-historia").join("config.toml"))
    );
}

#[test]
fn absent_configuration_keeps_built_in_defaults() {
    let scratch = Staging::create(&std::env::temp_dir(), "historia-config")
        .expect("create config test directory");
    let path = scratch.path().join("missing.toml");
    for path in [None, Some(path.as_path())] {
        let config = UserConfig::load(path).expect("use defaults for absent file");
        assert_eq!(config.settings.language, "zh-Hans");
        assert_eq!(config.settings.save_dir, None);
        assert_eq!(config.settings.scenarios_dir, None);
        assert_eq!(config.unknown_fields, Vec::<String>::new());
    }
    assert!(!path.try_exists().expect("check config file absence"));
}

#[test]
fn configured_language_and_directories_override_defaults() {
    let scratch = Staging::create(&std::env::temp_dir(), "historia-config")
        .expect("create config test directory");
    let path = scratch.path().join("user settings.toml");
    fs::write(
        &path,
        "schema_version = 1\nlanguage = 'EN_us'\nsave_dir = 'my saves'\nscenarios_dir = 'my stories'\n",
    )
    .expect("write version 1 settings");
    let config = UserConfig::load(Some(&path)).expect("read valid settings");
    let applied = config.settings.with_cli(None, None);
    assert_eq!(applied.language, "en-US");
    assert_eq!(applied.save_dir, Some(scratch.path().join("my saves")));
    assert_eq!(
        applied.scenarios_dir,
        Some(scratch.path().join("my stories"))
    );
}

#[test]
fn cli_settings_take_precedence_without_rewriting_the_config_file() {
    let scratch = Staging::create(&std::env::temp_dir(), "historia-config")
        .expect("create config test directory");
    let path = scratch.path().join("explicit config.toml");
    let source =
        "# User settings\nschema_version = 1\nlanguage = 'en'\nsave_dir = 'configured saves'\n";
    fs::write(&path, source).expect("write settings to explicit path");
    let args = [
        OsString::from("--config"),
        path.into_os_string(),
        OsString::from("--language"),
        OsString::from("zh_TW"),
        OsString::from("--save-dir"),
        OsString::from("CLI saves"),
    ];
    let launch = parse_args(&args).expect("parse override flags");
    let path = launch.config_path.as_deref().expect("get explicit path");
    let config = UserConfig::load(Some(path)).expect("load explicit config");
    let applied = config.settings.with_cli(launch.language, launch.save_dir);
    assert_eq!(applied.language, "zh-TW");
    assert_eq!(applied.save_dir, Some(PathBuf::from("CLI saves")));
    assert_eq!(
        fs::read_to_string(path).expect("read original file"),
        source
    );
}

#[test]
fn preserves_absolute_configuration_directories() {
    let scratch = Staging::create(&std::env::temp_dir(), "historia-config")
        .expect("create config test directory");
    let config_path = scratch.path().join("another").join("config.toml");
    let base = scratch.path().join("saves");
    let mut fields = Table::new();
    fields.insert(
        "save_dir".to_owned(),
        Value::String(base.to_str().expect("UTF-8 test path").to_owned()),
    );
    assert_eq!(
        take_directory(&mut fields, "save_dir", &config_path).expect("validate absolute path"),
        Some(base)
    );
}

#[test]
fn exposes_unknown_setting_names_without_applying_them() {
    let scratch = Staging::create(&std::env::temp_dir(), "historia-config")
        .expect("create config test directory");
    let path = scratch.path().join("config.toml");
    fs::write(
        &path,
        "schema_version = 1\nscenario = 'one-off'\nsmoke = true\n[graphics]\nv_sync = true\n",
    )
    .expect("write unknown future fields");
    let config = UserConfig::load(Some(&path)).expect("ignore unknown fields");
    let launch = parse_args(&[]).expect("parse default launch");
    assert_eq!(config.settings.language, "zh-Hans");
    assert_eq!(config.unknown_fields, ["graphics", "scenario", "smoke"]);
    assert_eq!(launch.scenario, None);
    assert!(!launch.smoke);
}

#[test]
fn invalid_setting_diagnostic_identifies_path_field_and_expected_type() {
    let scratch = Staging::create(&std::env::temp_dir(), "historia-config")
        .expect("create config test directory");
    let path = scratch.path().join("bad settings.toml");
    for (source, field, expected) in [
        ("", "schema_version", "an integer"),
        ("schema_version = '1'", "schema_version", "an integer"),
        (
            "schema_version = 1\nlanguage = 'en--US'",
            "language",
            LANGUAGE_TAG,
        ),
        ("schema_version = 1\nlanguage = 3", "language", LANGUAGE_TAG),
        (
            "schema_version = 1\nsave_dir = true",
            "save_dir",
            DIRECTORY_PATH,
        ),
        (
            "schema_version = 1\nsave_dir = ''",
            "save_dir",
            DIRECTORY_PATH,
        ),
        (
            "schema_version = 1\nscenarios_dir = \"bad\\u0000directory\"",
            "scenarios_dir",
            DIRECTORY_PATH,
        ),
    ] {
        fs::write(&path, source).expect("write invalid settings");
        let error = UserConfig::load(Some(&path)).expect_err("reject invalid settings");
        assert_eq!(
            error.to_string(),
            format!(
                "Configuration {}: field {field:?} must be {expected}",
                path.display()
            ),
            "{source:?}"
        );
    }
}

#[test]
fn unsupported_version_takes_precedence_over_settings_and_leaves_file_intact() {
    let scratch = Staging::create(&std::env::temp_dir(), "historia-config")
        .expect("create config test directory");
    let path = scratch.path().join("unsupported.toml");
    for version in [0, 2] {
        let source = format!("schema_version = {version}\nlanguage = true\n");
        fs::write(&path, &source).expect("write settings for unsupported version");
        let error = UserConfig::load(Some(&path)).expect_err("reject unsupported version");
        assert_eq!(
            error.to_string(),
            format!(
                "Configuration {}: unsupported schema_version {version}, expected 1",
                path.display()
            )
        );
        assert_eq!(
            fs::read_to_string(&path).expect("read original file"),
            source
        );
    }
}

#[test]
fn malformed_toml_includes_the_path_and_parser_diagnostic() {
    let scratch = Staging::create(&std::env::temp_dir(), "historia-config")
        .expect("create config test directory");
    let path = scratch.path().join("invalid.toml");
    fs::write(&path, "schema_version =").expect("write malformed TOML");
    let error = UserConfig::load(Some(&path)).expect_err("reject malformed TOML");
    assert!(matches!(error.kind, ConfigErrorKind::Parse(_)));
    assert!(
        error
            .to_string()
            .starts_with(&format!("Configuration {}: invalid TOML:", path.display()))
    );
}

#[test]
fn load_reports_existing_non_file_as_an_io_error() {
    let scratch = Staging::create(&std::env::temp_dir(), "historia-config")
        .expect("create config test directory");
    let error = UserConfig::load(Some(scratch.path())).expect_err("reject existing directory");
    assert!(matches!(error.kind, ConfigErrorKind::Read(_)));
    assert_eq!(error.path, scratch.path());
}
