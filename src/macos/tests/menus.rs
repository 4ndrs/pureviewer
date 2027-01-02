use super::super::menus;
use super::*;

#[test]
fn empty_window_offers_new_tab_and_distinguishes_last_close() {
    let ctx = egui::Context::default();
    let mut windows = app(&ctx, None, None);
    draw(&ctx, &mut windows, false);
    let menu = menus::items(windows.root.as_ref().unwrap(), &ctx);
    let file: Vec<_> = menu
        .iter()
        .filter(|row| row.menu == "File" && row.enabled())
        .map(|row| (row.title.as_ref(), row.hint.as_ref()))
        .collect();
    assert!(file.contains(&("New Tab", "⌘T")));
    assert!(file.contains(&("Tab Manager…", "⌘⇧K")));
    assert!(file.contains(&("Saved Galleries…", "⌘K")));
    assert!(file.contains(&("Close Last Tab and Window", "⌘W")));
    assert!(file.contains(&("Close Window", "Q")));
    assert!(
        !file
            .iter()
            .any(|(title, _)| matches!(*title, "Refresh" | "Save All Tabs…"))
    );
}

#[test]
fn file_menu_opens_folder_options_without_claiming_the_direct_shortcut() {
    let ctx = egui::Context::default();
    let mut windows = app(&ctx, None, None);
    let frame =
        |windows: &mut Windows| ctx.test_ui(focused(ViewportId::ROOT), |ui| run(windows, ui));
    frame(&mut windows);
    let viewer = windows.root.as_ref().unwrap();
    let items = menus::items(viewer, &ctx);
    let folders: Vec<_> = items
        .iter()
        .filter(|row| row.menu == "File" && row.title.starts_with("Open Folder"))
        .map(|row| (row.title.as_ref(), row.hint.as_ref()))
        .collect();
    assert_eq!(folders, [("Open Folder…", "")]);
    click(&ctx, viewer, "Open Folder…");
    frame(&mut windows);
    frame(&mut windows);
    let output = frame(&mut windows);
    assert!(
        output
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == "Max depth"))
    );
    assert!(!windows.root.as_ref().unwrap().picker.is_open());
}

#[test]
fn file_menu_enables_add_only_for_reusable_inputs() {
    let ctx = egui::Context::default();
    let path = std::fs::canonicalize("tests/images/red.png").unwrap();
    let mut windows = app(&ctx, Some(Session::single_file(path.clone())), None);
    let viewer = windows.root.as_mut().unwrap();
    for reusable in [false, true] {
        if reusable {
            viewer
                .opening
                .remember_inputs(OpenPaths::new(path.clone(), vec![], Depth::Shallow));
        }
        let entries = menus::items(viewer, &ctx);
        for title in ["Add Files…", "Add Folders…"] {
            assert_eq!(
                entries
                    .iter()
                    .any(|row| row.menu == "File" && row.title == title && row.enabled()),
                reusable,
                "{title}"
            );
        }
    }
}

fn focused(id: ViewportId) -> egui::RawInput {
    let mut input = egui::RawInput {
        viewport_id: id,
        ..Default::default()
    };
    input.viewports.entry(id).or_default().focused = Some(true);
    input
}

fn click(ctx: &egui::Context, viewer: &Viewer, title: &str) {
    let entries = menus::items(viewer, ctx);
    let index = entries
        .iter()
        .position(|row| row.title == title && row.enabled())
        .unwrap_or_else(|| panic!("missing {title}"));
    menus::pureviewer_menu_clicked(index);
}

