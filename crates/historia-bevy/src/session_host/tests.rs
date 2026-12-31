use std::collections::BTreeMap;
use std::error::Error;
use std::fs;
use std::path::Path;
use std::time::Duration;

use historia_core::Phase;
use historia_luau::load;

use yuki_platform::staging::Staging;

use super::*;

mod recovery;
mod worker_flow;

#[test]
fn package_version_errors_localize_legacy_migration_guidance() {
    let guide = concat!(
        "https://github.com/Aoidos-Games/aoidos-historia/blob/main/",
        "ai-docs/architecture/scenarios/package-format.md#旧包迁移"
    );
    let path = std::path::PathBuf::from("scenario-package");
    let locales = [
        (UiLocale::SimplifiedChinese, "将剧本包迁移到"),
        (UiLocale::TraditionalChinese, "將劇本包遷移至"),
        (UiLocale::English, "migrate this package to"),
    ];

    for (found, supported) in [(1, 2), (1, 3), (2, 3)] {
        let error = PackageError::Version {
            path: path.clone(),
            field: "schema_version",
            found,
            supported,
        };
        for (locale, target_version_prefix) in locales {
            let message = locale.package_error(&error);
            assert!(
                message.contains(&format!(
                    "{target_version_prefix} schema_version = {supported}"
                )),
                "{message}"
            );
            assert!(message.contains(guide), "{message}");
            assert!(message.contains(&format!("schema_version {found} ({supported})")));
            assert!(message.contains("scenario-package"));
        }
    }

    for (field, found, supported) in [
        ("schema_version", 3, 2),
        ("api_version", 0, 4),
        ("api_version", 5, 4),
    ] {
        let error = PackageError::Version {
            path: path.clone(),
            field,
            found,
            supported,
        };
        for (locale, _) in locales {
            let message = locale.package_error(&error);
            assert!(!message.contains(guide), "{message}");
            assert!(message.contains(&format!("{field} {found} ({supported})")));
            assert!(message.contains("scenario-package"));
        }
    }
}

#[test]
fn cancellation_keeps_the_worker_slot_and_discards_its_result() -> Result<(), Box<dyn Error>> {
    let mut host = Host::new(LocalScenarios::new(None), "en".to_owned(), false);
    let (sender, receiver) = mpsc::sync_channel(1);
    host.pending = Some(Pending {
        receiver,
        canceled: false,
    });
    assert_eq!(
        host.handle(&Action::Cancel, Page::Loading),
        Some(Page::Menu)
    );

    let retry = host.start(|| Err("不应并行执行".to_owned()));
    assert_eq!(retry, Err(host.ui_locale().busy_loading_error()));
    assert!(host.finish_pending().is_none());
    sender.send(Err("已取消读取的诊断".to_owned()))?;
    assert!(host.finish_pending().is_none());
    assert!(host.pending.is_none());
    assert!(host.error.is_none());
    Ok(())
}

#[cfg(feature = "workshop")]
#[test]
fn workshop_preview_uses_the_runtime_and_returns_to_the_draft() -> Result<(), Box<dyn Error>> {
    let root = PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../scenarios/verification"
    ));
    let mut host = Host::new(LocalScenarios::new(None), "zh-Hans".to_owned(), false);
    assert_eq!(
        host.preview_prepared(Arc::new(load(&root)?), false)?,
        Page::Loading
    );
    wait_for_host(&mut host, Page::InSession)?;
    host.handle(&Action::Advance(Minute(5)), Page::InSession);
    host.wait_for_simulation()?;
    assert!(
        host.take_preview_trace_update()
            .unwrap_or_default()
            .iter()
            .any(|line| line.contains("conversation ← arrival"))
    );
    let view = host.view(Page::InSession);
    assert_eq!(view.title, "渡口茶棚");
    assert!(view.actions.iter().any(|(label, _)| label == "回到工坊"));
    assert_eq!(
        host.handle(&Action::Exit, Page::InSession),
        Some(Page::Workshop)
    );
    assert!(host.active.is_none());
    assert!(!host.preview.active);
    Ok(())
}

