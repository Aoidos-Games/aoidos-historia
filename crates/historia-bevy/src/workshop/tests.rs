use super::*;
use crate::scenario_source::LocalScenarios;
use crate::session_host::Action as SessionAction;
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use yuki_platform::staging::Staging;

fn story_file(package: &Path, name: &str) -> PathBuf {
    package.join("scenes/story").join(name)
}

fn update_until(app: &mut App, ready: impl Fn(&World) -> bool) -> Result<(), Box<dyn Error>> {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        app.update();
        if ready(app.world()) {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(1));
    }
    let diagnostic = app
        .world()
        .get_resource::<WorkshopFeedback>()
        .and_then(|feedback| feedback.diagnostic().map(str::to_owned));
    let state = app.world().get_resource::<Editor>().map(|editor| {
        (
            editor.open_state,
            editor.busy(),
            editor.published_path.clone(),
        )
    });
    Err(format!("后台工坊操作超时（diagnostic={diagnostic:?}, editor={state:?}）").into())
}

fn open_editor(app: &mut App) -> Result<(), Box<dyn Error>> {
    update_until(app, |world| world.resource::<Editor>().is_ready())
}

fn speed_up_source_watch(app: &mut App) {
    if let Some(source) = app.world_mut().resource_mut::<Editor>().source.as_mut() {
        source.set_poll_interval(Duration::ZERO);
    }
}

fn app_with_host(language: &str) -> App {
    let mut app = App::new();
    app.insert_non_send(Host::new(
        LocalScenarios::new(None),
        language.to_owned(),
        false,
    ));
    app
}

fn workshop_app(language: &str) -> App {
    let mut app = app_with_host(language);
    app.add_plugins(bevy::state::app::StatesPlugin)
        .insert_state(Page::Workshop)
        .add_plugins(WorkshopPlugin);
    app
}

fn workshop_texts(app: &mut App) -> Vec<String> {
    let world = app.world_mut();
    let mut query = world.query::<&Text>();
    query.iter(world).map(|text| text.0.clone()).collect()
}

#[test]
fn workshop_uses_host_locale_for_controls_and_statuses() {
    for (language, expected_labels, expected_error) in [
        (
            "zh-Hans",
            [
                "模组工坊",
                "保存",
                "试玩",
                "故事",
                "场景",
                "树木",
                "标题",
                "版本",
                "暂无试玩记录",
            ],
            "未配置模组目录",
        ),
        (
            "zh-Hant",
            [
                "模組工坊",
                "儲存",
                "試玩",
                "故事",
                "場景",
                "樹木",
                "標題",
                "版本",
                "目前沒有試玩記錄",
            ],
            "尚未設定模組目錄",
        ),
        (
            "en",
            [
                "Mod Workshop",
                "Save",
                "Preview",
                "Story",
                "Scene",
                "Tree",
                "Title",
                "Version",
                "No preview trace yet",
            ],
            "The mod directory is not configured.",
        ),
    ] {
        let mut app = workshop_app(language);
        app.update();
        app.world_mut().resource_mut::<EditorInput>().0 = Some(Action::ToggleConsole);
        app.update();
        app.world_mut().resource_mut::<EditorInput>().0 = Some(Action::Save);
        app.update();

        let texts = workshop_texts(&mut app);
        for label in expected_labels.into_iter().chain([expected_error]) {
            assert!(
                texts.iter().any(|actual| actual == label),
                "{language} 工坊应显示 {label:?}，实际为 {texts:?}"
            );
        }
        assert!(
            !texts
                .iter()
                .any(|text| text.contains(" / ") || text == "模组工坊  ·  Mod Workshop"),
            "{language} 工坊不应显示双语控件，实际为 {texts:?}",
        );
    }
}