#[test]
fn new_tab_click_only_runs_once_in_the_focused_finder_window() {
    let ctx = egui::Context::default();
    let mut windows = app(
        &ctx,
        Some(Session::single_file("tests/images/red.png".into())),
        None,
    );
    open("tests/images/corners-rotate.png");
    let root = ctx.test_ui(focused(ViewportId::ROOT), |ui| run(&mut windows, ui));
    let child = &windows.children[0];
    let id = child.id;
    let cb = root.viewport_output[&id].viewport_ui_cb.as_ref().unwrap();
    ctx.test_ui(focused(id), |ui| cb(ui));
    click(
        &ctx,
        child.viewer.lock().unwrap().as_ref().unwrap(),
        "New Tab",
    );
    let mut other = focused(ViewportId::ROOT);
    other.viewports.get_mut(&ViewportId::ROOT).unwrap().focused = Some(false);
    ctx.test_ui(other, |ui| run(&mut windows, ui));
    for _ in 0..2 {
        ctx.test_ui(focused(id), |ui| cb(ui));
    }
    assert_eq!(windows.root.as_ref().unwrap().tab_count(), 1);
    let child = windows.children[0].viewer.lock().unwrap();
    let child = child.as_ref().unwrap();
    assert_eq!(child.tab_count(), 2);
    assert!(child.empty_prompt());
    assert!(
        menus::items(child, &ctx)
            .iter()
            .any(|row| row.title == "Close Tab" && row.enabled())
    );
}

#[test]
fn pending_picker_blocks_a_queued_command_and_all_viewer_items() {
    let ctx = egui::Context::default();
    let mut windows = app(&ctx, None, None);
    ctx.test_ui(focused(ViewportId::ROOT), |ui| run(&mut windows, ui));
    let viewer = windows.root.as_mut().unwrap();
    click(&ctx, viewer, "New Tab");
    ctx.test_ui(focused(ViewportId::ROOT), |ui| {
        viewer
            .picker
            .update(ui.ctx(), Some(crate::empty::Action::File), |_| {
                std::future::pending()
            });
        viewer.draw(ui, None);
    });
    assert!(viewer.picker.is_open());
    assert_eq!(viewer.tab_count(), 1);
    assert!(!menus::items(viewer, &ctx).iter().any(|row| row.enabled()));
}

#[test]
fn image_menu_tracks_zoom_and_offers_only_applicable_shortcuts() {
    let ctx = egui::Context::default();
    let mut windows = app(
        &ctx,
        Some(Session::single_file("tests/images/red.png".into())),
        None,
    );
    let draw =
        |windows: &mut Windows| ctx.test_ui(focused(ViewportId::ROOT), |ui| run(windows, ui));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while !draw(&mut windows)
        .shapes
        .iter()
        .any(|s| matches!(s.shape, egui::Shape::Mesh(_)))
    {
        assert!(std::time::Instant::now() < deadline);
    }
    let entries = menus::items(windows.root.as_ref().unwrap(), &ctx);
    let mut names = entries.iter().map(|row| row.menu).collect::<Vec<_>>();
    names.dedup();
    assert_eq!(
        names,
        ["PureViewer", "File", "Edit", "View", "Go", "Window"]
    );
    let active = |title: &str| {
        entries
            .iter()
            .any(|row| row.title == title && row.enabled())
    };
    for name in [
        "Copy Image",
        "Show Gallery",
        "Show File Info",
        "Rotate Left",
        "Fit to Window",
        "Zoom In",
        "Black",
        "Enter Full Screen",
        "Always on Top",
    ] {
        assert!(active(name), "{name}");
    }
    for name in [
        "Pause",
        "Previous Image",
        "Next Image",
        "Find in Gallery…",
        "Larger Thumbnails",
        "Previous Tab",
        "Next Tab",
    ] {
        assert!(!active(name), "{name}");
    }
    assert!(
        entries
            .iter()
            .any(|row| row.title == "Fit to Window" && row.checked)
    );
    click(&ctx, windows.root.as_ref().unwrap(), "Actual Size");
    draw(&mut windows);
    let entries = menus::items(windows.root.as_ref().unwrap(), &ctx);
    assert!(
        entries
            .iter()
            .any(|row| row.title == "Actual Size" && row.checked)
    );
    assert!(
        !entries
            .iter()
            .any(|row| row.title == "Fit to Window" && row.checked)
    );
}