#[test]
fn startup_scan_shows_bundled_titles_without_loading_lua() -> Result<(), Box<dyn Error>> {
    let catalog = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenarios"));
    for (language, titles) in [
        ("zh-Hans", ["渡口茶棚", "小镇来信", "土伦，1793"]),
        (
            "en",
            [
                "Tea at the Ferry",
                "A Letter Across the River",
                "Toulon, 1793",
            ],
        ),
    ] {
        let source = LocalScenarios::new(Some(catalog.clone()));
        let mut host = Host::new(source.clone(), language.to_owned(), false);
        assert_eq!(host.begin(None, None), Some(Page::Loading));
        wait_for_host(&mut host, Page::Menu)?;
        for required_id in ["verification", "napoleon"] {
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
        // 显式目录不算官方包，编辑按钮的 copy 为 false；这里只核对场景身份。
        #[cfg(feature = "workshop")]
        assert!(
            view.actions.iter().any(|(_, action)| matches!(
                action,
                Action::Edit {
                    scene: Some(scene),
                    ..
                } if scene.as_str() == "letter"
            )),
            "{language} 菜单编辑小镇来信时应携带场景 letter"
        );
        open_and_wait(&mut host, &catalog.join("verification"), "ferry")?;
        assert_eq!(
            host.handle(&Action::Exit, Page::InSession),
            Some(Page::Menu)
        );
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
        host.publish(scan_catalog(&source, false, &[], None))?,
        Page::Menu
    );

    let menu = host.view(Page::Menu);
    assert_eq!(menu.title, "往事錄");
    assert!(menu.lines.iter().any(|line| line == "選擇官方劇本或模組。"));
    assert_eq!(
        menu.actions.iter().any(|(label, _)| label == "模組工坊"),
        cfg!(feature = "workshop")
    );
    assert!(
        menu.actions
            .iter()
            .any(|(label, _)| label.contains("土倫，1793"))
    );
    assert!(
        menu.actions
            .iter()
            .any(|(label, _)| label.contains("渡口茶棚"))
    );

    let loading = host.view(Page::Loading);
    assert_eq!(loading.lines, ["正在載入內容…"]);

    open_and_wait(&mut host, &catalog.join("verification"), "ferry")?;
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
            host.publish(scan_catalog(&source, false, &[], None))?,
            Page::Menu
        );
        let menu = host.view(Page::Menu);
        assert_eq!(menu.title, "Aoidos Historia");
        assert!(
            menu.lines
                .iter()
                .any(|line| line == "Choose an official scenario or a mod.")
        );
        assert_eq!(
            menu.actions
                .iter()
                .any(|(label, _)| label == "Mod workshop"),
            cfg!(feature = "workshop")
        );
        assert_eq!(
            menu.actions
                .iter()
                .any(|(label, _)| label.starts_with("Edit mod")),
            cfg!(feature = "workshop")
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
fn reopening_reads_updates_and_retains_last_usable_scenario_on_error() -> Result<(), Box<dyn Error>>
{
    let sandbox = Staging::create(&std::env::temp_dir(), "historia-reload")?;
    let root = sandbox.path().join("verification");
    copy_bundled_scenario("verification", &root)?;

    let mut host = Host::new(
        LocalScenarios::new(Some(sandbox.path().to_path_buf())),
        "zh-Hans".to_owned(),
        false,
    );
    assert_eq!(
        host.publish(scan_catalog(&host.source, false, &[], None))?,
        Page::Menu
    );
    open_and_wait(&mut host, &root, "ferry")?;
    assert_eq!(host.view(Page::InSession).title, "渡口茶棚");
    host.handle(&Action::Exit, Page::InSession);

    let locale = root.join("scenes/ferry/locales/zh-Hans.toml");
    let updated = fs::read_to_string(&locale)?.replace("渡口茶棚", "河边茶棚");
    fs::write(locale, updated)?;
    open_and_wait(&mut host, &root, "ferry")?;
    assert_eq!(host.view(Page::InSession).title, "河边茶棚");
    host.handle(&Action::Exit, Page::InSession);

    fs::write(root.join("scenes/ferry/main.luau"), "local =")?;
    open_and_wait(&mut host, &root, "ferry")?;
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
            Some(&Id::new("ferry")?),
            Some((&Id::new("verification")?, "0.1.0")),
        )
        .is_err_and(|error| matches!(error, CatalogDiagnostic::IdentityChanged(_)))
    );
    Ok(())
}