#[test]
fn existing_workshop_version_is_reported_in_the_current_language() -> Result<(), Box<dyn Error>> {
    let scratch = Staging::create(&std::env::temp_dir(), "aoidos-workshop-test")?;
    let published = Draft::default().publish(scratch.path())?;
    for (language, expected) in [
        ("zh-Hans", "目标版本已存在"),
        ("zh-Hant", "目標版本已存在"),
        ("en", "The target version already exists"),
    ] {
        let mut app = workshop_app(language);
        *app.world_mut().resource_mut::<WorkshopOpen>() = WorkshopOpen(WorkshopOpenRequest {
            catalog: Some(scratch.path().to_path_buf()),
            fresh: true,
            ..default()
        });
        app.update();
        app.world_mut().resource_mut::<EditorInput>().0 = Some(Action::Save);
        update_until(&mut app, |world| {
            world.resource::<WorkshopFeedback>().diagnostic().is_some()
        })?;
        let diagnostic = app
            .world()
            .resource::<WorkshopFeedback>()
            .diagnostic()
            .ok_or("缺少工坊版本冲突诊断")?;
        assert_eq!(diagnostic, format!("{expected} · {}", published.display()));
    }
    Ok(())
}

#[test]
fn returning_from_preview_rebuilds_workshop_in_the_new_language() -> Result<(), Box<dyn Error>> {
    let mut app = workshop_app("en");
    app.update();
    assert!(
        workshop_texts(&mut app)
            .iter()
            .any(|text| text == "Mod Workshop")
    );
    app.add_systems(Update, crate::desktop_host::poll);
    let scenario = Draft::default().prepare_preview()?;
    let page = app
        .world_mut()
        .non_send_mut::<Host>()
        .preview_prepared(scenario, false)?;
    app.world_mut().resource_mut::<NextState<Page>>().set(page);
    assert_eq!(page, Page::Loading);
    update_until(&mut app, |world| {
        *world.resource::<State<Page>>().get() == Page::InSession
    })?;

    let page = {
        let mut host = app.world_mut().non_send_mut::<Host>();
        host.handle(&SessionAction::Language("zh-Hant"), Page::InSession);
        host.handle(&SessionAction::Exit, Page::InSession)
            .ok_or("试玩未返回工坊")?
    };
    app.world_mut().resource_mut::<NextState<Page>>().set(page);
    app.update();

    assert_eq!(*app.world().resource::<State<Page>>().get(), Page::Workshop);
    let texts = workshop_texts(&mut app);
    assert!(texts.iter().any(|text| text == "模組工坊"));
    assert!(!texts.iter().any(|text| text == "Mod Workshop"));
    let world = app.world_mut();
    let mut labels = world.query::<(&Text, &TextFont)>();
    let (_, title_font) = labels
        .iter(world)
        .find(|(text, _)| text.0 == "模組工坊")
        .ok_or("找不到繁體工坊標題字型")?;
    assert_eq!(
        title_font.font,
        crate::theme::text_style(28.0, UiLocale::TraditionalChinese).font
    );
    Ok(())
}

fn working_editor(open_request: WorkshopOpenRequest) -> App {
    let mut app = app_with_host("zh-Hans");
    app.insert_resource(WorkshopOpen(open_request))
        .init_resource::<WorkshopCommand>()
        .init_resource::<PreviewStatus>()
        .init_resource::<WorkshopFeedback>()
        .init_resource::<EditorInput>()
        .insert_resource(NextState::<Page>::Unchanged)
        .add_systems(
            Update,
            (
                enter.run_if(|request: Res<WorkshopOpen>, editor: Option<Res<Editor>>| {
                    request.fresh || editor.is_none()
                }),
                apply_action,
                poll_source,
                poll_job,
            )
                .chain(),
        );
    app
}