#[test]
fn recent_menu_only_lists_basenames_and_hides_them_on_disable() {
    let dir = tempfile::tempdir().unwrap();
    let store = pureviewer::preferences::Store::new(dir.path().join("preferences.toml"));
    let path = dir.path().join("Example.png");
    std::fs::copy("tests/images/red.png", &path).unwrap();
    store.set_history(true).unwrap();
    store
        .record_recent(store.history().unwrap().generation, &path)
        .unwrap();
    let ctx = egui::Context::default();
    let mut windows = app(&ctx, None, None);
    windows.config.store = Some(store.clone());
    windows.root = Some(windows.config.viewer(&ctx, ViewportId::ROOT));
    ctx.test_ui(focused(ViewportId::ROOT), |ui| run(&mut windows, ui));
    let menu = menus::items(windows.root.as_ref().unwrap(), &ctx);
    assert!(
        menu.iter()
            .any(|row| row.group == "Recent Images" && row.title == "Example.png" && row.enabled())
    );
    assert!(menu.iter().all(|row| !row.title.contains('/')));
    click(
        &ctx,
        windows.root.as_ref().unwrap(),
        "Remember Recent Images",
    );
    ctx.test_ui(focused(ViewportId::ROOT), |ui| run(&mut windows, ui));
    let menu = menus::items(windows.root.as_ref().unwrap(), &ctx);
    assert!(menu.iter().all(|row| !row.title.contains("Example.png")));
    windows.on_exit(None);
    assert!(!store.history().unwrap().enabled);
}

#[test]
fn fullscreen_click_cancels_the_held_f_release() {
    let ctx = egui::Context::default();
    let mut windows = app(&ctx, None, None);
    let frame = |windows: &mut Windows, pressed: Option<bool>| {
        let mut input = focused(ViewportId::ROOT);
        if let Some(pressed) = pressed {
            input.events.push(egui::Event::Key {
                key: egui::Key::F,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            });
        }
        let out = ctx.test_ui(input, |ui| run(windows, ui));
        out.viewport_output[&ViewportId::ROOT]
            .commands
            .iter()
            .filter(|command| matches!(command, ViewportCommand::Fullscreen(_)))
            .count()
    };
    assert_eq!(frame(&mut windows, Some(true)), 0);
    click(&ctx, windows.root.as_ref().unwrap(), "Enter Full Screen");
    assert_eq!(frame(&mut windows, None), 1);
    assert_eq!(frame(&mut windows, Some(false)), 0);
}

#[test]
fn closing_the_active_tab_discards_its_queued_menu_action_even_at_the_same_index() {
    let ctx = egui::Context::default();
    let mut windows = app(&ctx, None, None);
    let frame = |windows: &mut Windows, key: Option<egui::Key>| {
        let mut input = focused(ViewportId::ROOT);
        if let Some(key) = key {
            input.events.push(egui::Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::COMMAND | egui::Modifiers::MAC_CMD,
            });
        }
        ctx.test_ui(input, |ui| run(windows, ui));
    };
    frame(&mut windows, Some(egui::Key::T));
    click(&ctx, windows.root.as_ref().unwrap(), "Previous Tab");
    frame(&mut windows, None);
    let viewer = windows.root.as_ref().unwrap();
    assert_eq!(viewer.active_tab(), 0);
    assert_eq!(viewer.tab_count(), 2);
    click(&ctx, viewer, "Open Folder…");
    frame(&mut windows, Some(egui::Key::W));
    let viewer = windows.root.as_ref().unwrap();
    assert_eq!(viewer.active_tab(), 0);
    assert_eq!(viewer.tab_count(), 1);
    assert!(!viewer.menu.is_open());
}