#[test]
fn refresh_retains_only_previous_packages_still_available_without_a_conflict()
-> Result<(), Box<dyn Error>> {
    let root = PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../scenarios/verification"
    ));
    let scenario = Arc::new(load(&root)?);
    let identity = (
        scenario.id.clone(),
        scenario.version.clone(),
        scenario.scene_id.clone(),
    );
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
                scene_id: identity.2.clone(),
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
            slots: vec![],
            diagnostics: vec![CatalogDiagnostic::Package(Box::new(
                PackageError::Invalid {
                    path: root.clone(),
                    detail: "目录无法读取".to_owned(),
                },
            ))],
            refreshed: true,
            conflicts,
            retained,
        };
        assert_eq!(host.publish(loaded)?, Page::Menu);
        assert_eq!(host.catalog.entries.len(), expected);
    }
    Ok(())
}

fn open_and_wait(host: &mut Host, root: &Path, scene: &str) -> Result<(), Box<dyn Error>> {
    let action = Action::Open {
        root: root.canonicalize()?,
        scene: Some(Id::new(scene)?),
    };
    assert_eq!(host.handle(&action, Page::Menu), Some(Page::Loading));
    wait_for_host(host, Page::InSession)
}

#[test]
fn advancing_to_a_story_point_processes_hidden_anchor_boundaries() -> Result<(), Box<dyn Error>> {
    let catalog = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenarios"));
    let mut host = Host::new(
        LocalScenarios::new(Some(catalog.clone())),
        "zh-Hans".to_owned(),
        false,
    );
    open_and_wait(&mut host, &catalog.join("napoleon"), "toulon")?;
    for (locale, text) in [
        ("zh-Hans", "推进到下一时间节点"),
        ("zh-Hant", "推進到下一時間節點"),
        ("en", "Advance to next story point"),
    ] {
        host.handle(&Action::Language(locale), Page::InSession);
        assert!(
            host.view(Page::InSession)
                .actions
                .iter()
                .any(|(label, action)| {
                    label == text && matches!(action, Action::Advance(Minute(0)))
                })
        );
    }
    let initial = host.test_checkpoint()?;
    host.handle(&Action::Advance(Minute(480)), Page::InSession);
    host.wait_for_simulation()?;
    assert_eq!(
        host.test_checkpoint()?,
        initial,
        "桌面应忽略与当前排程不符的推进操作"
    );
    host.handle(&Action::Advance(Minute(0)), Page::InSession);
    host.wait_for_simulation()?;
    assert_eq!(host.visible_minute(), Some(Minute(480)));
    let view = host.view(Page::InSession);
    let Some((_, choose)) = view.actions.iter().find(
        |(_, action)| matches!(action, Action::Choose(_, option) if option.as_str() == "wait-with-convoy"),
    ) else {
        return Err("推进应在委任的到场选择处停止".into());
    };
    host.handle(choose, Page::InSession);
    host.wait_for_simulation()?;
    assert!(
        host.view(Page::InSession)
            .actions
            .iter()
            .any(|(_, action)| matches!(action, Action::Advance(Minute(4320))))
    );
    host.handle(&Action::Advance(Minute(4320)), Page::InSession);
    host.wait_for_simulation()?;
    let checkpoint = host.test_checkpoint()?;
    let snapshot = &checkpoint.snapshot;
    assert_eq!(snapshot.minute, Minute(4320));
    assert!(snapshot.timeline.iter().any(|moment| {
        moment.key == "event.appointment_missed" && moment.minute == Minute(4320)
    }));
    assert_eq!(snapshot.phase, Phase::Running);
    host.handle(&Action::Advance(Minute(99360)), Page::InSession);
    host.wait_for_simulation()?;
    let checkpoint = host.test_checkpoint()?;
    let snapshot = &checkpoint.snapshot;
    assert_eq!(snapshot.minute, Minute(99360));
    assert!(
        snapshot.timeline.iter().any(|moment| {
            moment.key == "event.council_delegated" && moment.minute == Minute(99360)
        }),
        "应在下一时间节点单独结算军议接替"
    );
    assert!(host.error.is_none());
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
    open_and_wait(&mut host, &catalog.join("verification"), "ferry")?;
    let revision = host.revision();
    host.advance_clock(Duration::from_secs(6));
    host.wait_for_simulation()?;
    assert_eq!(host.revision(), revision);
    assert_eq!(host.test_checkpoint()?.snapshot.minute, Minute(1));
    host.handle(&Action::TogglePause, Page::InSession);
    host.advance_clock(Duration::from_secs(60));
    host.wait_for_simulation()?;
    assert_eq!(host.test_checkpoint()?.snapshot.minute, Minute(1));
    host.handle(&Action::Rate(120), Page::InSession);
    host.handle(&Action::TogglePause, Page::InSession);
    host.advance_clock(Duration::from_secs(6));
    host.wait_for_simulation()?;
    let before = host.test_checkpoint()?.snapshot;
    assert_eq!(before.minute, Minute(5));
    assert!(matches!(before.phase, Phase::AwaitingChoice { .. }));
    host.handle(&Action::Advance(Minute(5)), Page::InSession);
    host.wait_for_simulation()?;
    assert!(host.error.is_none());
    host.handle(&Action::Language("en"), Page::InSession);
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
    assert_eq!(host.test_checkpoint()?.snapshot, before);
    Ok(())
}