#[test]
fn handwritten_package_exposes_title_and_hides_template_fields()
-> Result<(), Box<dyn std::error::Error>> {
    let source = std::path::Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../scenarios/verification"
    ));
    let draft = Draft::open(source, None)?;
    let visible: Vec<_> = fields(&draft, UiLocale::English)
        .map(|(_, label, _)| label)
        .collect();
    assert_eq!(visible, ["ID", "Version", "Title"]);
    assert_eq!(fields(&Draft::default(), UiLocale::English).count(), 8);
    let letter = historia_core::Id::new("letter")?;
    let selected = Draft::open(source, Some(&letter))?;
    assert_eq!(selected.scene_id, "letter");
    assert_eq!(selected.title, "小镇来信");
    Ok(())
}

#[test]
fn preview_resume_keeps_draft_and_trace_but_fresh_menu_entry_reloads_package()
-> Result<(), Box<dyn Error>> {
    let source = PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../scenarios/verification"
    ));
    let mut app = working_editor(WorkshopOpenRequest {
        open: Some(source.clone()),
        fresh: true,
        ..default()
    });
    open_editor(&mut app)?;
    assert_eq!(
        app.world().resource::<Editor>().published_path.as_ref(),
        Some(&source)
    );
    app.world_mut().resource_mut::<Editor>().draft.title = "未保存的标题".to_owned();
    app.world_mut()
        .resource_mut::<PreviewStatus>()
        .trace_lines
        .push("试玩记录".to_owned());
    app.world_mut()
        .resource_mut::<WorkshopFeedback>()
        .set_console_open(true);

    app.world_mut().run_system_cached(enter)?;
    assert_eq!(app.world().resource::<Editor>().draft.title, "未保存的标题");
    assert_eq!(
        app.world().resource::<PreviewStatus>().trace_lines,
        ["试玩记录"]
    );
    assert!(app.world().resource::<WorkshopFeedback>().console_open());

    app.world_mut().resource_mut::<WorkshopOpen>().fresh = true;
    open_editor(&mut app)?;
    assert_eq!(app.world().resource::<Editor>().draft.title, "渡口茶棚");
    assert!(
        app.world()
            .resource::<PreviewStatus>()
            .trace_lines
            .is_empty()
    );
    assert!(!app.world().resource::<WorkshopFeedback>().console_open());

    let mut request = app.world_mut().resource_mut::<WorkshopOpen>();
    request.open = Some(source);
    request.copy = true;
    request.fresh = true;
    open_editor(&mut app)?;
    let editor = app.world().resource::<Editor>();
    assert_eq!(editor.draft.id, "verification-copy");
    assert!(editor.published_path.is_none());
    Ok(())
}

#[test]
fn layout_change_invalidates_published_revision_and_undo_restores_layout() {
    let mut editor = Editor {
        published_revision: Some(0),
        published_path: Some(PathBuf::from("published")),
        ..default()
    };

    apply_layout(&mut editor, village_scene());

    assert_eq!(editor.draft.scene, village_scene());
    assert_eq!(editor.draft_revision, 1);
    assert_eq!(editor.published_revision, None);
    assert_eq!(editor.published_path, None);

    undo_scene(&mut editor);

    assert_eq!(editor.draft.scene, ferry_scene());
    assert_eq!(editor.draft_revision, 2);
}

#[test]
fn placement_and_erase_mark_draft_dirty_and_can_be_undone() {
    let mut editor = Editor {
        published_revision: Some(0),
        published_path: Some(PathBuf::from("published")),
        ..default()
    };

    apply_cell(&mut editor, 0, 0);

    assert_eq!(editor.draft_revision, 1);
    assert_eq!(editor.draft.scene.objects.len(), 5);
    assert_eq!(editor.published_revision, None);

    editor.erase = true;
    apply_cell(&mut editor, 0, 0);

    assert_eq!(editor.draft_revision, 2);
    assert_eq!(editor.draft.scene.objects.len(), 4);
    undo_scene(&mut editor);
    assert_eq!(editor.draft.scene.objects.len(), 5);
    assert_eq!(editor.draft_revision, 3);
}