#[test]
fn gallery_menu_switches_plus_to_thumbnails_and_does_not_intercept_search_text() {
    let ctx = egui::Context::default();
    let mut windows = app(
        &ctx,
        Some(Session::single_file("tests/images/red.png".into())),
        None,
    );
    let frame = |windows: &mut Windows, events| {
        let mut input = focused(ViewportId::ROOT);
        input.events = events;
        ctx.test_ui(input, |ui| run(windows, ui))
    };
    frame(&mut windows, vec![]);
    click(&ctx, windows.root.as_ref().unwrap(), "Show Gallery");
    frame(&mut windows, vec![]);
    frame(&mut windows, vec![]);
    let viewer = windows.root.as_ref().unwrap();
    let items = menus::items(viewer, &ctx);
    let plus: Vec<_> = items
        .iter()
        .filter(|row| row.hint == "+" && row.enabled())
        .map(|row| row.title.as_ref())
        .collect();
    assert_eq!(plus, ["Larger Thumbnails"]);
    click(&ctx, viewer, "Find in Gallery…");
    frame(&mut windows, vec![]);
    frame(&mut windows, vec![]);
    let out = frame(&mut windows, vec![egui::Event::Text("q".into())]);
    assert!(ctx.text_edit_focused());
    assert!(
        !out.viewport_output[&ViewportId::ROOT]
            .commands
            .contains(&ViewportCommand::Close)
    );
    let available: Vec<_> = menus::items(windows.root.as_ref().unwrap(), &ctx)
        .into_iter()
        .filter(|row| row.enabled())
        .map(|row| row.title)
        .collect();
    assert_eq!(available, ["Show Tabs"]);
    click(&ctx, windows.root.as_ref().unwrap(), "Show Tabs");
    frame(&mut windows, vec![]);
    assert!(!ctx.text_edit_focused());
}

#[test]
fn refocusing_a_viewer_does_not_restore_history_disabled_in_another_window() {
    let dir = tempfile::tempdir().unwrap();
    let store = pureviewer::preferences::Store::new(dir.path().join("preferences.toml"));
    let path = dir.path().join("Private.png");
    store.set_history(true).unwrap();
    store
        .record_recent(store.history().unwrap().generation, &path)
        .unwrap();
    let ctx = egui::Context::default();
    let mut windows = app(&ctx, None, None);
    windows.config.store = Some(store.clone());
    windows.root = Some(windows.config.viewer(&ctx, ViewportId::ROOT));
    store.set_history(false).unwrap();
    let mut input = focused(ViewportId::ROOT);
    input.events.push(egui::Event::WindowFocused(true));
    ctx.test_ui(input, |ui| run(&mut windows, ui));
    let menu = menus::items(windows.root.as_ref().unwrap(), &ctx);
    assert!(!menu.iter().any(|row| row.title == "Private.png"));
}

#[test]
fn gallery_file_info_is_disabled_during_discovery() {
    let ctx = egui::Context::default();
    let (reader, _producer) = std::os::unix::net::UnixStream::pair().unwrap();
    let stream = PathStream::start(&ctx, b'\n', move || std::io::BufReader::new(reader));
    let mut windows = app(
        &ctx,
        Some(Session::single_file("tests/images/red.png".into())),
        Some(stream),
    );
    let viewer = windows.root.as_mut().unwrap();
    viewer.gallery.visible = true;
    ctx.test_ui(focused(ViewportId::ROOT), |ui| viewer.draw(ui, None));
    assert!(
        menus::items(viewer, &ctx)
            .iter()
            .any(|row| row.title == "Show File Info" && !row.enabled())
    );
}