#[cfg(feature = "workshop")]
#[test]
fn workshop_trace_reports_a_rolled_back_intent() -> Result<(), Box<dyn Error>> {
    let path = PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/luau/fixtures/positive/packages/rollback"
    ));
    let mut host = Host::new(LocalScenarios::new(None), "en".to_owned(), false);
    assert_eq!(
        host.preview_prepared(Arc::new(load(&path)?), false)?,
        Page::Loading
    );
    wait_for_host(&mut host, Page::InSession)?;
    host.handle(&Action::AdvanceTo("4".to_owned()), Page::InSession);
    host.wait_for_simulation()?;
    let trace = host.take_preview_trace_update().ok_or("缺少试玩轨迹")?;
    assert!(
        trace
            .iter()
            .any(|line| line.contains("arrive ← – · Rolled back"))
    );
    assert!(trace.iter().any(|line| line.contains("undeclared")));
    host.handle(&Action::Language("zh-Hant"), Page::InSession);
    let trace = host
        .take_preview_trace_update()
        .ok_or("切換語言後缺少試玩軌跡")?;
    assert!(
        trace
            .first()
            .is_some_and(|line| line.starts_with("#1 · 種子 "))
    );
    assert!(trace.iter().any(|line| line.contains("arrive ← – · 回復")));
    assert!(trace.iter().any(|line| line.contains("undeclared")));
    let checkpoint = host.test_checkpoint()?;
    let snapshot = &checkpoint.snapshot;
    assert_eq!(snapshot.minute, Minute(0));
    assert!(snapshot.timeline.is_empty());
    Ok(())
}