#[test]
fn unchanged_layout_and_erasing_empty_cell_do_not_mark_draft_dirty() {
    let mut editor = Editor::default();

    let current_scene = editor.draft.scene.clone();
    apply_layout(&mut editor, current_scene);
    editor.erase = true;
    apply_cell(&mut editor, 0, 0);

    assert_eq!(editor.draft_revision, 0);
    assert!(editor.undo.is_empty());
}

#[test]
fn save_updates_published_path_without_routing_to_preview() {
    let (sender, receiver) = mpsc::channel();
    let path = PathBuf::from("published-story");
    assert!(sender.send(WorkResult::Complete(Ok(path.clone()))).is_ok());
    let mut app = app_with_host("zh-Hans");
    app.insert_resource(Editor {
        pending_job: Some(EditorJob::Publish(PendingWork::Running {
            revision: 0,
            receiver: Mutex::new(receiver),
        })),
        ..default()
    })
    .init_resource::<WorkshopCommand>()
    .init_resource::<WorkshopFeedback>()
    .add_systems(Update, poll_job);

    app.update();

    let editor = app.world().resource::<Editor>();
    assert_eq!(editor.published_revision, Some(0));
    assert_eq!(editor.published_path.as_ref(), Some(&path));
    assert!(editor.pending_job.is_none());
    let command = app.world().resource::<WorkshopCommand>();
    assert!(command.rescan);
    assert!(command.prepared_preview.is_none());
    assert!(
        app.world()
            .resource::<WorkshopFeedback>()
            .diagnostic()
            .is_none()
    );
}

#[test]
fn stale_and_failed_publish_results_keep_the_draft_unpublished() {
    for (revision, result, expect_console_open) in [
        (1, Ok(PathBuf::from("stale")), false),
        (0, Err(WorkFailure::Detail("disk full".to_owned())), true),
    ] {
        let original = Draft::default();
        let (sender, receiver) = mpsc::channel();
        assert!(sender.send(WorkResult::Complete(result)).is_ok());
        let mut app = app_with_host("zh-Hans");
        app.insert_resource(Editor {
            draft: original.clone(),
            draft_revision: 0,
            pending_job: Some(EditorJob::Publish(PendingWork::Running {
                revision,
                receiver: Mutex::new(receiver),
            })),
            ..default()
        })
        .init_resource::<WorkshopCommand>()
        .init_resource::<WorkshopFeedback>()
        .add_systems(Update, poll_job);

        app.update();

        let editor = app.world().resource::<Editor>();
        assert!(editor.published_revision.is_none());
        assert!(editor.published_path.is_none());
        assert!(editor.pending_job.is_none());
        assert_eq!(editor.draft.title, original.title);
        let command = app.world().resource::<WorkshopCommand>();
        assert!(command.prepared_preview.is_none());
        assert!(!command.rescan);
        let feedback = app.world().resource::<WorkshopFeedback>();
        assert!(feedback.diagnostic().is_some());
        assert_eq!(feedback.console_open(), expect_console_open);
    }
}

#[test]
fn duplicate_save_reuses_the_published_path_without_starting_a_job() {
    let path = PathBuf::from("already-published");
    let mut app = working_editor(WorkshopOpenRequest {
        catalog: Some(PathBuf::from("mods")),
        ..default()
    });
    app.insert_resource(Editor {
        published_revision: Some(0),
        published_path: Some(path.clone()),
        ..default()
    });
    app.world_mut().resource_mut::<EditorInput>().0 = Some(Action::Save);
    app.update();

    let editor = app.world().resource::<Editor>();
    assert!(editor.pending_job.is_none());
    assert_eq!(editor.published_path, Some(path));
    assert!(
        app.world()
            .resource::<WorkshopCommand>()
            .prepared_preview
            .is_none()
    );
    assert!(
        app.world()
            .resource::<WorkshopFeedback>()
            .diagnostic()
            .is_some()
    );
}

