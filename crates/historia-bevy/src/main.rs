//! 桌面启动入口与会话插件装配。

mod scenario_source;
mod session_host;
mod ui;
mod workshop;

use std::env;
use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;

use bevy::prelude::*;
use session_host::{Host, Page};

struct Launch {
    catalog: Option<PathBuf>,
    scenario: Option<PathBuf>,
    language: String,
    smoke: bool,
}

const USAGE: &str = "aoidos-historia [--scenarios <目录>] [--scenario <剧本包>] [--language <语言>] [--smoke] | --licenses";

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os().skip(1).collect();
    if matches!(args.as_slice(), [flag] if flag == "--help" || flag == "-h") {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    if matches!(args.as_slice(), [flag] if flag == "--licenses") {
        println!(
            "{}",
            include_str!("../../../assets/fonts/OFL-NotoSansSC.txt")
        );
        return ExitCode::SUCCESS;
    }
    let launch = match parse_args(&args) {
        Ok(launch) => launch,
        Err(error) => {
            eprintln!("{error}\n{USAGE}");
            return ExitCode::FAILURE;
        }
    };
    match run(launch) {
        AppExit::Success => ExitCode::SUCCESS,
        AppExit::Error(code) => ExitCode::from(code.get()),
    }
}

fn parse_args(args: &[OsString]) -> Result<Launch, String> {
    let mut launch = Launch {
        catalog: None,
        scenario: None,
        language: "zh-Hans".to_owned(),
        smoke: false,
    };
    let mut args = args.iter();
    while let Some(flag) = args.next() {
        let mut value = || args.next().ok_or_else(|| format!("缺少 {flag:?} 的参数"));
        match flag.to_str() {
            Some("--scenarios") => launch.catalog = Some(value()?.into()),
            Some("--scenario") => launch.scenario = Some(value()?.into()),
            Some("--language") => {
                launch.language = value()?.to_str().ok_or("语言标签须为 UTF-8")?.to_owned();
            }
            Some("--smoke") => launch.smoke = true,
            _ => return Err(format!("未知参数 {flag:?}")),
        }
    }
    Ok(launch)
}

fn run(launch: Launch) -> AppExit {
    let catalog = scenario_source::LocalScenarios::new(launch.catalog);
    let scenario = launch
        .scenario
        .or_else(|| launch.smoke.then(|| catalog.smoke_package()));
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Aoidos Historia · 往事录".to_owned(),
                resolution: (800, 620).into(),
                ..default()
            }),
            ..default()
        }))
        .insert_resource(ClearColor(Color::srgb(0.12, 0.10, 0.08)))
        .init_state::<Page>()
        .init_resource::<ui::Actions>()
        .insert_non_send(Host::new(catalog, launch.language, launch.smoke))
        .insert_resource(session_host::StartupScenario(scenario))
        .add_plugins(workshop::WorkshopPlugin)
        .add_systems(PreStartup, ui::load_font)
        .add_systems(Startup, (ui::camera, session_host::begin))
        .add_systems(
            Update,
            (
                ui::scroll,
                ui::input,
                session_host::editor_updates,
                session_host::poll,
                ui::render,
                session_host::smoke,
            )
                .chain(),
        )
        .run()
}
