use super::*;
use crate::test_support::Scratch;
use std::error::Error;
use std::fs;
use std::time::{Duration, Instant};

fn new_scratch() -> Result<Scratch, std::io::Error> {
    Scratch::new("aoidos-workshop-test")
}

fn update_until(app: &mut App, ready: impl Fn(&World) -> bool) -> Result<(), Box<dyn Error>> {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        app.update();
        if ready(app.world()) {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(5));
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

fn working_editor(open_request: WorkshopOpenRequest) -> App {
    let mut app = App::new();
    app.insert_resource(open_request)
        .init_resource::<WorkshopCommand>()
        .init_resource::<PreviewStatus>()
        .init_resource::<WorkshopFeedback>()
        .init_resource::<EditorInput>()
        .insert_resource(NextState::<Page>::Unchanged)
        .add_systems(
            Update,
            (
                enter.run_if(
                    |request: Res<WorkshopOpenRequest>, editor: Option<Res<Editor>>| {
                        request.fresh || editor.is_none()
                    },
                ),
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
        "/../../scenarios/tea-at-the-ferry"
    ));
    let draft = Draft::open(source)?;
    let visible: Vec<_> = fields(&draft).map(|(_, label, _)| label).collect();
    assert_eq!(visible, ["ID", "Version", "标题 / Title"]);
    assert_eq!(fields(&Draft::default()).count(), 8);
    Ok(())
}

#[test]
fn preview_resume_keeps_draft_and_trace_but_fresh_menu_entry_reloads_package()
-> Result<(), Box<dyn Error>> {
    let source = PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../scenarios/tea-at-the-ferry"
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

    app.world_mut().resource_mut::<WorkshopOpenRequest>().fresh = true;
    open_editor(&mut app)?;
    assert_eq!(app.world().resource::<Editor>().draft.title, "渡口茶棚");
    assert!(
        app.world()
            .resource::<PreviewStatus>()
            .trace_lines
            .is_empty()
    );
    assert!(!app.world().resource::<WorkshopFeedback>().console_open());

    let mut request = app.world_mut().resource_mut::<WorkshopOpenRequest>();
    request.open = Some(source);
    request.copy = true;
    request.fresh = true;
    open_editor(&mut app)?;
    let editor = app.world().resource::<Editor>();
    assert_eq!(editor.draft.id, "tea-at-the-ferry-copy");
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

    apply_layout(&mut editor, Scene::village());

    assert_eq!(editor.draft.scene, Scene::village());
    assert_eq!(editor.draft_revision, 1);
    assert_eq!(editor.published_revision, None);
    assert_eq!(editor.published_path, None);

    undo_scene(&mut editor);

    assert_eq!(editor.draft.scene, Scene::ferry());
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
    let mut app = App::new();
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
        (0, Err("disk full".to_owned()), true),
    ] {
        let original = Draft::default();
        let (sender, receiver) = mpsc::channel();
        assert!(sender.send(WorkResult::Complete(result)).is_ok());
        let mut app = App::new();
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
    let scratch = new_scratch()?;
    let path = Draft::default().publish(&scratch.0)?;
    let entry = path.join("main.luau");
    let script = fs::read_to_string(&entry)?;
    fs::write(&entry, format!("{script}\n-- 第一版手写规则\n"))?;
    let mut app = working_editor(WorkshopOpenRequest {
        open: Some(path.clone()),
        catalog: Some(scratch.0.clone()),
        fresh: true,
        ..default()
    });
    open_editor(&mut app)?;

    let updated = format!("{script}\n-- 第二版手写规则\n");
    fs::write(&entry, &updated)?;
    let world_path = path.join("world.toml");
    let edited_world = format!("{}\n# 外部世界数据编辑\n", fs::read_to_string(&world_path)?);
    fs::write(&world_path, &edited_world)?;
    {
        let mut editor = app.world_mut().resource_mut::<Editor>();
        editor.draft.title = "工坊里修改的标题".to_owned();
        editor.draft.version = "0.2.0".to_owned();
        touch_draft(&mut editor);
        apply_layout(&mut editor, Scene::village());
    }
    app.world_mut().resource_mut::<EditorInput>().0 = Some(Action::Save);
    update_until(&mut app, |world| world.resource::<WorkshopCommand>().rescan)?;
    let published = scratch.0.join("my-story-0.2.0");
    let scenario = historia_luau::load(&published)?;
    assert_eq!(scenario.source, updated);
    assert_eq!(
        scenario.text("zh-Hans", "scene.title"),
        Some("工坊里修改的标题")
    );
    assert_eq!(scenario.scene, Scene::village());
    assert_eq!(
        fs::read_to_string(published.join("world.toml"))?,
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
        matches!(&source.status, SourceStatus::Invalid(error) if error.contains("main.luau"))
    }));
    assert!(!app.world().resource::<WorkshopCommand>().rescan);
    assert!(!scratch.0.join("my-story-0.3.0").exists());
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
    let scratch = new_scratch()?;
    let catalog = scratch.0.join("mods");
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

    let scratch = new_scratch()?;
    let source = Draft::default().publish(&scratch.0)?;
    let entry = source.join("main.luau");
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
        apply_layout(&mut editor, Scene::village());
    }
    let preview_after_changes = request_preview(&mut app)?;
    assert_eq!(preview_before_changes.source, first);
    assert_eq!(preview_after_changes.source, updated);
    assert_eq!(
        preview_after_changes.text("zh-Hans", "scene.title"),
        Some("工坊里的标题")
    );
    assert_eq!(preview_after_changes.scene, Scene::village());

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
    let entries: Vec<_> = fs::read_dir(&scratch.0)?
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

    let scratch = new_scratch()?;
    let incoming = Draft::default().publish(&scratch.0)?;
    let mut app = working_editor(WorkshopOpenRequest {
        open: Some(scratch.0.join("removed-package")),
        fresh: true,
        ..default()
    });
    app.update();
    {
        let mut request = app.world_mut().resource_mut::<WorkshopOpenRequest>();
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

    let scratch = new_scratch()?;
    let path = Draft::default().publish(&scratch.0)?;
    let entry = path.join("main.luau");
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
    let mut preview_app = App::new();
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

    let scratch = new_scratch()?;
    let source = Draft::default().publish(&scratch.0)?;
    let mut app = App::new();
    app.add_plugins(bevy::state::app::StatesPlugin)
        .insert_state(Page::Workshop)
        .add_plugins(WorkshopPlugin);
    *app.world_mut().resource_mut::<WorkshopOpenRequest>() = WorkshopOpenRequest {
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
    let scratch = new_scratch()?;
    let source_dir = Draft::default().publish(&scratch.0)?;
    let entry = source_dir.join("main.luau");
    let script = fs::read_to_string(&entry)?;
    let updated_script = format!("{script}\n-- 重试后的最新来源\n");

    let mut app = working_editor(WorkshopOpenRequest {
        open: Some(source_dir.clone()),
        catalog: Some(scratch.0.clone()),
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
