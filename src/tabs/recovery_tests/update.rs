use super::*;
use crate::test_ui::TestOutput;

fn frame(ctx: &egui::Context, v: &mut Viewer, events: Vec<Event>) -> TestOutput {
    ctx.test_ui(
        egui::RawInput {
            events,
            ..Default::default()
        },
        |ui| v.draw(ui, None),
    )
}

fn key(ctx: &egui::Context, v: &mut Viewer, key: Key) {
    frame(
        ctx,
        v,
        [true, false]
            .map(|pressed| Event::Key {
                key,
                pressed,
                modifiers: Modifiers::NONE,
                repeat: false,
                physical_key: None,
            })
            .to_vec(),
    );
}

fn label(out: &TestOutput, text: &str) -> egui::Pos2 {
    out.shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t)
                if t.galley.text() == text
                    && s.clip_rect.contains_rect(t.visual_bounding_rect()) =>
            {
                Some(t.visual_bounding_rect().center())
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("missing visible label {text}"))
}

fn click(ctx: &egui::Context, v: &mut Viewer, text: &str) -> TestOutput {
    frame(ctx, v, vec![]);
    let pos = label(&frame(ctx, v, vec![]), text);
    let mut events = vec![Event::PointerMoved(pos)];
    events.extend([true, false].map(|pressed| Event::PointerButton {
        pos,
        pressed,
        button: egui::PointerButton::Primary,
        modifiers: Modifiers::NONE,
    }));
    frame(ctx, v, events);
    frame(ctx, v, vec![]);
    frame(ctx, v, vec![])
}

fn save(ctx: &egui::Context, v: &mut Viewer, name: &str) {
    v.apply_tab_command(ctx, Command::SaveAll);
    frame(ctx, v, vec![]);
    frame(ctx, v, vec![Event::Text(name.into())]);
    key(ctx, v, Key::Enter);
    assert!(!v.saved_open());
}

fn with_saved_image(ctx: &egui::Context, config: &ViewerConfig, name: &str) -> Viewer {
    let mut v = config.viewer(ctx, egui::ViewportId::ROOT);
    v.replace_collection(
        ctx,
        OpenPaths::new("tests/images/red.png".into(), vec![], Depth::Shallow),
    );
    settle(ctx, &mut v);
    save(ctx, &mut v, name);
    v
}

fn compact(ctx: &egui::Context, v: &mut Viewer) {
    ctx.test_ui(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(260., 210.),
            )),
            ..Default::default()
        },
        |ui| v.draw(ui, None),
    );
}

fn manage_first_gallery(ctx: &egui::Context, v: &mut Viewer) {
    v.apply_tab_command(ctx, Command::Saved);
    frame(ctx, v, vec![]);
    key(ctx, v, Key::ArrowDown);
    key(ctx, v, Key::Enter);
}

#[test]
fn additions_replay_in_saved_and_recovered_tabs_with_independent_folder_options() {
    let dir = tempfile::tempdir().unwrap();
    let config = config(Store::new(dir.path().join("preferences.toml")));
    let ctx = egui::Context::default();
    let mut viewer = config.viewer(&ctx, egui::ViewportId::ROOT);
    let root = dir.path().join("album");
    fs::create_dir_all(root.join("child")).unwrap();
    let image = |name| {
        let path = root.join(name);
        fs::copy("tests/images/red.png", &path).unwrap();
        path
    };
    let original = image("z.png");
    let hidden = image(".cover.png");
    let deep = image("child/a.png");
    image("child/.excluded.png");
    viewer.replace_collection(
        &ctx,
        OpenPaths::new(original.clone(), vec![], Depth::Shallow),
    );
    settle(&ctx, &mut viewer);
    viewer.apply_tab_command(&ctx, Command::New);
    viewer.opening.toggle_live_updates(&ctx);
    viewer.replace_collection(
        &ctx,
        OpenPaths::new(
            root.clone(),
            vec![],
            crate::FolderOptions {
                depth: Depth::Shallow,
                include_hidden: true,
            },
        )
        .sorted(Some(Sort::Name)),
    );
    settle(&ctx, &mut viewer);
    viewer.add_to_tab(&ctx, OpenPaths::new(root.clone(), vec![], Depth::Recursive));
    settle(&ctx, &mut viewer);
    viewer.add_to_tab(
        &ctx,
        OpenPaths::new(deep.clone(), vec![original.clone()], Depth::Shallow),
    );
    settle(&ctx, &mut viewer);
    let session = viewer.session.as_mut().unwrap().as_mut().unwrap();
    session.select(1);
    assert_eq!(session.current(), deep);
    viewer.gallery.visible = false;
    let saved = serde_json::to_vec(&viewer.describe_tabs().unwrap()).unwrap();
    assert!(viewer.save_recovery());
    drop(viewer);

    let later = image("child/b.png");
    for recover in [true, false] {
        let mut reopened = config.viewer(&ctx, egui::ViewportId::ROOT);
        if recover {
            reopened.restore_previous_tabs(&ctx);
        } else {
            reopened.add_saved(&ctx, serde_json::from_slice(&saved).unwrap());
        }
        settle(&ctx, &mut reopened);
        assert!(reopened.opening.updates_paused);
        assert!(!reopened.gallery.visible);
        let session = reopened.session.as_ref().unwrap().as_ref().unwrap();
        assert_eq!(session.sort(), Sort::Name);
        assert_eq!(session.current(), deep);
        assert_eq!(
            (0..session.len())
                .map(|i| session.image(i))
                .collect::<Vec<_>>(),
            [&hidden, &deep, &later, &original]
        );
    }
}

