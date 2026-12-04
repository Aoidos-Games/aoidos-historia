use std::collections::BTreeMap;
use std::error::Error;
use std::fs;
use std::path::Path;
use std::time::Duration;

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
        host.trace
            .iter()
            .any(|line| line.contains("conversation ← arrival"))
    );
    let view = host.view(Page::InSession);
    assert_eq!(view.title, "渡口茶棚");
    assert!(view.actions.iter().any(|(label, _)| label == "回到工坊"));
    host.handle(&Action::Exit, Page::InSession, &mut state);
    assert!(matches!(state, NextState::Pending(Page::Workshop)));
    assert!(host.active.is_none());
    assert!(!host.previewing);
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
        assert_eq!(host.publish(scan_catalog(&source, false, &[]))?, Page::Menu);
        assert_eq!(host.entries.len(), 4);
        assert!(host.entries.iter().all(|entry| entry.verified.is_none()));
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
    assert_eq!(host.publish(scan_catalog(&source, false, &[]))?, Page::Menu);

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
        assert_eq!(host.publish(scan_catalog(&source, false, &[]))?, Page::Menu);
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
    host.previewing = true;
    sender.send(Err("预览剧本读取失败".to_owned()))?;
    assert_eq!(host.finish_pending(), Some(Page::Workshop));
    assert_eq!(host.error.as_deref(), Some("预览剧本读取失败"));
    assert!(!host.previewing);
    Ok(())
}

#[test]
fn reopening_reads_updates_and_retains_last_usable_scenario_on_error() -> Result<(), Box<dyn Error>>
{
    let sandbox = std::env::temp_dir().join(format!("historia reload {}", std::process::id()));
    fs::create_dir(&sandbox)?;
    let sandbox = TemporaryPackage(sandbox);
    let root = sandbox.0.join("tea-at-the-ferry");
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
        host.publish(scan_catalog(&host.source, false, &[]))?,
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
        load_selected(&root, Some((&Id::new("tea-at-the-ferry")?, "0.1.0")))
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
        host.entries = vec![Entry {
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
        assert_eq!(host.entries.len(), expected);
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
        host.trace
            .iter()
            .any(|line| line.contains("arrive ← – · Rolled back"))
    );
    assert!(host.trace.iter().any(|line| line.contains("undeclared")));
    let snapshot = host.active.as_ref().ok_or("没有会话")?.session.snapshot();
    assert_eq!(snapshot.minute, Minute(0));
    assert!(snapshot.timeline.is_empty());
    Ok(())
}

#[test]
fn host_saves_and_restores_a_pending_choice_from_a_slot() -> Result<(), Box<dyn Error>> {
    let catalog = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenarios"));
    let sandbox = std::env::temp_dir().join(format!("historia host save {}", std::process::id()));
    fs::create_dir(&sandbox)?;
    let sandbox = TemporaryPackage(sandbox);
    let storage = Storage::new(sandbox.0.clone());
    let empty = sandbox.0.join("empty catalog");
    fs::create_dir(&empty)?;
    let source = LocalScenarios::new(Some(empty));
    let mut host = Host::new(source.clone(), "en".to_owned(), false);
    host.storage = Some(storage.clone());
    let mut next = NextState::default();
    open_and_wait(&mut host, &mut next, &catalog.join("town-letter"))?;
    host.handle(&Action::Advance(Minute(480)), Page::InSession, &mut next);
    let before = host.active.as_ref().ok_or("没有会话")?.session.checkpoint();
    host.handle(&Action::InspectSave(Slot::Two), Page::InSession, &mut next);
    wait_for_host(&mut host, Page::InSession)?;
    assert!(host.confirmation.is_some());
    host.handle(&Action::ConfirmSave, Page::InSession, &mut next);
    wait_for_host(&mut host, Page::InSession)?;
    assert!(host.notice.is_some());
    let mut reopened = Host::new(source, "zh-Hant".to_owned(), false);
    reopened.storage = Some(storage);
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

struct TemporaryPackage(PathBuf);

impl Drop for TemporaryPackage {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
