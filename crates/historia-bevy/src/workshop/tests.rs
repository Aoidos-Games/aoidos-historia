use super::*;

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
fn preview_resume_keeps_draft_but_fresh_menu_entry_reloads_package()
-> Result<(), Box<dyn std::error::Error>> {
    let source = PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../scenarios/tea-at-the-ferry"
    ));
    let mut app = App::new();
    app.insert_resource(EditorRequest {
        open: Some(source.clone()),
        fresh: true,
        ..default()
    })
    .add_systems(Update, enter);
    app.update();
    assert_eq!(
        app.world().resource::<Editor>().published_path.as_ref(),
        Some(&source)
    );
    app.world_mut().resource_mut::<Editor>().draft.title = "未保存的标题".to_owned();

    app.update();
    assert_eq!(app.world().resource::<Editor>().draft.title, "未保存的标题");

    app.world_mut().resource_mut::<EditorRequest>().fresh = true;
    app.update();
    assert_eq!(app.world().resource::<Editor>().draft.title, "渡口茶棚");

    let mut request = app.world_mut().resource_mut::<EditorRequest>();
    request.open = Some(source);
    request.copy = true;
    request.fresh = true;
    app.update();
    let editor = app.world().resource::<Editor>();
    assert_eq!(editor.draft.id, "tea-at-the-ferry-copy");
    assert!(editor.published_path.is_none());
    Ok(())
}

#[test]
fn layout_change_invalidates_published_preview_and_undo_restores_layout() {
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
