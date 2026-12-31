//! 桌面启动入口与会话插件装配。

mod config;
#[cfg(any(unix, windows))]
mod crash_log;
mod desktop_host;
mod desktop_smoke;
#[cfg(feature = "workshop")]
mod handoff;
mod navigation;
mod scenario_source;
mod scene_view;
mod session_clock;
mod session_host;
mod storage;
mod theme;
mod ui;
#[cfg(feature = "workshop")]
mod workshop;

use std::env;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use bevy::log::LogPlugin;
use bevy::prelude::*;
use config::UserConfig;
use historia_core::Id;
use historia_luau::normalize_locale;
use navigation::Page;
use session_host::{Host, UiLocale};

struct Launch {
    config_path: Option<PathBuf>,
    catalog: Option<PathBuf>,
    scenario: Option<PathBuf>,
    scene: Option<Id>,
    language: Option<String>,
    save_dir: Option<PathBuf>,
    smoke: bool,
}

const APP_DIRECTORY: &str = "aoidos-historia";
const USAGE: &str = "aoidos-historia [--config <文件>] [--scenarios <目录>] [--scenario <剧本包>] [--scene <场景>] [--language <语言>] [--save-dir <目录>] [--smoke] | --licenses | --help | -h";

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os().skip(1).collect();
    start(&args, run)
}

fn start(
    args: &[OsString],
    run: impl FnOnce(Launch, UserConfig, Option<&Path>) -> AppExit,
) -> ExitCode {
    if matches!(args, [flag] if flag == "--help" || flag == "-h") {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    if matches!(args, [flag] if flag == "--licenses") {
        println!(
            "{}",
            concat!(
                "Noto Sans SC\n",
                include_str!("../../../assets/fonts/OFL-NotoSansSC.txt"),
                "\n\nNoto Sans TC\n",
                include_str!("../../../assets/fonts/OFL-NotoSansTC.txt"),
            )
        );
        return ExitCode::SUCCESS;
    }
    let mut launch = match parse_args(args) {
        Ok(launch) => launch,
        Err(error) => {
            eprintln!("{error}\n{USAGE}");
            return ExitCode::FAILURE;
        }
    };
    let config_path = launch.config_path.take().or_else(config::default_path);
    let config = match UserConfig::load(config_path.as_deref()) {
        Ok(config) => config,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::FAILURE;
        }
    };
    // 即时退出路径不创建日志。图形后端和脚本宿主初始化前先安装原生处理器。
    #[cfg(any(unix, windows))]
    crash_log::install();
    match run(launch, config, config_path.as_deref()) {
        AppExit::Success => ExitCode::SUCCESS,
        AppExit::Error(code) => ExitCode::from(code.get()),
    }
}

fn parse_args(args: &[OsString]) -> Result<Launch, String> {
    let mut launch = Launch {
        config_path: None,
        catalog: None,
        scenario: None,
        scene: None,
        language: None,
        save_dir: None,
        smoke: false,
    };
    let mut args = args.iter();
    while let Some(flag) = args.next() {
        let mut value = || args.next().ok_or_else(|| format!("缺少 {flag:?} 的参数"));
        match flag.to_str() {
            Some("--config") => launch.config_path = Some(value()?.into()),
            Some("--scenarios") => launch.catalog = Some(value()?.into()),
            Some("--scenario") => launch.scenario = Some(value()?.into()),
            Some("--scene") => {
                let requested = value()?.to_str().ok_or("场景 ID 须为 UTF-8")?;
                launch.scene =
                    Some(Id::new(requested.to_owned()).map_err(|error| error.to_string())?);
            }
            Some("--save-dir") => launch.save_dir = Some(value()?.into()),
            Some("--language") => {
                let requested = value()?.to_str().ok_or("语言标签须为 UTF-8")?;
                launch.language = Some(
                    normalize_locale(requested)
                        .ok_or_else(|| format!("无效的语言标签 {requested:?}"))?,
                );
            }
            Some("--smoke") => launch.smoke = true,
            _ => return Err(format!("未知参数 {flag:?}")),
        }
    }
    if launch.scene.is_some() && launch.scenario.is_none() && !launch.smoke {
        return Err("指定场景时需要 --scenario 或 --smoke".to_owned());
    }
    Ok(launch)
}

