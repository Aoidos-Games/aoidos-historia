use std::collections::BTreeMap;
use std::error::Error;
use std::fs;
use std::path::Path;
use std::time::Duration;

use crate::test_support::Scratch;

use super::*;

#[test]
fn cancellation_keeps_the_worker_slot_and_discards_its_result() -> Result<(), Box<dyn Error>> {
    let mut host = Host::new(LocalScenarios::new(None), "en".to_owned(), false);
    let (sender, receiver) = mpsc::sync_channel(1);
    host.pending = Some(Pending {
        receiver,
        canceled: false,
    });
    let mut next = NextState::default();
    host.handle(&Action::Cancel, Page::Loading, &mut next);

    let retry = host.start(&mut next, || Err("不应并行执行".to_owned()));
    assert!(retry.is_err());
    assert!(host.finish_pending().is_none());
    sender.send(Err("已取消读取的诊断".to_owned()))?;
    assert!(host.finish_pending().is_none());
    assert!(host.pending.is_none());
    assert!(host.error.is_none());
    Ok(())
}

#[test]
fn workshop_preview_uses_the_runtime_and_returns_to_the_draft() -> Result<(), Box<dyn Error>> {
    let root = PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../scenarios/tea-at-the-ferry"
    ));
    let mut host = Host::new(LocalScenarios::new(None), "zh-Hans".to_owned(), false);
    let mut state = NextState::default();
    host.preview_prepared(Arc::new(load(&root)?), &mut state)?;
    assert!(matches!(state, NextState::Pending(Page::InSession)));
    host.handle(&Action::Advance(Minute(5)), Page::InSession, &mut state);
    assert!(
        host.preview
            .trace
            .iter()
            .any(|line| line.contains("conversation ← arrival"))
    );
    let view = host.view(Page::InSession);
    assert_eq!(view.title, "渡口茶棚");
    assert!(view.actions.iter().any(|(label, _)| label == "回到工坊"));
    host.handle(&Action::Exit, Page::InSession, &mut state);
    assert!(matches!(state, NextState::Pending(Page::Workshop)));
    assert!(host.active.is_none());
    assert!(!host.preview.active);
    Ok(())
}

#[test]
fn startup_scan_shows_bundled_titles_without_loading_lua() -> Result<(), Box<dyn Error>> {
    let catalog = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenarios"));
    for (language, titles) in [
        ("zh-Hans", ["渡口茶棚", "晨市来客", "小镇来信", "城门开时"]),
        (
            "en",
            [
                "Tea at the Ferry",
                "Market at Dawn",
                "A Letter Across the River",
                "When the Town Gate Opens",
            ],
        ),
    ] {
        let source = LocalScenarios::new(Some(catalog.clone()));
        let mut host = Host::new(source.clone(), language.to_owned(), false);
        assert_eq!(
            host.publish(scan_catalog(&source, false, &[], host.ui_locale()))?,
            Page::Menu
        );
        for required_id in [
            "tea-at-the-ferry",
            "market-at-dawn",
            "town-letter",
            "at-the-town-gate",
        ] {
            assert!(
                host.catalog
                    .entries
                    .iter()
                    .any(|entry| entry.summary.id.as_str() == required_id),
                "目录扫描缺少必需官方剧本 {required_id}"
            );
        }
        assert!(
            host.catalog
                .entries
                .iter()
                .all(|entry| entry.verified.is_none())
        );
        let view = host.view(Page::Menu);
        for title in titles {
            assert!(view.actions.iter().any(|(label, _)| label.contains(title)));
        }
        let mut next = NextState::default();
        open_and_wait(&mut host, &mut next, &catalog.join("tea-at-the-ferry"))?;
        host.handle(&Action::Exit, Page::InSession, &mut next);
        let returned = host.view(Page::Menu);
        for title in titles {
            assert!(
                returned
                    .actions
                    .iter()
                    .any(|(label, _)| label.contains(title))
            );
        }
    }
    Ok(())
}