#[test]
fn two_rotation_clicks_before_a_repaint_turn_the_same_image_twice() {
    let ctx = egui::Context::default();
    let mut windows = app(
        &ctx,
        Some(Session::single_file("tests/images/red.png".into())),
        None,
    );
    let viewer = windows.root.as_mut().unwrap();
    let frame =
        |viewer: &mut Viewer| ctx.test_ui(focused(ViewportId::ROOT), |ui| viewer.draw(ui, None));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while !frame(viewer)
        .shapes
        .iter()
        .any(|s| matches!(s.shape, egui::Shape::Mesh(_)))
    {
        assert!(std::time::Instant::now() < deadline);
    }
    click(&ctx, viewer, "Rotate Right");
    click(&ctx, viewer, "Rotate Right");
    for _ in 0..3 {
        frame(viewer);
    }
    assert_eq!(
        viewer
            .session
            .as_ref()
            .unwrap()
            .as_ref()
            .unwrap()
            .rotation()
            .clockwise_turns(),
        2
    );
}

#[test]
fn show_gallery_click_works_with_a_focused_non_text_control() {
    let ctx = egui::Context::default();
    let mut windows = app(
        &ctx,
        Some(Session::single_file("tests/images/red.png".into())),
        None,
    );
    let viewer = windows.root.as_mut().unwrap();
    ctx.test_ui(focused(ViewportId::ROOT), |ui| viewer.draw(ui, None));
    click(&ctx, viewer, "Show Gallery");
    ctx.test_ui(focused(ViewportId::ROOT), |ui| {
        ui.button("Snapshot").request_focus();
        assert!(ctx.egui_wants_keyboard_input());
        viewer.draw(ui, None);
    });
    assert!(viewer.gallery.visible);
}

#[test]
fn recent_click_retries_a_busy_history_without_blocking_the_viewer() {
    let dir = tempfile::tempdir().unwrap();
    let store = pureviewer::preferences::Store::new(dir.path().join("preferences.toml"));
    let path = dir.path().join("Example.png");
    std::fs::copy("tests/images/red.png", &path).unwrap();
    store
        .record_recent(store.history().unwrap().generation, &path)
        .unwrap();
    let ctx = egui::Context::default();
    let mut windows = app(&ctx, None, None);
    windows.config.store = Some(store.clone());
    windows.root = Some(windows.config.viewer(&ctx, ViewportId::ROOT));
    let frame =
        |windows: &mut Windows| ctx.test_ui(focused(ViewportId::ROOT), |ui| run(windows, ui));
    frame(&mut windows);
    click(&ctx, windows.root.as_ref().unwrap(), "Example.png");
    store
        .with_history_enabled(|| {
            frame(&mut windows);
            assert!(windows.root.as_ref().unwrap().empty_prompt());
            Ok(())
        })
        .unwrap();
    frame(&mut windows);
    assert_eq!(
        windows.root.as_ref().unwrap().opening.name.as_deref(),
        Some("Example.png")
    );
}

#[test]
fn save_all_tabs_skips_non_utf8_inputs_like_saved_galleries() {
    use std::os::unix::ffi::OsStringExt;
    let ctx = egui::Context::default();
    let mut windows = app(&ctx, None, None);
    let viewer = windows.root.as_mut().unwrap();
    let path = std::ffi::OsString::from_vec(vec![0xff]).into();
    viewer.replace_collection(&ctx, OpenPaths::new(path, vec![], Depth::Shallow));
    assert!(
        menus::items(viewer, &ctx)
            .iter()
            .any(|row| row.title == "Save All Tabs…" && !row.enabled())
    );
    viewer.replace_collection(
        &ctx,
        OpenPaths::new("tests/images/red.png".into(), vec![], Depth::Shallow),
    );
    assert!(
        menus::items(viewer, &ctx)
            .iter()
            .any(|row| row.title == "Save All Tabs…" && row.enabled())
    );
}