#[test]
fn save_uses_latest_source_and_refuses_to_publish_invalid_source() -> Result<(), Box<dyn Error>> {
    let scratch = Staging::create(&std::env::temp_dir(), "aoidos-workshop-test")?;
    let path = Draft::default().publish(scratch.path())?;
    let entry = story_file(&path, "main.luau");
    let script = fs::read_to_string(&entry)?;
    fs::write(&entry, format!("{script}\n-- 第一版手写规则\n"))?;
    let mut app = working_editor(WorkshopOpenRequest {
        open: Some(path.clone()),
        catalog: Some(scratch.path().to_path_buf()),
        fresh: true,
        ..default()
    });
    open_editor(&mut app)?;

    let updated = format!("{script}\n-- 第二版手写规则\n");
    fs::write(&entry, &updated)?;
    let world_path = story_file(&path, "world.toml");
    let edited_world = format!("{}\n# 外部世界数据编辑\n", fs::read_to_string(&world_path)?);
    fs::write(&world_path, &edited_world)?;
    {
        let mut editor = app.world_mut().resource_mut::<Editor>();
        editor.draft.title = "工坊里修改的标题".to_owned();
        editor.draft.version = "0.2.0".to_owned();
        touch_draft(&mut editor);
        apply_layout(&mut editor, village_scene());
    }
    app.world_mut().resource_mut::<EditorInput>().0 = Some(Action::Save);
    update_until(&mut app, |world| world.resource::<WorkshopCommand>().rescan)?;
    let published = scratch.path().join("my-story-0.2.0");
    let scenario = historia_luau::load(&published)?;
    assert_eq!(scenario.source, updated);
    assert_eq!(
        scenario.text("zh-Hans", "scene.title"),
        Some("工坊里修改的标题")
    );
    assert_eq!(scenario.scene, village_scene());
    assert_eq!(
        fs::read_to_string(story_file(&published, "world.toml"))?,
        edited_world
    );

    fs::write(&entry, "return function(")?;
    {
        let mut editor = app.world_mut().resource_mut::<Editor>();
        editor.draft.version = "0.3.0".to_owned();
        touch_draft(&mut editor);
    }
    app.world_mut().resource_mut::<WorkshopCommand>().rescan = false;
    app.world_mut().resource_mut::<EditorInput>().0 = Some(Action::Save);
    update_until(&mut app, |world| {
        !world.resource::<Editor>().busy()
            && world.resource::<WorkshopFeedback>().diagnostic().is_some()
    })?;
    let editor = app.world().resource::<Editor>();
    assert!(editor.source.as_ref().is_some_and(|source| {
        matches!(
            &source.status,
            SourceStatus::Invalid(super::source::SourceIssue::Validation(error))
                if error.starts_with("my-story · scenes/story/main.luau")
                    && error.contains("syntax error")
        )
    }));
    assert!(!app.world().resource::<WorkshopCommand>().rescan);
    assert!(!scratch.path().join("my-story-0.3.0").exists());
    assert_eq!(request_preview(&mut app)?.source, updated);
    Ok(())
}

fn request_preview(app: &mut App) -> Result<Arc<Scenario>, Box<dyn Error>> {
    app.world_mut().resource_mut::<EditorInput>().0 = Some(Action::Preview);
    update_until(app, |world| {
        world
            .resource::<WorkshopCommand>()
            .prepared_preview
            .is_some()
    })?;
    app.world_mut()
        .resource_mut::<WorkshopCommand>()
        .prepared_preview
        .take()
        .ok_or_else(|| "找不到准备完成的试玩".into())
}