#[test]
fn hong_kong_chinese_uses_traditional_ui_and_scenario_text() -> Result<(), Box<dyn Error>> {
    let catalog = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenarios"));
    let source = LocalScenarios::new(Some(catalog.clone()));
    let mut host = Host::new(source.clone(), "zh-hongkong".to_owned(), false);
    assert_eq!(
        host.publish(scan_catalog(&source, false, &[], host.ui_locale()))?,
        Page::Menu
    );

    let menu = host.view(Page::Menu);
    assert_eq!(menu.title, "往事錄");
    assert!(menu.lines.iter().any(|line| line == "選擇官方劇本或模組。"));
    assert!(menu.actions.iter().any(|(label, _)| label == "模組工坊"));
    assert!(
        menu.actions
            .iter()
            .any(|(label, _)| label.contains("晨市來客"))
    );
    assert!(
        menu.actions
            .iter()
            .any(|(label, _)| label.contains("渡口茶棚"))
    );

    let loading = host.view(Page::Loading);
    assert_eq!(loading.lines, ["正在載入內容…"]);

    let mut next = NextState::default();
    open_and_wait(&mut host, &mut next, &catalog.join("tea-at-the-ferry"))?;
    let session = host.view(Page::InSession);
    assert_eq!(session.title, "渡口茶棚");
    assert!(
        session
            .clock
            .is_some_and(|(_, line)| line.starts_with("日序 "))
    );
    Ok(())
}

#[test]
fn regional_english_preferences_share_the_english_ui() -> Result<(), Box<dyn Error>> {
    let catalog = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenarios"));
    for language in ["en-US", "en-GB", "fr-CA"] {
        let source = LocalScenarios::new(Some(catalog.clone()));
        let mut host = Host::new(source.clone(), language.to_owned(), false);
        assert_eq!(
            host.publish(scan_catalog(&source, false, &[], host.ui_locale()))?,
            Page::Menu
        );
        let menu = host.view(Page::Menu);
        assert_eq!(menu.title, "Aoidos Historia");
        assert!(
            menu.lines
                .iter()
                .any(|line| line == "Choose an official scenario or a mod.")
        );
        assert!(
            menu.actions
                .iter()
                .any(|(label, _)| label == "Mod workshop")
        );
        assert!(
            menu.actions
                .iter()
                .any(|(label, _)| label.contains("Tea at the Ferry"))
        );
    }
    Ok(())
}

#[test]
fn failed_workshop_preview_returns_to_the_editor_with_diagnostic() -> Result<(), Box<dyn Error>> {
    let (sender, receiver) = mpsc::sync_channel(1);
    let mut host = Host::new(LocalScenarios::new(None), "zh-Hans".to_owned(), false);
    host.pending = Some(Pending {
        receiver,
        canceled: false,
    });
    host.preview.active = true;
    sender.send(Err("预览剧本读取失败".to_owned()))?;
    assert_eq!(host.finish_pending(), Some(Page::Workshop));
    assert_eq!(host.error.as_deref(), Some("预览剧本读取失败"));
    assert!(!host.preview.active);
    Ok(())
}

#[test]
fn reopening_reads_updates_and_retains_last_usable_scenario_on_error() -> Result<(), Box<dyn Error>>
{
    let sandbox = Scratch::new("historia-reload")?;
    let root = sandbox.path().join("tea-at-the-ferry");
    fs::create_dir_all(root.join("locales"))?;
    let source = Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../scenarios/tea-at-the-ferry"
    ));
    for file in [
        "scenario.toml",
        "world.toml",
        "main.luau",
        "locales/zh-Hans.toml",
        "locales/en.toml",
    ] {
        fs::copy(source.join(file), root.join(file))?;
    }

    let mut host = Host::new(
        LocalScenarios::new(Some(sandbox.0.clone())),
        "zh-Hans".to_owned(),
        false,
    );
    assert_eq!(
        host.publish(scan_catalog(&host.source, false, &[], host.ui_locale()))?,
        Page::Menu
    );
    let mut next = NextState::default();
    open_and_wait(&mut host, &mut next, &root)?;
    assert_eq!(host.view(Page::InSession).title, "渡口茶棚");
    host.handle(&Action::Exit, Page::InSession, &mut next);

    let locale = root.join("locales/zh-Hans.toml");
    let updated = fs::read_to_string(&locale)?.replace("渡口茶棚", "河边茶棚");
    fs::write(locale, updated)?;
    open_and_wait(&mut host, &mut next, &root)?;
    assert_eq!(host.view(Page::InSession).title, "河边茶棚");
    host.handle(&Action::Exit, Page::InSession, &mut next);

    fs::write(root.join("main.luau"), "local =")?;
    open_and_wait(&mut host, &mut next, &root)?;
    assert_eq!(host.view(Page::InSession).title, "河边茶棚");
    assert!(
        host.error
            .as_deref()
            .is_some_and(|error| error.contains("main.luau"))
    );
    let manifest = root.join("scenario.toml");
    let updated = fs::read_to_string(&manifest)?.replace("0.1.0", "0.2.0");
    fs::write(manifest, updated)?;
    assert!(
        load_selected(
            &root,
            Some((&Id::new("tea-at-the-ferry")?, "0.1.0")),
            UiLocale::SimplifiedChinese,
        )
        .is_err_and(|error| error.contains("剧本身份已变更"))
    );
    Ok(())
}