#[test]
fn host_saves_and_restores_a_pending_choice_from_a_slot() -> Result<(), Box<dyn Error>> {
    let catalog = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenarios"));
    let sandbox = Staging::create(&std::env::temp_dir(), "historia-host-save")?;
    let storage = Storage::new(sandbox.path().to_path_buf());
    let empty = sandbox.path().join("empty catalog");
    fs::create_dir(&empty)?;
    let source = LocalScenarios::new(Some(empty));
    let mut host = Host::new(source.clone(), "en".to_owned(), false);
    host.save.storage = Some(storage.clone());
    open_and_wait(&mut host, &catalog.join("verification"), "letter")?;
    host.handle(&Action::Advance(Minute(480)), Page::InSession);
    host.wait_for_simulation()?;
    let before = host.test_checkpoint()?;
    host.handle(&Action::InspectSave(Slot::Two), Page::InSession);
    wait_for_host(&mut host, Page::InSession)?;
    assert!(host.save.confirmation.is_some());
    host.handle(&Action::ConfirmSave, Page::InSession);
    wait_for_host(&mut host, Page::InSession)?;
    assert!(host.save.notice.is_some());
    let mut reopened = Host::new(source, "zh-Hant".to_owned(), false);
    reopened.save.storage = Some(storage);
    assert_eq!(
        reopened.handle(&Action::LoadSlot(Slot::Two), Page::Menu),
        Some(Page::Loading)
    );
    wait_for_host(&mut reopened, Page::InSession)?;
    assert_eq!(reopened.test_checkpoint()?, before);
    assert!(reopened.clock.paused());
    assert_eq!(reopened.view(Page::InSession).title, "小鎮來信");
    Ok(())
}

pub(super) fn wait_for_host(host: &mut Host, expected: Page) -> Result<(), Box<dyn Error>> {
    let pending = host.pending.take().ok_or("未启动后台操作")?;
    assert_eq!(
        host.publish(pending.receiver.recv_timeout(Duration::from_secs(10))??)?,
        expected
    );
    Ok(())
}

fn copy_bundled_scenario(name: &str, destination: &Path) -> Result<(), Box<dyn Error>> {
    let source = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenarios")).join(name);
    copy_dir(&source, destination)
}