#[test]
fn customized_hints_do_not_remap_native_menu_commands() {
    let ctx = egui::Context::default();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    std::fs::write(
        &path,
        "[shortcuts]\nnext_image = ['N']\nprevious_image = ['Right']\nsettings = []\nnew_tab = ['T']\nnext_tab = ['P']\nclose_tab = []",
    )
    .unwrap();
    let session =
        Session::synthetic_paths(["a", "b", "c"].map(std::path::PathBuf::from).into_iter());
    let mut windows = app(&ctx, Some(session), None);
    let viewer = windows.root.as_mut().unwrap();
    viewer.shortcuts = pureviewer::preferences::Store::new(path)
        .read()
        .unwrap()
        .shortcuts;
    let draw =
        |windows: &mut Windows| ctx.test_ui(focused(ViewportId::ROOT), |ui| run(windows, ui));
    draw(&mut windows);
    let viewer = windows.root.as_ref().unwrap();
    let entries = menus::items(viewer, &ctx);
    assert!(
        entries
            .iter()
            .any(|row| row.title == "Next Image" && row.hint == "N")
    );
    assert!(
        entries
            .iter()
            .any(|row| row.title == "Settings…" && row.hint.is_empty())
    );
    for (title, hint) in [
        ("New Tab", "T"),
        ("Next Tab", "P"),
        ("Previous Tab", "⌃⇧⇥"),
        ("Close Last Tab and Window", ""),
    ] {
        assert!(
            entries
                .iter()
                .any(|row| row.title == title && row.hint == hint),
            "{title}"
        );
    }
    click(&ctx, viewer, "Next Image");
    draw(&mut windows);
    let viewer = windows.root.as_ref().unwrap();
    assert_eq!(
        viewer.session.as_ref().unwrap().as_ref().unwrap().index(),
        1
    );
}