#[test]
fn refresh_retains_only_previous_packages_still_available_without_a_conflict()
-> Result<(), Box<dyn Error>> {
    let root = PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../scenarios/tea-at-the-ferry"
    ));
    let scenario = Arc::new(load(&root)?);
    let identity = (scenario.id.clone(), scenario.version.clone());
    let mut host = Host::new(LocalScenarios::new(None), "en".to_owned(), false);
    for (retained, conflicts, expected) in [
        (BTreeSet::from([root.clone()]), BTreeSet::new(), 1),
        (BTreeSet::new(), BTreeSet::new(), 0),
        (
            BTreeSet::from([root.clone()]),
            BTreeSet::from([identity.clone()]),
            0,
        ),
    ] {
        host.catalog.entries = vec![Entry {
            summary: ScenarioSummary {
                root: root.clone(),
                id: identity.0.clone(),
                version: identity.1.clone(),
                title_key: scenario.title_key.clone(),
                default_locale: scenario.default_locale.clone(),
                titles: BTreeMap::new(),
                title_diagnostics: Vec::new(),
            },
            verified: Some(scenario.clone()),
        }];
        let loaded = Loaded::Catalog {
            entries: vec![],
            diagnostics: vec!["目录无法读取".to_owned()],
            refreshed: true,
            conflicts,
            retained,
        };
        assert_eq!(host.publish(loaded)?, Page::Menu);
        assert_eq!(host.catalog.entries.len(), expected);
    }
    Ok(())
}

fn open_and_wait(
    host: &mut Host,
    next: &mut NextState<Page>,
    root: &Path,
) -> Result<(), Box<dyn Error>> {
    let root = root.canonicalize()?;
    host.open(root, next)?;
    let pending = host.pending.take().ok_or("未启动加载")?;
    let result = pending.receiver.recv_timeout(Duration::from_secs(10))??;
    assert_eq!(host.publish(result)?, Page::InSession);
    Ok(())
}

#[test]
fn clock_stops_on_choice_and_language_reprojects_the_same_snapshot() -> Result<(), Box<dyn Error>> {
    let catalog = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenarios"));
    let mut host = Host::new(
        LocalScenarios::new(Some(catalog.clone())),
        "zh-Hans".to_owned(),
        false,
    );
    let mut next = NextState::default();
    open_and_wait(&mut host, &mut next, &catalog.join("tea-at-the-ferry"))?;
    let revision = host.revision();
    host.advance_clock(Duration::from_secs(6));
    assert_eq!(host.revision(), revision);
    assert_eq!(
        host.active
            .as_ref()
            .ok_or("没有会话")?
            .session
            .snapshot()
            .minute,
        Minute(1)
    );
    host.handle(&Action::TogglePause, Page::InSession, &mut next);
    host.advance_clock(Duration::from_secs(60));
    assert_eq!(
        host.active
            .as_ref()
            .ok_or("没有会话")?
            .session
            .snapshot()
            .minute,
        Minute(1)
    );
    host.handle(&Action::Rate(120), Page::InSession, &mut next);
    host.handle(&Action::TogglePause, Page::InSession, &mut next);
    host.advance_clock(Duration::from_secs(6));
    let before = host
        .active
        .as_ref()
        .ok_or("没有会话")?
        .session
        .snapshot()
        .clone();
    assert_eq!(before.minute, Minute(5));
    assert!(matches!(before.phase, Phase::AwaitingChoice { .. }));
    host.handle(&Action::Advance(Minute(5)), Page::InSession, &mut next);
    assert!(host.error.is_none());
    host.handle(&Action::Language("en"), Page::InSession, &mut next);
    let view = host.view(Page::InSession);
    assert_eq!(view.title, "Tea at the Ferry");
    assert!(
        view.lines
            .iter()
            .any(|line| line.contains("fog has settled"))
    );
    assert!(
        view.actions
            .iter()
            .any(|(label, _)| label == "Wait at the tea stall")
    );
    assert_eq!(
        host.active.as_ref().ok_or("没有会话")?.session.snapshot(),
        &before
    );
    Ok(())
}

