use super::*;
use crate::test_ui::TestOutput;

pub(super) fn frame(ctx: &egui::Context, v: &mut Viewer, events: Vec<Event>) -> TestOutput {
    ctx.test_ui(
        egui::RawInput {
            events,
            ..Default::default()
        },
        |ui| v.draw(ui, None),
    )
}

pub(super) fn key(ctx: &egui::Context, v: &mut Viewer, key: Key) {
    modified_key(ctx, v, key, Modifiers::NONE);
}

pub(super) fn modified_key(ctx: &egui::Context, v: &mut Viewer, key: Key, modifiers: Modifiers) {
    frame(
        ctx,
        v,
        [true, false]
            .map(|pressed| Event::Key {
                key,
                pressed,
                modifiers,
                repeat: false,
                physical_key: None,
            })
            .to_vec(),
    );
}

pub(super) fn label(out: &TestOutput, text: &str) -> egui::Pos2 {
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

pub(super) fn click(ctx: &egui::Context, v: &mut Viewer, text: &str) -> TestOutput {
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

pub(super) fn save(ctx: &egui::Context, v: &mut Viewer, name: &str) {
    v.apply_tab_command(ctx, Command::SaveAll);
    frame(ctx, v, vec![]);
    frame(ctx, v, vec![Event::Text(name.into())]);
    key(ctx, v, Key::Enter);
    assert!(!v.saved_open());
}

fn with_open_image(ctx: &egui::Context, config: &ViewerConfig) -> Viewer {
    let mut v = config.viewer(ctx, egui::ViewportId::ROOT);
    v.replace_collection(
        ctx,
        OpenPaths::new("tests/images/red.png".into(), vec![], Depth::Shallow),
    );
    settle(ctx, &mut v);
    v
}

fn with_saved_image(ctx: &egui::Context, config: &ViewerConfig, name: &str) -> Viewer {
    let mut v = with_open_image(ctx, config);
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

#[test]
fn quick_search_highlights_the_keyboard_command_in_both_themes() {
    for theme in [egui::Theme::Light, egui::Theme::Dark] {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut v = with_open_image(
            &ctx,
            &config(Store::new(dir.path().join("preferences.toml"))),
        );
        ctx.set_theme(theme);
        v.apply_tab_command(&ctx, Command::Saved);
        compact(&ctx, &mut v);
        frame(&ctx, &mut v, vec![Event::Text("tab".into())]);
        key(&ctx, &mut v, Key::ArrowDown);
        let out = frame(&ctx, &mut v, vec![]);
        let save = label(&out, "Save all tabs…");
        let out = frame(&ctx, &mut v, vec![Event::PointerMoved(save)]);
        let pos = label(&out, "New tab");
        let blue = crate::menu::classic::Colors::new(theme == egui::Theme::Dark).blue;
        assert!(out.shapes.iter().any(
            |s| matches!(&s.shape, egui::Shape::Rect(r) if r.rect.contains(pos) && r.fill == blue)
        ));
        assert!(!out.shapes.iter().any(
            |s| matches!(&s.shape, egui::Shape::Rect(r) if r.rect.contains(save) && r.fill == blue)
        ));
        key(&ctx, &mut v, Key::Enter);
        assert!(!v.saved_open());
        assert_eq!(v.tabs.inactive.len(), 1);
    }
}

#[test]
fn tabbing_to_a_command_replaces_the_search_highlight_with_its_focus_ring() {
    for theme in [egui::Theme::Light, egui::Theme::Dark] {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut v = with_open_image(
            &ctx,
            &config(Store::new(dir.path().join("preferences.toml"))),
        );
        ctx.set_theme(theme);
        v.apply_tab_command(&ctx, Command::Saved);
        compact(&ctx, &mut v);
        frame(&ctx, &mut v, vec![Event::Text("tab".into())]);
        for _ in 0..3 {
            key(&ctx, &mut v, Key::Tab);
        }
        let out = frame(&ctx, &mut v, vec![]);
        let save = label(&out, "Save all tabs…");
        let new = label(&out, "New tab");
        let blue = crate::menu::classic::Colors::new(theme == egui::Theme::Dark).blue;
        assert!(!out.shapes.iter().any(
            |s| matches!(&s.shape, egui::Shape::Rect(r) if r.rect.contains(save) && r.fill == blue)
        ));
        assert!(out.shapes.iter().any(|s| {
            matches!(&s.shape, egui::Shape::Rect(r)
                if r.rect.contains(new) && r.stroke.width >= 2. && r.stroke.color == blue)
        }));
        key(&ctx, &mut v, Key::Enter);
        assert!(!v.saved_open());
        assert_eq!(v.tabs.inactive.len(), 1);
    }
}

#[test]
fn delete_is_distinct_and_keyboard_cancel_preserves_the_gallery() {
    for theme in [egui::Theme::Light, egui::Theme::Dark] {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut v = with_saved_image(
            &ctx,
            &config(Store::new(dir.path().join("preferences.toml"))),
            "Favorites",
        );
        ctx.set_theme(theme);
        manage_first_gallery(&ctx, &mut v);
        compact(&ctx, &mut v);
        let manage = frame(&ctx, &mut v, vec![]);
        let option = label(&manage, "Delete…");
        let red_fill = |out: &TestOutput, pos: egui::Pos2| {
            out.shapes.iter().any(|s| {
                matches!(&s.shape, egui::Shape::Rect(r)
                if r.rect.contains(pos) && r.fill.r() > r.fill.g().saturating_add(60))
            })
        };
        assert!(!red_fill(&manage, option));
        manage.assert_contrast(theme, &["Delete…"]);
        let over = frame(&ctx, &mut v, vec![Event::PointerMoved(option)]);
        assert!(red_fill(&over, option));
        over.assert_contrast(egui::Theme::Dark, &["Delete…"]);
        let confirm = click(&ctx, &mut v, "Delete…");
        let delete = label(&confirm, "Delete");
        let cancel = label(&confirm, "Cancel");
        assert!(delete.x > cancel.x);
        assert!(red_fill(&confirm, delete));
        confirm.assert_contrast(egui::Theme::Dark, &["Delete"]);
        let over = frame(&ctx, &mut v, vec![Event::PointerMoved(delete)]);
        assert!(over.shapes.iter().any(|s| {
            matches!(&s.shape, egui::Shape::Rect(r)
                if r.rect.contains(delete) && r.fill == egui::Color32::from_rgb(169, 34, 38))
        }));
        let focused = frame(&ctx, &mut v, vec![Event::PointerMoved(cancel)]);
        focused.assert_contrast(theme, &["Cancel"]);
        assert!(focused.shapes.iter().any(|s| {
            matches!(&s.shape, egui::Shape::Rect(r)
                if r.rect.contains(cancel) && r.stroke.width >= 2. && r.stroke.color.b() > r.stroke.color.r())
        }));
        key(&ctx, &mut v, Key::Enter);
        assert!(!v.saved_open());
        manage_first_gallery(&ctx, &mut v);
        frame(&ctx, &mut v, vec![]);
        label(&frame(&ctx, &mut v, vec![]), "Favorites");
        click(&ctx, &mut v, "Delete…");
        key(&ctx, &mut v, Key::Tab);
        let focused = frame(&ctx, &mut v, vec![]);
        let delete = label(&focused, "Delete");
        assert!(focused.shapes.iter().any(|s| {
            matches!(&s.shape, egui::Shape::Rect(r)
                if r.rect.contains(delete) && r.stroke.width >= 2. && r.stroke.color == egui::Color32::WHITE)
        }));
        modified_key(&ctx, &mut v, Key::Tab, Modifiers::SHIFT);
        frame(&ctx, &mut v, vec![]);
        key(&ctx, &mut v, Key::Enter);
        assert!(!v.saved_open());
        manage_first_gallery(&ctx, &mut v);
        frame(&ctx, &mut v, vec![]);
        label(&frame(&ctx, &mut v, vec![]), "Favorites");
    }
}

#[test]
fn remember_current_image_stays_readable_while_focused_or_hovered() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let mut v = with_saved_image(
        &ctx,
        &config(Store::new(dir.path().join("preferences.toml"))),
        "Favorites",
    );
    ctx.set_theme(egui::Theme::Light);
    v.apply_tab_command(&ctx, Command::SaveAll);
    frame(&ctx, &mut v, vec![]);
    let name = "Remember current image";
    let pos = label(&frame(&ctx, &mut v, vec![]), name);
    frame(&ctx, &mut v, vec![Event::PointerMoved(pos)]);
    frame(&ctx, &mut v, vec![]).assert_contrast(egui::Theme::Light, &[name]);
    frame(&ctx, &mut v, vec![Event::PointerGone]);
    key(&ctx, &mut v, Key::Tab);
    frame(&ctx, &mut v, vec![]).assert_contrast(egui::Theme::Light, &[name]);
}

#[test]
fn compact_search_scrolls_with_tab_and_shift_tab_across_the_commands_heading() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let mut v = with_saved_image(
        &ctx,
        &config(Store::new(dir.path().join("preferences.toml"))),
        "Favorites",
    );
    for height in [210., 180.] {
        v.apply_tab_command(&ctx, Command::Saved);
        ctx.test_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(260., height),
                )),
                ..Default::default()
            },
            |ui| v.draw(ui, None),
        );
        for (shift, expected) in [
            (false, "×"),
            (false, "● Favorites"),
            (false, "…"),
            (false, "Save all tabs…"),
            (false, "New tab"),
            (false, "Window settings…"),
            (true, "New tab"),
            (true, "Save all tabs…"),
            (true, "…"),
        ] {
            modified_key(
                &ctx,
                &mut v,
                Key::Tab,
                if shift {
                    Modifiers::SHIFT
                } else {
                    Modifiers::NONE
                },
            );
            // Let the scroll animation settle before checking the clip rectangle.
            for _ in 0..15 {
                frame(&ctx, &mut v, vec![]);
            }
            let out = frame(&ctx, &mut v, vec![]);
            let pos = label(&out, expected);
            let focus = ctx
                .memory(|m| m.focused())
                .and_then(|id| ctx.read_response(id))
                .unwrap_or_else(|| {
                    panic!("no focus for {expected} at height {height}, shift={shift}")
                });
            assert!(
                focus.rect.contains(pos),
                "expected focus on {expected}, shift={shift}"
            );
        }
        key(&ctx, &mut v, Key::Enter);
        frame(&ctx, &mut v, vec![]);
        label(&frame(&ctx, &mut v, vec![]), "Saved gallery");
        key(&ctx, &mut v, Key::Escape);
    }
}

#[test]
fn light_search_and_name_fields_have_a_visible_focus_outline() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let mut v = with_saved_image(
        &ctx,
        &config(Store::new(dir.path().join("preferences.toml"))),
        "Favorites",
    );
    ctx.set_theme(egui::Theme::Light);
    for command in [Command::Saved, Command::SaveAll] {
        v.apply_tab_command(&ctx, command);
        frame(&ctx, &mut v, vec![]);
        frame(&ctx, &mut v, vec![]);
        let out = frame(&ctx, &mut v, vec![]);
        assert!(ctx.text_edit_focused());
        let focused = ctx
            .memory(|m| m.focused())
            .and_then(|id| ctx.read_response(id))
            .unwrap();
        assert!(out.shapes.iter().any(|s| {
            matches!(&s.shape, egui::Shape::Rect(r) if r.rect.contains(focused.rect.center())
                && r.stroke.width >= 2. && r.stroke.color == ctx.global_style().visuals.hyperlink_color)
        }));
        key(&ctx, &mut v, Key::Escape);
    }
}