#[test]
fn preview_prepares_unsaved_draft_without_creating_a_mod() -> Result<(), Box<dyn Error>> {
    let scratch = Staging::create(&std::env::temp_dir(), "aoidos-workshop-test")?;
    let catalog = scratch.path().join("mods");
    let mut app = working_editor(WorkshopOpenRequest {
        catalog: Some(catalog.clone()),
        ..default()
    });
    app.world_mut()
        .resource_mut::<PreviewStatus>()
        .trace_lines
        .push("上一次试玩".to_owned());
    app.insert_resource(Editor::default());
    app.world_mut().resource_mut::<Editor>().draft.title = "新草稿".to_owned();
    let preview = request_preview(&mut app)?;
    assert_eq!(preview.text("zh-Hans", "scene.title"), Some("新草稿"));
    assert!(!catalog.exists());
    assert!(!app.world().resource::<WorkshopCommand>().rescan);
    assert_eq!(
        app.world().resource::<PreviewStatus>().trace_lines,
        ["上一次试玩"]
    );
    assert!(app.world().resource::<Editor>().published_path.is_none());
    Ok(())
}

#[test]
fn watched_source_changes_only_future_previews_and_preserves_draft_edits()
-> Result<(), Box<dyn Error>> {
    use super::source::SourceStatus;

    let scratch = Staging::create(&std::env::temp_dir(), "aoidos-workshop-test")?;
    let source = Draft::default().publish(scratch.path())?;
    let entry = story_file(&source, "main.luau");
    let original_script = fs::read_to_string(&entry)?;
    let first = format!("{original_script}\n-- 初始来源\n");
    fs::write(&entry, &first)?;
    let mut app = working_editor(WorkshopOpenRequest {
        open: Some(source.clone()),
        fresh: true,
        ..default()
    });
    open_editor(&mut app)?;
    speed_up_source_watch(&mut app);
    let preview_before_changes = request_preview(&mut app)?;
    assert_eq!(preview_before_changes.source, first);

    let updated = format!("{original_script}\n-- 保存后的来源\n");
    let temporary = source.join("replacement.luau");
    fs::write(&temporary, &updated)?;
    fs::rename(&temporary, &entry)?;
    app.world_mut().resource_mut::<EditorInput>().0 = Some(Action::ValidateSource);
    app.update();
    {
        let mut editor = app.world_mut().resource_mut::<Editor>();
        editor.draft.title = "工坊里的标题".to_owned();
        touch_draft(&mut editor);
        apply_layout(&mut editor, village_scene());
    }
    let preview_after_changes = request_preview(&mut app)?;
    assert_eq!(preview_before_changes.source, first);
    assert_eq!(preview_after_changes.source, updated);
    assert_eq!(
        preview_after_changes.text("zh-Hans", "scene.title"),
        Some("工坊里的标题")
    );
    assert_eq!(preview_after_changes.scene, village_scene());

    fs::remove_file(&entry)?;
    update_until(&mut app, |world| {
        world
            .resource::<Editor>()
            .source
            .as_ref()
            .is_some_and(|source| matches!(source.status, SourceStatus::Invalid(_)))
    })?;
    let fallback = request_preview(&mut app)?;
    assert_eq!(
        fallback.content_digest(),
        preview_after_changes.content_digest()
    );
    let repaired = format!("{original_script}\n-- 修复后的来源\n");
    fs::write(&entry, &repaired)?;
    update_until(&mut app, |world| {
        world
            .resource::<Editor>()
            .source
            .as_ref()
            .is_some_and(|source| matches!(source.status, SourceStatus::Valid))
    })?;
    assert_eq!(request_preview(&mut app)?.source, repaired);
    let entries: Vec<_> = fs::read_dir(scratch.path())?
        .map(|entry| entry.map(|item| item.file_name()))
        .collect::<Result<_, _>>()?;
    assert_eq!(
        entries.len(),
        2,
        "试玩不应向临时目录写入额外模组包，当前目录条目为 {entries:?}"
    );
    Ok(())
}