#[test]
fn preview_counts_all_reusable_tabs_and_dismissal_preserves_the_gallery() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("preferences.toml"));
    let ctx = egui::Context::default();
    let mut v = with_saved_image(&ctx, &config(store.clone()), "Favorites");
    let original = store.saved_galleries().unwrap();
    v.apply_tab_command(&ctx, Command::New);
    v.apply_tab_command(&ctx, Command::New);
    v.replace_collection(
        &ctx,
        OpenPaths::new("tests/images/red.png".into(), vec![], Depth::Shallow),
    );
    settle(&ctx, &mut v);
    for escape in [false, true] {
        manage_first_gallery(&ctx, &mut v);
        let preview = click(&ctx, &mut v, "Update from this window…");
        label(&preview, "Favorites");
        label(&preview, "Replace 1 tab with 2 tabs from this window?");
        label(
            &preview,
            "Skipped 1 tab · Empty, piped or unsupported inputs",
        );
        label(&preview, "Remember current image");
        assert_eq!(store.saved_galleries().unwrap(), original);
        if escape {
            key(&ctx, &mut v, Key::Escape);
        } else {
            click(&ctx, &mut v, "Cancel");
        }
        assert!(!v.saved_open());
        assert_eq!(store.saved_galleries().unwrap(), original);
    }
}

#[test]
fn an_empty_window_explains_why_update_is_disabled() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("preferences.toml"));
    let ctx = egui::Context::default();
    let config = config(store.clone());
    let _original_window = with_saved_image(&ctx, &config, "Favorites");
    let original = store.saved_galleries().unwrap();
    let mut empty = config.viewer(&ctx, egui::ViewportId::ROOT);
    manage_first_gallery(&ctx, &mut empty);
    let out = click(&ctx, &mut empty, "Update from this window…");
    label(&out, "No reusable tabs. Skipped 1 tab.");
    label(&out, "Rename…");
    assert_eq!(store.saved_galleries().unwrap(), original);
}