fn copy_dir(source: &Path, destination: &Path) -> Result<(), Box<dyn Error>> {
    fs::create_dir_all(destination)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let target = destination.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

#[test]
fn restore_slot_reports_localized_error_for_empty_slot() -> Result<(), Box<dyn Error>> {
    let sandbox = Staging::create(&std::env::temp_dir(), "historia-empty-slot")?;
    let storage = Storage::new(sandbox.path().to_path_buf());
    let empty_catalog = sandbox.path().join("catalog");
    fs::create_dir(&empty_catalog)?;
    let source = LocalScenarios::new(Some(empty_catalog));

    for (language, expected_fragment) in [
        ("zh-Hans", "槽位 1 没有存档"),
        ("en", "Slot 1 has no save."),
    ] {
        let mut host = Host::new(source.clone(), language.to_owned(), false);
        host.save.storage = Some(storage.clone());
        host.handle(&Action::LoadSlot(Slot::One), Page::Menu);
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

#[cfg(feature = "workshop")]
#[test]
fn workshop_preview_rejects_saving_to_slot() -> Result<(), Box<dyn Error>> {
    let root = PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../scenarios/verification"
    ));
    let sandbox = Staging::create(&std::env::temp_dir(), "historia-preview-no-save")?;
    let mut host = Host::new(LocalScenarios::new(None), "zh-Hans".to_owned(), false);
    host.save.storage = Some(Storage::new(sandbox.path().to_path_buf()));
    assert_eq!(
        host.preview_prepared(Arc::new(load(&root)?), false)?,
        Page::Loading
    );
    wait_for_host(&mut host, Page::InSession)?;

    host.handle(&Action::InspectSave(Slot::One), Page::InSession);
    assert!(host.pending.is_none());
    assert_eq!(host.error.as_deref(), Some("当前无法保存会话"));
    Ok(())
}

#[test]
fn restore_slot_rejects_missing_scenario_and_filters_relative_source_hint()
-> Result<(), Box<dyn Error>> {
    use crate::storage::{SaveIdentity, SaveRequest};

    let sandbox = Staging::create(&std::env::temp_dir(), "historia-missing-scenario")?;
    let storage = Storage::new(sandbox.path().to_path_buf());
    let empty_catalog = sandbox.path().join("empty");
    fs::create_dir(&empty_catalog)?;
    let source = LocalScenarios::new(Some(empty_catalog));

    let bundled = PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../scenarios/verification"
    ));
    let scenario = load(&bundled)?;
    let session = scenario.new_session(0)?;
    storage.save(SaveRequest {
        slot: Slot::One,
        expected_revision: None,
        expected_file: None,
        session_id: SessionId::new()?,
        identity: SaveIdentity {
            id: scenario.id.clone(),
            version: scenario.version.clone(),
            scene: scenario.scene_id.clone(),
            digest: scenario.content_digest().to_owned(),
        },
        checkpoint: session.checkpoint(),
        // 相对路径的 source_hint 必须被过滤，不能绕过目录发现直接加载。
        source_hint: Some(PathBuf::from("scenarios/verification")),
    })?;

    let mut host = Host::new(source, "zh-Hans".to_owned(), false);
    host.save.storage = Some(storage);
    host.handle(&Action::LoadSlot(Slot::One), Page::Menu);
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
    let sandbox = Staging::create(&std::env::temp_dir(), "historia-digest-mismatch")?;
    let storage = Storage::new(sandbox.path().to_path_buf());
    let catalog = sandbox.path().join("catalog");
    let copied = catalog.join("verification");
    copy_bundled_scenario("verification", &copied)?;
    let source = LocalScenarios::new(Some(catalog));

    let mut host = Host::new(source.clone(), "zh-Hans".to_owned(), false);
    host.save.storage = Some(storage.clone());
    open_and_wait(&mut host, &copied, "ferry")?;
    host.handle(&Action::InspectSave(Slot::One), Page::InSession);
    wait_for_host(&mut host, Page::InSession)?;
    host.handle(&Action::ConfirmSave, Page::InSession);
    wait_for_host(&mut host, Page::InSession)?;

    // 修改剧本正文使内容摘要发生变化。
    let locale = copied.join("scenes/ferry/locales/zh-Hans.toml");
    let modified = fs::read_to_string(&locale)?.replace("渡口茶棚", "变更后的茶棚");
    fs::write(locale, modified)?;

    let mut reopened = Host::new(source, "zh-Hans".to_owned(), false);
    reopened.save.storage = Some(storage);
    reopened.handle(&Action::LoadSlot(Slot::One), Page::Menu);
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
fn restore_slot_rejects_installed_digest_mismatch_without_using_source_hint()
-> Result<(), Box<dyn Error>> {
    let sandbox = Staging::create(&std::env::temp_dir(), "historia-digest-hint")?;
    let storage = Storage::new(sandbox.path().to_path_buf());
    let catalog = sandbox.path().join("catalog");
    let installed = catalog.join("verification");
    let opened = sandbox.path().join("opened");
    copy_bundled_scenario("verification", &installed)?;
    copy_bundled_scenario("verification", &opened)?;
    let source = LocalScenarios::new(Some(catalog));

    let mut host = Host::new(source.clone(), "zh-Hans".to_owned(), false);
    host.save.storage = Some(storage.clone());
    open_and_wait(&mut host, &opened, "ferry")?;
    host.handle(&Action::InspectSave(Slot::One), Page::InSession);
    wait_for_host(&mut host, Page::InSession)?;
    host.handle(&Action::ConfirmSave, Page::InSession);
    wait_for_host(&mut host, Page::InSession)?;

    let opened_path = opened.canonicalize()?;
    let saved = storage.summary(Slot::One)?.ok_or("槽位 1 应有存档")?;
    assert_eq!(saved.source_hint.as_deref(), Some(opened_path.as_path()));

    let locale = installed.join("scenes/ferry/locales/zh-Hans.toml");
    let modified = fs::read_to_string(&locale)?.replace("渡口茶棚", "目录里的茶棚");
    fs::write(&locale, modified)?;

    let mut reopened = Host::new(source, "zh-Hans".to_owned(), false);
    reopened.save.storage = Some(storage);
    reopened.handle(&Action::LoadSlot(Slot::One), Page::Menu);
    let pending = reopened.pending.take().ok_or("未启动读档任务")?;
    let error = pending
        .receiver
        .recv_timeout(Duration::from_secs(10))?
        .err()
        .ok_or("已安装场景摘要不同时不应改读 source_hint")?;
    let installed_path = installed.canonicalize()?;
    assert!(
        error.contains("内容不匹配"),
        "预期返回摘要不匹配错误，实际为 {error:?}"
    );
    assert!(
        error.contains("ferry"),
        "错误应点名场景 ferry，实际为 {error:?}"
    );
    assert!(
        error.contains(&installed_path.display().to_string()),
        "错误应指向已安装目录，实际为 {error:?}"
    );
    assert!(
        !error.contains(&opened_path.display().to_string()),
        "错误不应改读未改动的 source_hint，实际为 {error:?}"
    );
    Ok(())
}