#[test]
fn switching_packages_replaces_an_in_progress_source_check() -> Result<(), Box<dyn Error>> {
    use super::source::SourceStatus;

    let scratch = Staging::create(&std::env::temp_dir(), "aoidos-workshop-test")?;
    let incoming = Draft::default().publish(scratch.path())?;
    let mut app = working_editor(WorkshopOpenRequest {
        open: Some(scratch.path().join("removed-package")),
        fresh: true,
        ..default()
    });
    app.update();
    {
        let mut request = app.world_mut().resource_mut::<WorkshopOpen>();
        request.open = Some(incoming.clone());
        request.fresh = true;
    }
    open_editor(&mut app)?;
    let editor = app.world().resource::<Editor>();
    let source = editor.source.as_ref().ok_or("找不到切换后的来源")?;
    assert_eq!(source.path, incoming);
    assert_eq!(source.status, SourceStatus::Valid);
    Ok(())
}

#[test]
fn source_watcher_keeps_validating_during_workshop_preview() -> Result<(), Box<dyn Error>> {
    use super::source::SourceStatus;

    let scratch = Staging::create(&std::env::temp_dir(), "aoidos-workshop-test")?;
    let path = Draft::default().publish(scratch.path())?;
    let entry = story_file(&path, "main.luau");
    let script = fs::read_to_string(&entry)?;
    fs::write(&entry, format!("{script}\n-- 手写来源\n"))?;
    let mut editor_app = working_editor(WorkshopOpenRequest {
        open: Some(path),
        fresh: true,
        ..default()
    });
    open_editor(&mut editor_app)?;
    speed_up_source_watch(&mut editor_app);
    let editor = editor_app
        .world_mut()
        .remove_resource::<Editor>()
        .ok_or("找不到编辑中的工坊")?;
    let mut preview_app = app_with_host("zh-Hans");
    preview_app
        .add_plugins(bevy::state::app::StatesPlugin)
        .insert_state(Page::InSession)
        .insert_resource(editor)
        .add_plugins(WorkshopPlugin);
    preview_app
        .world_mut()
        .resource_mut::<PreviewStatus>()
        .active = true;
    fs::remove_file(entry)?;
    update_until(&mut preview_app, |world| {
        world
            .resource::<Editor>()
            .source
            .as_ref()
            .is_some_and(|source| matches!(source.status, SourceStatus::Invalid(_)))
    })?;
    Ok(())
}

#[test]
fn manual_validation_keeps_the_title_input_and_draft_changes() -> Result<(), Box<dyn Error>> {
    use super::source::SourceStatus;

    let scratch = Staging::create(&std::env::temp_dir(), "aoidos-workshop-test")?;
    let source = Draft::default().publish(scratch.path())?;
    let mut app = app_with_host("zh-Hans");
    app.add_plugins(bevy::state::app::StatesPlugin)
        .insert_state(Page::Workshop)
        .add_plugins(WorkshopPlugin);
    app.world_mut().resource_mut::<WorkshopOpen>().0 = WorkshopOpenRequest {
        open: Some(source),
        fresh: true,
        ..default()
    };
    open_editor(&mut app)?;
    app.world_mut().resource_mut::<EditorInput>().0 = Some(Action::ToggleConsole);
    app.update();
    let title = app
        .world_mut()
        .query::<(Entity, &EditorField)>()
        .iter(app.world())
        .find_map(|(entity, field)| matches!(field.0, Field::Title).then_some(entity))
        .ok_or("找不到工坊标题字段")?;

    app.world_mut().resource_mut::<EditorInput>().0 = Some(Action::ValidateSource);
    app.update();
    *app.world_mut()
        .get_mut::<EditableText>(title)
        .ok_or("校验开始时标题字段被重建")? = EditableText::new("校验期间编辑");
    update_until(&mut app, |world| {
        world
            .resource::<Editor>()
            .source
            .as_ref()
            .is_some_and(|source| matches!(source.status, SourceStatus::Valid))
    })?;
    assert!(app.world().get::<EditableText>(title).is_some());
    assert_eq!(app.world().resource::<Editor>().draft.title, "校验期间编辑");
    Ok(())
}