#[test]
fn workshop_trace_reports_a_rolled_back_intent() -> Result<(), Box<dyn Error>> {
    let path = PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/luau/fixtures/positive/packages/rollback"
    ));
    let mut host = Host::new(LocalScenarios::new(None), "en".to_owned(), false);
    let mut next = NextState::default();
    host.preview_prepared(Arc::new(load(&path)?), &mut next)?;
    host.handle(
        &Action::AdvanceTo("4".to_owned()),
        Page::InSession,
        &mut next,
    );
    assert!(
        host.preview
            .trace
            .iter()
            .any(|line| line.contains("arrive ← – · Rolled back"))
    );
    assert!(
        host.preview
            .trace
            .iter()
            .any(|line| line.contains("undeclared"))
    );
    let snapshot = host.active.as_ref().ok_or("没有会话")?.session.snapshot();
    assert_eq!(snapshot.minute, Minute(0));
    assert!(snapshot.timeline.is_empty());
    Ok(())
}

#[test]
fn host_saves_and_restores_a_pending_choice_from_a_slot() -> Result<(), Box<dyn Error>> {
    let catalog = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenarios"));
    let sandbox = Scratch::new("historia-host-save")?;
    let storage = Storage::new(sandbox.0.clone());
    let empty = sandbox.0.join("empty catalog");
    fs::create_dir(&empty)?;
    let source = LocalScenarios::new(Some(empty));
    let mut host = Host::new(source.clone(), "en".to_owned(), false);
    host.save.storage = Some(storage.clone());
    let mut next = NextState::default();
    open_and_wait(&mut host, &mut next, &catalog.join("town-letter"))?;
    host.handle(&Action::Advance(Minute(480)), Page::InSession, &mut next);
    let before = host.active.as_ref().ok_or("没有会话")?.session.checkpoint();
    host.handle(&Action::InspectSave(Slot::Two), Page::InSession, &mut next);
    wait_for_host(&mut host, Page::InSession)?;
    assert!(host.save.confirmation.is_some());
    host.handle(&Action::ConfirmSave, Page::InSession, &mut next);
    wait_for_host(&mut host, Page::InSession)?;
    assert!(host.save.notice.is_some());
    let mut reopened = Host::new(source, "zh-Hant".to_owned(), false);
    reopened.save.storage = Some(storage);
    reopened.handle(&Action::LoadSlot(Slot::Two), Page::Menu, &mut next);
    wait_for_host(&mut reopened, Page::InSession)?;
    let session = &reopened.active.as_ref().ok_or("没有恢复的会话")?.session;
    assert_eq!(session.checkpoint(), before);
    assert!(reopened.clock.paused());
    assert_eq!(reopened.view(Page::InSession).title, "小鎮來信");
    Ok(())
}

fn wait_for_host(host: &mut Host, expected: Page) -> Result<(), Box<dyn Error>> {
    let pending = host.pending.take().ok_or("未启动后台操作")?;
    assert_eq!(
        host.publish(pending.receiver.recv_timeout(Duration::from_secs(10))??)?,
        expected
    );
    Ok(())
}