#[test]
fn intent_and_storage_errors_follow_session_language_changes() -> Result<(), Box<dyn Error>> {
    let catalog = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenarios"));
    let save_directory =
        Staging::create(&std::env::temp_dir(), "historia-localized-storage-failure")?;
    let mut host = Host::new(
        LocalScenarios::new(Some(catalog.clone())),
        "zh-Hans".to_owned(),
        false,
    );
    host.set_save_directory(save_directory.path().to_path_buf());
    open_and_wait(&mut host, &catalog.join("verification"), "ferry")?;
    host.handle(&Action::Advance(Minute(5)), Page::InSession);
    host.wait_for_simulation()?;
    let checkpoint = host.test_checkpoint()?;
    assert!(matches!(
        checkpoint.snapshot.phase,
        Phase::AwaitingChoice { .. }
    ));
    fs::write(
        save_directory.path().join("slot-1.sqlite3"),
        b"invalid SQLite save payload",
    )?;

    for (language, domain_error, storage_error) in [
        ("zh-Hans", "会话未运行，无法推进", "存档已损坏"),
        ("zh-Hant", "會話未執行，無法推進", "存檔已損毀"),
        ("en", "The session is not running.", "The save is corrupt"),
    ] {
        host.handle(&Action::Language(language), Page::InSession);
        host.handle(&Action::AdvanceTo("6".to_owned()), Page::InSession);
        host.wait_for_simulation()?;
        assert_eq!(
            host.view(Page::InSession).error.as_deref(),
            Some(domain_error)
        );

        host.handle(&Action::InspectSave(Slot::One), Page::InSession);
        wait_for_host(&mut host, Page::InSession)?;
        let view = host.view(Page::InSession);
        assert!(
            view.lines
                .iter()
                .any(|line| line.starts_with(storage_error) && line.ends_with("slot-1.sqlite3")),
            "{language} 损坏原因和路径应出现在恢复选项上方，实际为 {:?}",
            view.lines
        );
        host.handle(&Action::CancelSave, Page::InSession);
    }
    Ok(())
}

#[test]
fn no_active_session_error_remains_localized() {
    let mut host = Host::new(LocalScenarios::new(None), "zh-Hans".to_owned(), false);
    for (language, expected) in [
        ("zh-Hans", "没有活动会话"),
        ("zh-Hant", "沒有進行中的會話"),
        ("en", "No active session."),
    ] {
        host.handle(&Action::Language(language), Page::InSession);
        host.handle(&Action::AdvanceTo("1".to_owned()), Page::InSession);
        assert_eq!(host.view(Page::InSession).error.as_deref(), Some(expected));
    }
}