#[test]
fn gallery_find_menu_works_once_with_changed_or_cleared_shortcuts() {
    use pureviewer::shortcuts::{Action, Chord};
    for binding in [
        Some(Chord::new(egui::Key::L, egui::Modifiers::COMMAND)),
        None,
    ] {
        let ctx = egui::Context::default();
        let mut windows = app(
            &ctx,
            Some(Session::single_file("tests/images/red.png".into())),
            None,
        );
        let viewer = windows.root.as_mut().unwrap();
        viewer.gallery.visible = true;
        viewer
            .shortcuts
            .edit(Action::Search, Some(1), None)
            .unwrap();
        viewer
            .shortcuts
            .edit(Action::Search, Some(0), binding)
            .unwrap();
        viewer
            .shortcuts
            .edit(
                Action::Settings,
                Some(0),
                Some(Chord::new(egui::Key::N, egui::Modifiers::NONE)),
            )
            .unwrap();
        viewer
            .shortcuts
            .edit(
                Action::CloseTab,
                Some(0),
                Some(Chord::new(egui::Key::W, egui::Modifiers::NONE)),
            )
            .unwrap();
        let frame = |windows: &mut Windows, events| {
            let mut input = focused(ViewportId::ROOT);
            input.events = events;
            ctx.test_ui(input, |ui| run(windows, ui))
        };
        frame(&mut windows, vec![]);
        let viewer = windows.root.as_ref().unwrap();
        let rows = menus::items(viewer, &ctx);
        let find = rows
            .iter()
            .find(|row| row.title == "Find in Gallery…")
            .unwrap();
        assert_eq!(find.hint, if binding.is_some() { "⌘L" } else { "" });
        click(&ctx, viewer, "Find in Gallery…");
        frame(
            &mut windows,
            vec![
                egui::Event::Text("/".into()),
                egui::Event::Key {
                    key: egui::Key::N,
                    physical_key: Some(egui::Key::N),
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::Text("n".into()),
                egui::Event::Key {
                    key: egui::Key::W,
                    physical_key: Some(egui::Key::W),
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::Text("w".into()),
            ],
        );
        assert!(ctx.text_edit_focused());
        let output = frame(&mut windows, vec![]);
        assert!(
            output
                .shapes
                .iter()
                .any(|s| { matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == "/nw") })
        );
        frame(
            &mut windows,
            vec![egui::Event::Key {
                key: egui::Key::ArrowDown,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        frame(&mut windows, vec![]);
        assert!(!ctx.text_edit_focused());
    }
}

#[test]
fn gallery_find_menu_precedes_a_thumbnail_click_in_the_same_batch() {
    let ctx = egui::Context::default();
    let session =
        Session::synthetic_paths(["a", "b", "c"].map(std::path::PathBuf::from).into_iter());
    let mut windows = app(&ctx, Some(session), None);
    windows.root.as_mut().unwrap().gallery.visible = true;
    let frame = |windows: &mut Windows, events| {
        let mut input = focused(ViewportId::ROOT);
        input.screen_rect = Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(512., 300.),
        ));
        input.events = events;
        ctx.test_ui(input, |ui| run(windows, ui))
    };
    frame(&mut windows, vec![]);
    click(&ctx, windows.root.as_ref().unwrap(), "Find in Gallery…");
    frame(&mut windows, vec![]);
    frame(
        &mut windows,
        vec![egui::Event::Key {
            key: egui::Key::ArrowDown,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
    );
    frame(&mut windows, vec![]);
    assert!(!ctx.text_edit_focused());
    click(&ctx, windows.root.as_ref().unwrap(), "Find in Gallery…");
    let thumbnail = [true, false].map(|pressed| egui::Event::PointerButton {
        pos: egui::pos2(350., 100.),
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    });
    frame(&mut windows, thumbnail.to_vec());
    let viewer = windows.root.as_ref().unwrap();
    assert!(viewer.gallery.visible);
    assert_eq!(
        viewer.session.as_ref().unwrap().as_ref().unwrap().index(),
        1
    );
}

#[test]
fn window_menu_shows_the_current_shortcuts_for_tab_positions() {
    use pureviewer::shortcuts::{Action, Chord};
    let ctx = egui::Context::default();
    let mut windows = app(&ctx, None, None);
    let viewer = windows.root.as_mut().unwrap();
    let hints = |viewer: &Viewer| {
        menus::items(viewer, &ctx)
            .into_iter()
            .filter(|item| item.group == "Tabs")
            .map(|item| item.hint.into_owned())
            .collect::<Vec<_>>()
    };
    viewer.apply_tab_command(&ctx, crate::tabs::Command::New);
    assert_eq!(hints(viewer), ["⌘1", "⌘2"]);
    viewer.shortcuts.edit(Action::Tab2, Some(0), None).unwrap();
    viewer
        .shortcuts
        .edit(
            Action::LastTab,
            Some(0),
            Some(Chord::new(egui::Key::B, egui::Modifiers::NONE)),
        )
        .unwrap();
    assert_eq!(hints(viewer), ["⌘1", "B"]);
    for _ in 2..10 {
        viewer.apply_tab_command(&ctx, crate::tabs::Command::New);
    }
    assert_eq!(
        hints(viewer),
        ["⌘1", "", "⌘3", "⌘4", "⌘5", "⌘6", "⌘7", "⌘8", "", "B"]
    );
}

#[test]
fn reopen_closed_tab_menu_tracks_the_focused_windows_history() {
    let ctx = egui::Context::default();
    let mut windows = app(&ctx, None, None);
    let frame =
        |windows: &mut Windows| ctx.test_ui(focused(ViewportId::ROOT), |ui| run(windows, ui));
    frame(&mut windows);
    let enabled = |windows: &Windows| {
        let entries = menus::items(windows.root.as_ref().unwrap(), &ctx);
        let row = entries
            .iter()
            .find(|r| r.menu == "File" && r.title == "Reopen Closed Tab")
            .unwrap();
        assert_eq!(row.hint, "⇧⌘T");
        row.enabled()
    };
    assert!(!enabled(&windows));
    for action in ["New Tab", "Close Tab"] {
        click(&ctx, windows.root.as_ref().unwrap(), action);
        frame(&mut windows);
    }
    assert!(enabled(&windows));
    click(&ctx, windows.root.as_ref().unwrap(), "Reopen Closed Tab");
    frame(&mut windows);
    assert_eq!(windows.root.as_ref().unwrap().tab_count(), 2);
    assert!(!enabled(&windows));
}