#[test]
fn confirmed_update_reopens_only_the_chosen_gallery_with_window_settings() {
    for remember in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().join("preferences.toml"));
        let ctx = egui::Context::default();
        let config = config(store.clone());
        let mut v = config.viewer(&ctx, egui::ViewportId::ROOT);
        let folder = dir.path().join("album");
        fs::create_dir_all(folder.join(".hidden")).unwrap();
        let first = folder.join("a.png");
        let selected = folder.join(".hidden/b.png");
        fs::copy("tests/images/red.png", &selected).unwrap();
        v.replace_collection(
            &ctx,
            OpenPaths::new(selected.clone(), vec![], Depth::Shallow),
        );
        settle(&ctx, &mut v);
        save(&ctx, &mut v, "Favorites");
        save(&ctx, &mut v, "Original");
        v.apply_tab_command(&ctx, Command::New);
        v.apply_tab_command(&ctx, Command::New);
        v.opening.toggle_live_updates(&ctx);
        v.replace_collection(
            &ctx,
            OpenPaths::new(
                folder.clone(),
                vec![],
                crate::FolderOptions {
                    depth: Depth::Limited(2),
                    include_hidden: true,
                },
            )
            .sorted(Some(Sort::Name))
            .for_gallery(true),
        );
        settle(&ctx, &mut v);
        v.apply_tab_command(
            &ctx,
            Command::Customize(2, "Album".into(), egui::Color32::RED),
        );
        frame(
            &ctx,
            &mut v,
            vec![Event::Key {
                key: Key::F,
                pressed: true,
                modifiers: Modifiers::COMMAND,
                repeat: false,
                physical_key: None,
            }],
        );
        frame(&ctx, &mut v, vec![Event::Text(".png".into())]);
        assert!(v.save_recovery());
        let recovery = store.previous_tabs().unwrap().unwrap();
        manage_first_gallery(&ctx, &mut v);
        click(&ctx, &mut v, "Update from this window…");
        if !remember {
            click(&ctx, &mut v, "Remember current image");
        }
        click(&ctx, &mut v, "Update");
        assert!(!v.saved_open());
        assert_eq!(v.tabs.active, 2);
        assert_eq!(v.tabs.inactive.len(), 2);
        assert_eq!(store.previous_tabs().unwrap().unwrap(), recovery);
        fs::copy("tests/images/red.png", &first).unwrap();
        fs::copy("tests/images/red.png", folder.join("extra.jpg")).unwrap();
        let open = |name: &str| {
            let mut other = config.viewer(&ctx, egui::ViewportId::ROOT);
            other.apply_tab_command(&ctx, Command::Saved);
            frame(&ctx, &mut other, vec![]);
            frame(&ctx, &mut other, vec![Event::Text(name.into())]);
            key(&ctx, &mut other, Key::Enter);
            settle(&ctx, &mut other);
            other
        };
        let reopened = open("Favorites");
        assert_eq!(reopened.tabs.active, 1);
        assert_eq!(reopened.tabs.inactive.len(), 1);
        assert_eq!(reopened.tab_row(0).name, "b.png");
        assert_eq!(reopened.tab_row(1).name, "Album");
        assert_eq!(reopened.tab_row(1).color, egui::Color32::RED);
        assert!(reopened.opening.updates_paused);
        let session = reopened.session.as_ref().unwrap().as_ref().unwrap();
        assert_eq!(session.sort(), Sort::Name);
        assert_eq!(session.len(), 3);
        assert_eq!(session.matches().len(), 2);
        assert_eq!(session.current(), if remember { &selected } else { &first });
        let original = open("Original");
        assert!(original.tabs.inactive.is_empty());
        assert_eq!(original.tab_row(0).name, "b.png");
    }
}

#[test]
fn update_reports_write_failure_then_rejects_a_stale_retry() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("preferences.toml"));
    let ctx = egui::Context::default();
    let config = config(store.clone());
    let mut v = with_saved_image(&ctx, &config, "Favorites");
    let original = store.saved_galleries().unwrap();
    v.apply_tab_command(
        &ctx,
        Command::Customize(0, "Changed".into(), egui::Color32::RED),
    );
    compact(&ctx, &mut v);
    manage_first_gallery(&ctx, &mut v);
    let preview = click(&ctx, &mut v, "Update from this window…");
    frame(
        &ctx,
        &mut v,
        vec![
            Event::PointerMoved(label(&preview, "Update saved gallery")),
            Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                source: egui::MouseWheelSource::Trackpad,
                phase: egui::TouchPhase::Move,
                modifiers: Modifiers::NONE,
                delta: egui::vec2(0., -500.),
            },
        ],
    );
    // Let smooth scrolling finish before submitting.
    for _ in 0..45 {
        frame(&ctx, &mut v, vec![]);
    }
    let lock = fs::File::options()
        .write(true)
        .open(dir.path().join(".saved-galleries.lock"))
        .unwrap();
    lock.lock().unwrap();
    click(&ctx, &mut v, "Update");
    let out = frame(&ctx, &mut v, vec![]);
    let error = std::io::Error::from(fs::TryLockError::WouldBlock);
    label(&out, &format!("Cannot update saved gallery. {error}"));
    assert_eq!(store.saved_galleries().unwrap(), original);
    drop(lock);

    let other_ctx = egui::Context::default();
    let _other = with_saved_image(&other_ctx, &config, "Newer");
    let newer = store.saved_galleries().unwrap();
    click(&ctx, &mut v, "Update");
    let out = frame(&ctx, &mut v, vec![]);
    label(
        &out,
        "Cannot update saved gallery. Saved galleries changed. Reopen Saved galleries and try again.",
    );
    assert_eq!(store.saved_galleries().unwrap(), newer);
}

#[test]
fn long_names_leave_room_for_the_update_question_in_a_compact_window() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let config = config(Store::new(dir.path().join("preferences.toml")));
    let name = "Weekend".repeat(80);
    let mut v = with_saved_image(&ctx, &config, &name);
    compact(&ctx, &mut v);
    manage_first_gallery(&ctx, &mut v);
    let preview = click(&ctx, &mut v, "Update from this window…");
    label(&preview, &name);
    label(&preview, "Replace 1 tab with 1 tab from this window?");
}