fn run(launch: Launch, config: UserConfig, config_path: Option<&Path>) -> AppExit {
    let settings = config.settings.with_cli(launch.language, launch.save_dir);
    let catalog = scenario_source::LocalScenarios::new(launch.catalog)
        .with_player_catalog(settings.scenarios_dir);
    let scenario = launch
        .scenario
        .or_else(|| launch.smoke.then(|| catalog.smoke_package()));
    let title = UiLocale::for_language(&settings.language)
        .window_title()
        .to_owned();
    let mut host = Host::new(catalog, settings.language, launch.smoke);
    if let Some(directory) = settings
        .save_dir
        .or_else(scenario_source::LocalScenarios::save_directory)
    {
        host.set_save_directory(directory);
    }
    let mut app = App::new();
    let plugins = DefaultPlugins
        .set(LogPlugin {
            level: tracing::Level::INFO,
            ..default()
        })
        .set(WindowPlugin {
            primary_window: Some(Window {
                title,
                resolution: (800, 620).into(),
                ..default()
            }),
            ..default()
        });
    if launch.smoke {
        if !desktop_smoke::initialize("Desktop smoke", || {
            app.add_plugins(plugins);
        }) {
            return AppExit::error();
        }
    } else {
        app.add_plugins(plugins);
    }
    if let Some(path) = config_path {
        for field in config.unknown_fields {
            tracing::warn!(config = %path.display(), field, "Ignoring unknown configuration field");
        }
    }
    configure_desktop(
        &mut app,
        host,
        desktop_host::StartupScenario {
            path: scenario,
            scene: launch.scene,
        },
    );
    app.run()
}

fn configure_desktop(app: &mut App, host: Host, startup: desktop_host::StartupScenario) {
    app.insert_resource(ClearColor(Color::srgb(0.12, 0.10, 0.08)))
        .init_state::<Page>()
        .init_resource::<ui::Actions>()
        .insert_non_send(host)
        .insert_resource(startup);
    #[cfg(feature = "workshop")]
    app.add_plugins(workshop::WorkshopPlugin);
    app.add_systems(PreStartup, theme::load_fonts)
        .add_systems(Startup, (ui::camera, desktop_host::begin))
        .add_systems(
            Update,
            (
                ui::scroll,
                desktop_host::tick,
                ui::input,
                // 紧随 ui::input 之后在同帧将宿主的打开请求写入 WorkshopOpen，
                // 确保下一帧 OnEnter(Page::Workshop) 读取到最新的工坊打开参数与已清理的诊断。
                #[cfg(feature = "workshop")]
                desktop_host::editor_updates,
                // 先接收退出、取消和工坊请求，再发布当前代际的结果，供本帧界面和冒烟检查读取。
                desktop_host::poll,
                desktop_host::sync_window_title,
                ui::render,
                ui::update_clock_label,
                desktop_host::smoke,
            )
                .chain(),
        );
}

#[cfg(test)]
mod tests {
    #![allow(clippy::expect_used)]

    mod desktop_flows;

    use super::*;

    #[test]
    fn language_flag_normalizes_supported_aliases() {
        for (input, expected) in [
            ("zh-CN", "zh-CN"),
            ("zh-Hans-CN", "zh-Hans-CN"),
            ("zh-singapore", "zh-singapore"),
            ("en-US", "en-US"),
            ("en_US", "en-US"),
            ("EN", "en"),
        ] {
            let args = [OsString::from("--language"), OsString::from(input)];
            assert_eq!(
                parse_args(&args)
                    .expect("parse valid language flag")
                    .language
                    .as_deref(),
                Some(expected)
            );
        }
    }

    #[test]
    fn language_flag_rejects_invalid_tags() {
        let args = [OsString::from("--language"), OsString::from("en--US")];
        assert!(matches!(parse_args(&args), Err(error) if error.contains("en--US")));
    }

    #[test]
    fn chinese_regions_use_the_matching_window_title() {
        for (language, expected) in [
            ("zh-HK", "Aoidos Historia · 往事錄"),
            ("zh-hongkong", "Aoidos Historia · 往事錄"),
            ("zh-TW", "Aoidos Historia · 往事錄"),
            ("zh-taiwan", "Aoidos Historia · 往事錄"),
            ("zh-MO", "Aoidos Historia · 往事錄"),
            ("zh-macau", "Aoidos Historia · 往事錄"),
            ("zh-macao", "Aoidos Historia · 往事錄"),
            ("zh-SG", "Aoidos Historia · 往事录"),
            ("zh-singapore", "Aoidos Historia · 往事录"),
            ("zh-Hans-CN", "Aoidos Historia · 往事录"),
            ("en-GB", "Aoidos Historia · 往事录"),
        ] {
            assert_eq!(
                UiLocale::for_language(language).window_title(),
                expected,
                "{language}"
            );
        }
    }
}
