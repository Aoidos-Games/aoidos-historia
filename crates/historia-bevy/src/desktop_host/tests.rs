use std::error::Error;
use std::sync::Arc;
use std::time::{Duration, Instant};

use historia_luau::{Scenario, load};

use crate::scenario_source::LocalScenarios;

use super::*;

#[test]
fn editor_updates_hands_off_preview_console_and_rescan_across_pages() -> Result<(), Box<dyn Error>>
{
    let mut app = workshop_app(load(&preview_path())?);

    // 1. 工坊页提交已准备试玩，宿主切入会话并同步控制台状态与试玩轨迹。
    app.update();
    assert!(
        app.world()
            .resource::<WorkshopCommand>()
            .prepared_preview
            .is_none()
    );
    assert!(matches!(
        *app.world().resource::<NextState<Page>>(),
        NextState::Pending(Page::Loading)
    ));
    wait_for_preview(&mut app, Page::InSession)?;
    let status = app.world().resource::<PreviewStatus>();
    assert!(status.active);
    assert!(
        status
            .trace_lines
            .first()
            .is_some_and(|line| line.starts_with("#1 · 种子 ")),
        "试玩启动后应同步初始轨迹行，实际为 {:?}",
        status.trace_lines
    );
    assert!(
        app.world()
            .non_send::<Host>()
            .preview_console_open()
            .is_some_and(|open| open)
    );

    // 2. 试玩态在会话中关闭控制台，editor_updates 将状态回写到 WorkshopFeedback。
    app.world_mut()
        .non_send_mut::<Host>()
        .handle(&Action::ToggleConsole, Page::InSession);
    app.update();
    assert!(!app.world().resource::<WorkshopFeedback>().console_open());

    // 3. 回到菜单页并收到 rescan 命令时，触发后台目录重扫并切入加载页。
    app.world_mut()
        .non_send_mut::<Host>()
        .handle(&Action::Exit, Page::InSession);
    app.world_mut()
        .resource_mut::<NextState<Page>>()
        .set(Page::Menu);
    app.world_mut().resource_mut::<WorkshopCommand>().rescan = true;
    app.update();
    assert!(!app.world().resource::<WorkshopCommand>().rescan);
    assert!(matches!(
        *app.world().resource::<NextState<Page>>(),
        NextState::Pending(Page::Loading)
    ));
    assert!(!app.world().non_send::<Host>().can_rescan());
    Ok(())
}

#[test]
fn failed_preview_assembly_returns_to_workshop_with_diagnostic() -> Result<(), Box<dyn Error>> {
    let mut scenario = load(&preview_path())?;
    scenario.source = "error('preview initialization failed')".to_owned();
    let mut app = workshop_app(scenario);

    app.update();
    wait_for_preview(&mut app, Page::Workshop)?;

    let world = app.world();
    let feedback = world.resource::<WorkshopFeedback>();
    assert!(
        feedback
            .diagnostic()
            .is_some_and(|diagnostic| diagnostic.contains("preview initialization failed")),
        "试玩装配错误应进入工坊控制台，实际诊断为 {:?}",
        feedback.diagnostic()
    );
    assert!(matches!(
        *world.resource::<NextState<Page>>(),
        NextState::Unchanged
    ));
    assert!(!world.resource::<PreviewStatus>().active);
    assert!(
        world
            .resource::<WorkshopCommand>()
            .prepared_preview
            .is_none()
    );
    Ok(())
}

fn wait_for_preview(app: &mut App, expected: Page) -> Result<(), Box<dyn Error>> {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        app.update();
        let page = *app.world().resource::<State<Page>>().get();
        if page != Page::Loading {
            assert_eq!(page, expected);
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err("等待后台装配试玩超时".into());
        }
        std::thread::yield_now();
    }
}

fn preview_path() -> PathBuf {
    PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../scenarios/verification"
    ))
}

fn workshop_app(scenario: Scenario) -> App {
    let mut app = App::new();
    let mut feedback = WorkshopFeedback::default();
    feedback.set_console_open(true);
    app.init_resource::<WorkshopOpen>()
        .insert_resource(WorkshopCommand {
            prepared_preview: Some(Arc::new(scenario)),
            rescan: false,
        })
        .init_resource::<PreviewStatus>()
        .insert_resource(feedback)
        .add_plugins(bevy::state::app::StatesPlugin)
        .insert_state(Page::Workshop)
        .insert_non_send(Host::new(
            LocalScenarios::new(None),
            "zh-Hans".to_owned(),
            false,
        ))
        // 固定从加载页开始轮询，使装配速度不影响入口和返回页的断言。
        .add_systems(
            Update,
            (editor_updates, poll.run_if(in_state(Page::Loading))).chain(),
        );
    app
}