fn copy_bundled_scenario(name: &str, destination: &Path) -> Result<(), Box<dyn Error>> {
    let source = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenarios")).join(name);
    fs::create_dir_all(destination.join("locales"))?;
    for entry in fs::read_dir(&source)? {
        let entry = entry?;
        let target = destination.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            fs::create_dir_all(&target)?;
            for nested in fs::read_dir(entry.path())? {
                let nested = nested?;
                fs::copy(nested.path(), target.join(nested.file_name()))?;
            }
        } else {
            fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

#[test]
fn restore_slot_reports_localized_error_for_empty_slot() -> Result<(), Box<dyn Error>> {
    let sandbox = Scratch::new("historia-empty-slot")?;
    let storage = Storage::new(sandbox.0.clone());
    let empty_catalog = sandbox.0.join("catalog");
    fs::create_dir(&empty_catalog)?;
    let source = LocalScenarios::new(Some(empty_catalog));

    for (language, expected_fragment) in [
        ("zh-Hans", "槽位 1 没有存档"),
        ("en", "Slot 1 has no save."),
    ] {
        let mut host = Host::new(source.clone(), language.to_owned(), false);
        host.save.storage = Some(storage.clone());
        let mut next = NextState::default();
        host.handle(&Action::LoadSlot(Slot::One), Page::Menu, &mut next);
        let pending = host.pending.take().ok_or("未启动读档任务")?;
        let error = pending
            .receiver
            .recv_timeout(Duration::from_secs(10))?
            .err()
            .ok_or("空槽位读取应当失败")?;
        assert!(
            error.contains(expected_fragment),
            "语言 {language} 返回的错误应包含 {expected_fragment:?}，实际为 {error:?}"
        );
    }
    Ok(())
}

#[test]
fn workshop_preview_rejects_saving_to_slot() -> Result<(), Box<dyn Error>> {
    let root = PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../scenarios/tea-at-the-ferry"
    ));
    let sandbox = Scratch::new("historia-preview-no-save")?;
    let mut host = Host::new(LocalScenarios::new(None), "zh-Hans".to_owned(), false);
    host.save.storage = Some(Storage::new(sandbox.0.clone()));
    let mut next = NextState::default();
    host.preview_prepared(Arc::new(load(&root)?), &mut next)?;

    host.handle(&Action::InspectSave(Slot::One), Page::InSession, &mut next);
    assert!(host.pending.is_none());
    assert_eq!(host.error.as_deref(), Some("当前无法保存会话"));
    Ok(())
}

#[test]
fn restore_slot_rejects_missing_scenario_and_filters_relative_source_hint()
-> Result<(), Box<dyn Error>> {
    use crate::storage::{SaveIdentity, SaveRequest};

    let sandbox = Scratch::new("historia-missing-scenario")?;
    let storage = Storage::new(sandbox.0.clone());
    let empty_catalog = sandbox.0.join("empty");
    fs::create_dir(&empty_catalog)?;
    let source = LocalScenarios::new(Some(empty_catalog));

    let bundled = PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../scenarios/tea-at-the-ferry"
    ));
    let scenario = load(&bundled)?;
    let session = scenario.new_session(0)?;
    storage.save(SaveRequest {
        slot: Slot::One,
        expected_revision: None,
        session_id: SessionId::new()?,
        identity: SaveIdentity {
            id: scenario.id.clone(),
            version: scenario.version.clone(),
            digest: scenario.content_digest().to_owned(),
        },
        checkpoint: session.checkpoint(),
        // 相对路径的 source_hint 必须被过滤，不能绕过目录发现直接加载。
        source_hint: Some(PathBuf::from("scenarios/tea-at-the-ferry")),
    })?;

    let mut host = Host::new(source, "zh-Hans".to_owned(), false);
    host.save.storage = Some(storage);
    let mut next = NextState::default();
    host.handle(&Action::LoadSlot(Slot::One), Page::Menu, &mut next);
    let pending = host.pending.take().ok_or("未启动读档任务")?;
    let error = pending
        .receiver
        .recv_timeout(Duration::from_secs(10))?
        .err()
        .ok_or("缺少剧本且仅有相对 source_hint 时应当失败")?;
    assert!(
        error.contains("缺少存档所需的剧本"),
        "预期返回缺少剧本错误，实际为 {error:?}"
    );
    Ok(())
}