#[test]
fn preview_result_with_changed_draft_revision_does_not_clear_existing_trace()
-> Result<(), Box<dyn Error>> {
    let preview = Draft::default().prepare_preview()?;
    let (sender, receiver) = mpsc::channel();
    assert!(sender.send(WorkResult::Complete(Ok(preview))).is_ok());
    let mut app = working_editor(WorkshopOpenRequest::default());
    app.world_mut()
        .resource_mut::<PreviewStatus>()
        .trace_lines
        .push("已经完成的试玩".to_owned());
    app.insert_resource(Editor {
        draft_revision: 2,
        pending_job: Some(EditorJob::Preview(PendingWork::Running {
            revision: 1,
            receiver: Mutex::new(receiver),
        })),
        ..default()
    });
    app.update();
    assert!(
        app.world()
            .resource::<WorkshopFeedback>()
            .diagnostic()
            .is_some()
    );
    assert!(
        app.world()
            .resource::<WorkshopCommand>()
            .prepared_preview
            .is_none()
    );
    assert_eq!(
        app.world().resource::<PreviewStatus>().trace_lines,
        ["已经完成的试玩"]
    );
    Ok(())
}

#[test]
fn source_changed_during_preview_and_publish_revalidates_and_retries() -> Result<(), Box<dyn Error>>
{
    let scratch = Staging::create(&std::env::temp_dir(), "aoidos-workshop-test")?;
    let source_dir = Draft::default().publish(scratch.path())?;
    let entry = story_file(&source_dir, "main.luau");
    let script = fs::read_to_string(&entry)?;
    let updated_script = format!("{script}\n-- 重试后的最新来源\n");

    let mut app = working_editor(WorkshopOpenRequest {
        open: Some(source_dir.clone()),
        catalog: Some(scratch.path().to_path_buf()),
        fresh: true,
        ..default()
    });
    open_editor(&mut app)?;
    speed_up_source_watch(&mut app);

    // 模拟试玩准备过程中来源文件被修改并收到 SourceChanged，验证重检后自动重试成功。
    fs::write(&entry, &updated_script)?;
    let (preview_tx, preview_rx) = mpsc::channel();
    preview_tx.send(WorkResult::SourceChanged)?;
    {
        let mut editor = app.world_mut().resource_mut::<Editor>();
        let revision = editor.draft_revision;
        editor.pending_job = Some(EditorJob::Preview(PendingWork::Running {
            revision,
            receiver: Mutex::new(preview_rx),
        }));
    }
    update_until(&mut app, |world| {
        world
            .resource::<WorkshopCommand>()
            .prepared_preview
            .is_some()
    })?;
    let retried_preview = app
        .world_mut()
        .resource_mut::<WorkshopCommand>()
        .prepared_preview
        .take()
        .ok_or("重试后缺少试玩剧本")?;
    assert_eq!(retried_preview.source, updated_script);

    // 模拟发布过程中来源再次变化并收到 SourceChanged，验证重检后自动重试并写出新版本。
    let published_script = format!("{script}\n-- 发布重试后的来源\n");
    fs::write(&entry, &published_script)?;
    let (publish_tx, publish_rx) = mpsc::channel();
    publish_tx.send(WorkResult::SourceChanged)?;
    {
        let mut editor = app.world_mut().resource_mut::<Editor>();
        editor.draft.version = "0.2.0".to_owned();
        touch_draft(&mut editor);
        let revision = editor.draft_revision;
        editor.pending_job = Some(EditorJob::Publish(PendingWork::Running {
            revision,
            receiver: Mutex::new(publish_rx),
        }));
    }
    update_until(&mut app, |world| world.resource::<WorkshopCommand>().rescan)?;
    let published_path = app
        .world()
        .resource::<Editor>()
        .published_path
        .clone()
        .ok_or("重试后未记录发布路径")?;
    assert_eq!(
        historia_luau::load(&published_path)?.source,
        published_script
    );
    assert!(
        app.world()
            .resource::<WorkshopFeedback>()
            .diagnostic()
            .is_none()
    );
    Ok(())
}