#[test]
fn restore_slot_rejects_scenario_when_content_digest_differs() -> Result<(), Box<dyn Error>> {
    let sandbox = Scratch::new("historia-digest-mismatch")?;
    let storage = Storage::new(sandbox.0.clone());
    let catalog = sandbox.0.join("catalog");
    let copied = catalog.join("tea-at-the-ferry");
    copy_bundled_scenario("tea-at-the-ferry", &copied)?;
    let source = LocalScenarios::new(Some(catalog));

    let mut host = Host::new(source.clone(), "zh-Hans".to_owned(), false);
    host.save.storage = Some(storage.clone());
    let mut next = NextState::default();
    open_and_wait(&mut host, &mut next, &copied)?;
    host.handle(&Action::InspectSave(Slot::One), Page::InSession, &mut next);
    wait_for_host(&mut host, Page::InSession)?;
    host.handle(&Action::ConfirmSave, Page::InSession, &mut next);
    wait_for_host(&mut host, Page::InSession)?;

    // 修改剧本正文使内容摘要发生变化。
    let locale = copied.join("locales/zh-Hans.toml");
    let modified = fs::read_to_string(&locale)?.replace("渡口茶棚", "变更后的茶棚");
    fs::write(locale, modified)?;

    let mut reopened = Host::new(source, "zh-Hans".to_owned(), false);
    reopened.save.storage = Some(storage);
    reopened.handle(&Action::LoadSlot(Slot::One), Page::Menu, &mut next);
    let pending = reopened.pending.take().ok_or("未启动读档任务")?;
    let error = pending
        .receiver
        .recv_timeout(Duration::from_secs(10))?
        .err()
        .ok_or("剧本摘要变更后读档应当失败")?;
    assert!(
        error.contains("内容不匹配"),
        "预期返回摘要不匹配错误，实际为 {error:?}"
    );
    Ok(())
}

#[test]
fn editor_updates_hands_off_preview_console_and_rescan_across_pages() -> Result<(), Box<dyn Error>>
{
    let root = PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../scenarios/tea-at-the-ferry"
    ));
    let scenario = Arc::new(load(&root)?);

    let mut app = App::new();
    let mut feedback = WorkshopFeedback::default();
    feedback.set_console_open(true);
    app.init_resource::<WorkshopOpenRequest>()
        .insert_resource(WorkshopCommand {
            prepared_preview: Some(scenario),
            rescan: false,
        })
        .init_resource::<PreviewStatus>()
        .insert_resource(feedback)
        .insert_resource(State::new(Page::Workshop))
        .insert_resource(NextState::<Page>::Unchanged)
        .insert_non_send(Host::new(
            LocalScenarios::new(None),
            "zh-Hans".to_owned(),
            false,
        ))
        .add_systems(Update, editor_updates);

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
        NextState::Pending(Page::InSession)
    ));
    let status = app.world().resource::<PreviewStatus>();
    assert!(status.active);
    assert!(
        status
            .trace_lines
            .first()
            .is_some_and(|line| line.starts_with("#1 · seed ")),
        "试玩启动后应同步初始轨迹行，实际为 {:?}",
        status.trace_lines
    );
    assert!(app.world().non_send::<Host>().preview.console_open);

    // 2. 试玩态在会话中关闭控制台，editor_updates 将状态回写到 WorkshopFeedback。
    app.insert_resource(State::new(Page::InSession));
    app.insert_resource(NextState::<Page>::Unchanged);
    {
        let mut next = NextState::default();
        app.world_mut().non_send_mut::<Host>().handle(
            &Action::ToggleConsole,
            Page::InSession,
            &mut next,
        );
    }
    app.update();
    assert!(!app.world().resource::<WorkshopFeedback>().console_open());

    // 3. 回到菜单页并收到 rescan 命令时，触发后台目录重扫并切入加载页。
    app.insert_resource(State::new(Page::Menu));
    app.insert_resource(NextState::<Page>::Unchanged);
    app.world_mut().resource_mut::<WorkshopCommand>().rescan = true;
    app.update();
    assert!(!app.world().resource::<WorkshopCommand>().rescan);
    assert!(matches!(
        *app.world().resource::<NextState<Page>>(),
        NextState::Pending(Page::Loading)
    ));
    assert!(app.world().non_send::<Host>().pending.is_some());
    Ok(())
}
