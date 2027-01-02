use super::*;
#[test]
fn split_search_enter_opens_the_highlighted_tab() {
    use crate::test_ui::TestContext;
    let dir = tempfile::tempdir().unwrap();
    let ctx = Context::default();
    let mut viewer = crate::tabs::recovery_tests::config(pureviewer::preferences::Store::new(
        dir.path().join("preferences.toml"),
    ))
    .viewer(&ctx, egui::ViewportId::ROOT);
    viewer.apply_tab_command(&ctx, Command::New);
    let command = Command::Manager(None);
    let mut split = Manager::new(&viewer, &command);
    viewer.open_saved(&ctx, command);
    let mut dialog = viewer.tabs.saved.take().unwrap();
    let mut opened = None;
    // egui determines repeats from the keys held in the previous frame.
    ctx.test_ui(
        egui::RawInput {
            events: vec![egui::Event::Key {
                key: Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Default::default(),
            }],
            ..Default::default()
        },
        |_| {},
    );
    for (key, repeat, pressed) in [
        (None, false, true),
        (None, false, true),
        (Some(Key::ArrowUp), false, true),
        (Some(Key::Enter), true, true),
        (Some(Key::Enter), false, false),
        (Some(Key::Enter), false, true),
    ] {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(820., 542.))),
            events: key
                .map(|key| egui::Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat,
                    modifiers: Default::default(),
                })
                .into_iter()
                .collect(),
            ..Default::default()
        };
        ctx.test_ui(input, |ui| {
            if matches!(
                split.draw(ui, ui.ctx().content_rect(), &mut dialog, &viewer),
                Step::Open
            ) {
                assert!(!repeat, "held Enter opened a second action");
                opened = Some(split.index[0]);
            }
        });
    }
    assert_eq!(opened, Some(0));
    assert_eq!(viewer.active_tab(), 1);
}

#[test]
fn edit_keeps_the_tab_list_and_groups_the_actions_with_the_field() {
    use crate::test_ui::TestContext;
    let dir = tempfile::tempdir().unwrap();
    let ctx = Context::default();
    let mut viewer = crate::tabs::recovery_tests::config(pureviewer::preferences::Store::new(
        dir.path().join("preferences.toml"),
    ))
    .viewer(&ctx, egui::ViewportId::ROOT);
    viewer.apply_tab_command(&ctx, Command::New);
    viewer.apply_tab_command(
        &ctx,
        Command::Customize(0, "Winter scenes".into(), Colors::new(true).blue),
    );
    let command = Command::Manager(Some(0));
    let mut split = Manager::new(&viewer, &command);
    viewer.open_saved(&ctx, command);
    let mut dialog = viewer.tabs.saved.take().unwrap();
    split.edit = Some(Manager::editor(&viewer, 0));
    for size in [vec2(820., 542.), vec2(920., 760.), vec2(405., 358.)] {
        let out = ctx.test_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, size)),
                ..Default::default()
            },
            |ui| {
                dialog::apply(ui);
                split.draw(ui, ui.ctx().content_rect(), &mut dialog, &viewer);
            },
        );
        let at = |s: &str| {
            out.shapes
                .iter()
                .find_map(|p| match &p.shape {
                    egui::Shape::Text(t)
                        if t.galley.text() == s
                            && p.clip_rect.contains(t.visual_bounding_rect().center()) =>
                    {
                        Some(t.visual_bounding_rect().center())
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("missing {s}"))
        };
        let field = at("Tab name");
        if size.x > 685. {
            assert!(at("Open Tabs  2").x < field.x);
            assert!(
                out.shapes
                    .iter()
                    .any(|s| matches!(&s.shape,egui::Shape::Circle(c)
                if c.center.x < field.x && c.fill.b() > c.fill.r() && c.fill.b() > c.fill.g()
                    && c.stroke.width > 0. && c.stroke.color != c.fill)),
                "tab marker disappears into the selected row"
            );
        }
        assert!((at("Save").y - field.y).abs() < 155.);
        assert!((at("Cancel").y - at("Save").y).abs() < 2.);
    }
}

#[test]
fn update_keeps_the_gallery_selected_and_shows_names_without_paths() {
    use crate::test_ui::TestContext;
    let dir = tempfile::tempdir().unwrap();
    let ctx = Context::default();
    let mut viewer = crate::tabs::recovery_tests::config(pureviewer::preferences::Store::new(
        dir.path().join("preferences.toml"),
    ))
    .viewer(&ctx, egui::ViewportId::ROOT);
    let command = Command::Manager(None);
    let mut split = Manager::new(&viewer, &command);
    viewer.open_saved(&ctx, command);
    let mut dialog = viewer.tabs.saved.take().unwrap();
    let group:PreviousTabs=serde_json::from_value(serde_json::json!({"id":1,"active":0,"skipped":0,"tabs":[{"name":"Winter scenes","inputs":{"first":"/a/long/folder","remaining":[],"depth":"Shallow","gallery":true,"sort":"Name"}}]})).unwrap();
    dialog
        .library
        .as_mut()
        .unwrap()
        .items
        .push(super::super::super::Saved {
            name: "Weekend picks".into(),
            group: group.clone(),
        });
    dialog.page = Page::Update(0, group);
    split.saved = true;
    for width in [820., 405.] {
        ctx.set_theme(if width > 685. {
            egui::Theme::Light
        } else {
            egui::Theme::Dark
        });
        let out = ctx.test_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 542.))),
                ..Default::default()
            },
            |ui| {
                dialog::apply(ui);
                split.draw(ui, ui.ctx().content_rect(), &mut dialog, &viewer);
            },
        );
        let labels: Vec<_> = out
            .shapes
            .iter()
            .filter_map(|p| match &p.shape {
                egui::Shape::Text(t) if p.clip_rect.contains(t.visual_bounding_rect().center()) => {
                    Some(t.galley.text())
                }
                _ => None,
            })
            .collect();
        if width > 685. {
            assert!(labels.contains(&"Saved Galleries  1"));
        }
        for label in [
            "›  Update Gallery",
            "Weekend picks",
            "Winter scenes",
            "Cancel",
            "Update",
        ] {
            assert!(labels.contains(&label), "{labels:?}");
        }
        assert!(!labels.iter().any(|s| s.contains("/a/long")));
    }
}

#[test]
fn cancelling_a_draft_preserves_the_inactive_selection_and_discards_only_on_request() {
    use crate::test_ui::TestContext;
    let dir = tempfile::tempdir().unwrap();
    let ctx = Context::default();
    let mut viewer = crate::tabs::recovery_tests::config(pureviewer::preferences::Store::new(
        dir.path().join("preferences.toml"),
    ))
    .viewer(&ctx, egui::ViewportId::ROOT);
    viewer.apply_tab_command(&ctx, Command::New);
    viewer.apply_tab_command(
        &ctx,
        Command::Customize(0, "Winter scenes".into(), editor::COLORS[3].1),
    );
    let command = Command::Manager(Some(0));
    let mut manager = Manager::new(&viewer, &command);
    viewer.open_saved(&ctx, command);
    let mut dialog = viewer.tabs.saved.take().unwrap();
    manager.filter[0] = "winter".into();
    assert!(manager.apply(&ctx, &mut dialog, &mut viewer, Step::Edit(0)));
    manager.edit.as_mut().unwrap().name = "Draft".into();
    assert!(manager.apply(&ctx, &mut dialog, &mut viewer, Step::Close));
    let out = ctx.test_ui(Default::default(), |ui| {
        manager.draw(ui, ui.ctx().content_rect(), &mut dialog, &viewer);
    });
    assert!(
        out.shapes
            .iter()
            .any(|s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()=="Keep Editing"))
    );
    assert!(manager.apply(&ctx, &mut dialog, &mut viewer, Step::Back));
    assert_eq!(manager.edit.as_ref().unwrap().name, "Draft");
    assert!(manager.apply(&ctx, &mut dialog, &mut viewer, Step::Form(Action::Cancel)));
    assert_eq!(manager.filter[0], "winter");
    assert_eq!(viewer.tab_title(0), "Winter scenes");
    assert_eq!(viewer.active_tab(), 1);
}

#[test]
fn renamed_gallery_stays_visible_when_its_old_name_matched_the_filter() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = Context::default();
    let store = pureviewer::preferences::Store::new(dir.path().join("preferences.toml"));
    let group:PreviousTabs=serde_json::from_value(serde_json::json!({"id":1,"active":0,"skipped":0,"tabs":[{"inputs":{"first":"/a/album","remaining":[],"depth":"Shallow","gallery":true,"sort":"Name"}}]})).unwrap();
    Library::load(&store)
        .unwrap()
        .apply(&store, Change::Save("Winter", &group, false))
        .unwrap();
    let mut viewer =
        crate::tabs::recovery_tests::config(store.clone()).viewer(&ctx, egui::ViewportId::ROOT);
    let command = Command::Manager(None);
    let mut manager = Manager::new(&viewer, &command);
    viewer.open_saved(&ctx, command);
    let mut dialog = viewer.tabs.saved.take().unwrap();
    manager.saved = true;
    manager.detail = true;
    manager.filter[1] = "winter".into();
    manager.apply(
        &ctx,
        &mut dialog,
        &mut viewer,
        Step::Form(Action::Rename(0)),
    );
    dialog.name = "Summer".into();
    manager.apply(&ctx, &mut dialog, &mut viewer, Step::Form(Action::Submit));
    assert_eq!(Library::load(&store).unwrap().items[0].name, "Summer");
    assert!(manager.filter[1].is_empty());
}

#[test]
fn closing_the_viewer_protects_the_editors_draft() {
    use crate::test_ui::TestContext;
    let dir = tempfile::tempdir().unwrap();
    let ctx = Context::default();
    let mut viewer = crate::tabs::recovery_tests::config(pureviewer::preferences::Store::new(
        dir.path().join("preferences.toml"),
    ))
    .viewer(&ctx, egui::ViewportId::ROOT);
    viewer.open_saved(&ctx, Command::EditTab(0));
    viewer
        .tabs
        .saved
        .as_mut()
        .unwrap()
        .split
        .as_mut()
        .unwrap()
        .edit
        .as_mut()
        .unwrap()
        .name = "Draft".to_owned();
    let mut input = egui::RawInput::default();
    input
        .viewports
        .get_mut(&egui::ViewportId::ROOT)
        .unwrap()
        .events
        .push(egui::ViewportEvent::Close);
    let out = ctx.test_ui(input, |_| {
        viewer.tab_input(&ctx);
    });
    assert!(
        out.viewport_output[&egui::ViewportId::ROOT]
            .commands
            .contains(&egui::ViewportCommand::CancelClose)
    );
    assert!(viewer.saved_open());
}

#[test]
fn custom_color_applies_to_the_tab_draft_only_until_save() {
    use crate::test_ui::TestContext;
    use egui::{Event, Modifiers, PointerButton};
    let dir = tempfile::tempdir().unwrap();
    let ctx = Context::default();
    let mut viewer = crate::tabs::recovery_tests::config(pureviewer::preferences::Store::new(
        dir.path().join("preferences.toml"),
    ))
    .viewer(&ctx, egui::ViewportId::ROOT);
    viewer.apply_tab_command(&ctx, Command::New);
    let initial = editor::COLORS[3].1;
    viewer.apply_tab_command(&ctx, Command::Customize(0, "Winter".into(), initial));
    let bg = viewer.background.settings().custom;
    let cmd = Command::EditTab(0);
    let mut manager = Manager::new(&viewer, &cmd);
    viewer.open_saved(&ctx, cmd);
    let mut d = viewer.tabs.saved.take().unwrap();
    let mut open = true;
    let mut frame = |events: Vec<Event>| {
        assert!(open, "an earlier action dismissed Edit Tab");
        let mut step = Step::Wait;
        let output = ctx.test_ui(
            egui::RawInput {
                events,
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(820., 542.))),
                ..Default::default()
            },
            |ui| {
                dialog::apply(ui);
                step = manager.draw(ui, ui.ctx().content_rect(), &mut d, &viewer);
            },
        );
        open = manager.apply(&ctx, &mut d, &mut viewer, step);
        if open {
            assert_eq!(viewer.tab_row(0).color, initial);
        }
        output
    };
    let locate = |out: &crate::test_ui::TestOutput, label: &str| {
        out.shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == label => {
                    Some(t.visual_bounding_rect().center())
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("missing {label}"))
    };
    let click = |pos| {
        vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            },
            Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            },
        ]
    };
    let key = |key, modifiers| Event::Key {
        key,
        modifiers,
        physical_key: None,
        pressed: true,
        repeat: false,
    };
    for cancel in [true, false] {
        frame(vec![]);
        let edit = frame(vec![]);
        frame(click(locate(&edit, "+")));
        frame(vec![]);
        let picker = frame(vec![]);
        frame(click(locate(&picker, "#C6B5FF")));
        let edited = frame(vec![
            key(Key::A, Modifiers::COMMAND),
            Event::Text("#2659BE".into()),
        ]);
        locate(&edited, "#2659BE");
        if cancel {
            frame(vec![key(Key::Escape, Modifiers::NONE)]);
        } else {
            frame(click(locate(&edited, "Apply")));
        }
    }
    let edit = frame(vec![]);
    frame(click(locate(&edit, "Save")));
    assert!(!open);
    assert_eq!(viewer.tab_row(0).color, Color32::from_rgb(38, 89, 190));
    assert_eq!(viewer.active_tab(), 1);
    assert_eq!(viewer.background.settings().custom, bg);
}

#[test]
fn renamed_tab_matches_a_stored_location_without_opening_it() {
    use crate::test_ui::TestContext;
    let dir = tempfile::tempdir().unwrap();
    let ctx = Context::default();
    let mut viewer = crate::tabs::recovery_tests::config(pureviewer::preferences::Store::new(
        dir.path().join("preferences.toml"),
    ))
    .viewer(&ctx, egui::ViewportId::ROOT);
    viewer.opening.reopen(
        crate::OpenPaths::new(
            "/Anime/Fall 2023".into(),
            vec![],
            pureviewer::discovery::Depth::Shallow,
        ),
        1,
        None,
        crate::opening::LoadTiming::OnSelection,
    );
    viewer.apply_tab_command(
        &ctx,
        Command::Customize(0, "Last train".into(), Colors::new(true).blue),
    );
    viewer.apply_tab_command(&ctx, Command::New);
    let command = Command::Manager(None);
    let mut manager = Manager::new(&viewer, &command);
    viewer.open_saved(&ctx, command);
    let mut dialog = viewer.tabs.saved.take().unwrap();
    for frame in 0..3 {
        let out = ctx.test_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(820., 542.))),
                events: if frame == 1 {
                    vec![egui::Event::Text("fALL 2023".into())]
                } else {
                    vec![]
                },
                ..Default::default()
            },
            |ui| {
                manager.draw(ui, ui.ctx().content_rect(), &mut dialog, &viewer);
            },
        );
        if frame == 2 {
            assert_eq!(manager.index[0], 0);
            for expected in [
                "Last train",
                "Unloaded",
                "Opened path",
                "/Anime/Fall 2023",
                "Contents",
                "Position",
            ] {
                assert!(
                    out.shapes.iter().any(
                        |p| matches!(&p.shape, egui::Shape::Text(t) if t.galley.text()==expected)
                    ),
                    "missing {expected}"
                );
            }
            assert_eq!(viewer.active_tab(), 1);
            assert!(out.shapes.iter().any(|p| matches!(&p.shape, egui::Shape::Text(t)
                if t.galley.text()=="Anime / Fall 2023" && t.galley.job.sections.iter().any(|s| s.format.background != Color32::TRANSPARENT))));
        }
    }
    manager.apply(&ctx, &mut dialog, &mut viewer, Step::Edit(0));
    manager.edit.as_mut().unwrap().name = "Another title".into();
    manager.apply(&ctx, &mut dialog, &mut viewer, Step::CommitEdit);
    assert_eq!(manager.filter[0], "fALL 2023");
    assert!(viewer.tab_details(0).opening.unloaded());
}

#[test]
fn matching_selected_file_leads_a_bounded_inspector() {
    use crate::test_ui::TestContext;
    let dir = tempfile::tempdir().unwrap();
    let ctx = Context::default();
    let mut viewer = crate::tabs::recovery_tests::config(pureviewer::preferences::Store::new(
        dir.path().join("preferences.toml"),
    ))
    .viewer(&ctx, egui::ViewportId::ROOT);
    let paths = crate::OpenPaths::new(
        "/Other/first.png".into(),
        (0..2000)
            .map(|i| format!("/Anime/Fall 2023/frame-{i}.png").into())
            .collect(),
        pureviewer::discovery::Depth::Shallow,
    );
    viewer.session = Ok(Some(crate::session::Session::synthetic_paths(
        paths.input_paths().cloned(),
    )));
    viewer.opening.remember_inputs(paths);
    let command = Command::Manager(None);
    let mut manager = Manager::new(&viewer, &command);
    viewer.open_saved(&ctx, command);
    let mut dialog = viewer.tabs.saved.take().unwrap();
    for query in ["", "FRAME-1999", "first.PNG", "2023/frame-1999", ""] {
        manager.filter[0] = query.into();
        let out = ctx.test_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(820., 542.))),
                ..Default::default()
            },
            |ui| {
                manager.draw(ui, ui.ctx().content_rect(), &mut dialog, &viewer);
            },
        );
        let labels: Vec<_> = out
            .shapes
            .iter()
            .filter_map(|p| match &p.shape {
                egui::Shape::Text(t) => Some(t.galley.text()),
                _ => None,
            })
            .collect();
        assert!(labels.len() < 100, "rendered {} labels", labels.len());
        if query.is_empty() {
            assert!(labels.contains(&"2001 files from 2 folders"), "{labels:?}");
        } else if query == "first.PNG" {
            assert!(labels.contains(&"first.png"), "{labels:?}");
        } else {
            assert!(labels.contains(&"2000 selected files"), "{labels:?}");
            assert!(
                labels.iter().any(|label| label.ends_with("frame-1999.png")),
                "{labels:?}"
            );
            assert_eq!(
                labels
                    .iter()
                    .find(|s| **s == "/Other" || **s == "/Anime/Fall 2023"),
                Some(&"/Anime/Fall 2023")
            );
        }
    }
}

#[test]
fn recursive_matches_follow_discovery_and_refresh_without_promoting_selected_files() {
    use crate::test_ui::TestContext;
    let dir = tempfile::tempdir().unwrap();
    let ctx = Context::default();
    let mut viewer = crate::tabs::recovery_tests::config(pureviewer::preferences::Store::new(
        dir.path().join("preferences.toml"),
    ))
    .viewer(&ctx, egui::ViewportId::ROOT);
    let root = dir.path().join("Anime");
    std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join("cover.png"), b"image").unwrap();
    let paths = crate::OpenPaths::new(
        root.clone(),
        vec![root.join("Selected/pick.png")],
        pureviewer::discovery::Depth::Recursive,
    );
    viewer.opening.remember_inputs(paths.clone());
    let mut roots = None;
    viewer.session = paths.discover(&false.into(), None, None, |progress| {
        if let crate::session::DiscoveryProgress::Watch(r) = progress {
            roots = Some(r)
        }
    });
    let roots = roots.unwrap();
    viewer.opening.silent_folders(roots.clone(), None);
    let session = viewer.session.as_mut().unwrap().as_mut().unwrap();
    session.enable_roots(roots.clone());
    let command = Command::Manager(None);
    let mut manager = Manager::new(&viewer, &command);
    viewer.open_saved(&ctx, command);
    let mut dialog = viewer.tabs.saved.take().unwrap();
    let file = root.join("Fall 2023/frame.png");
    for step in 0..4 {
        let session = viewer.session.as_mut().unwrap().as_mut().unwrap();
        if step == 1 {
            session.arrive_in_group(&file, &root, &roots);
        }
        if step == 2 {
            session.remove_in_group(&file, &root, &roots).unwrap();
        }
        manager.filter[0] = if step == 3 { "Selected" } else { "FALL 2023" }.into();
        let out = ctx.test_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(820., 542.))),
                ..Default::default()
            },
            |ui| {
                manager.draw(ui, ui.ctx().content_rect(), &mut dialog, &viewer);
            },
        );
        let has = |label: &str| {
            out.shapes
                .iter()
                .any(|p| matches!(&p.shape,egui::Shape::Text(t) if t.galley.text()==label))
        };
        assert_eq!(has("Loaded subfolder"), step == 1);
        assert_eq!(has("No matches."), step == 0 || step == 2);
        if step == 1 {
            assert!(has("Recursive folder"));
            assert!(has("Anime / Fall 2023"));
        }
        if step == 3 {
            assert!(has("1 selected file"));
        }
    }
}

#[cfg(target_os = "macos")]
#[test]
fn narrow_location_row_renders_mixed_scripts_with_file_info_off() {
    use crate::test_ui::TestContext;
    let dir = tempfile::tempdir().unwrap();
    let ctx = Context::default();
    let mut viewer = crate::tabs::recovery_tests::config(pureviewer::preferences::Store::new(
        dir.path().join("preferences.toml"),
    ))
    .viewer(&ctx, egui::ViewportId::ROOT);
    assert!(!viewer.show_file_info);
    viewer.opening.remember_inputs(crate::OpenPaths::new(
        "/été/東京한".into(),
        vec![],
        pureviewer::discovery::Depth::Shallow,
    ));
    let command = Command::Manager(None);
    let mut manager = Manager::new(&viewer, &command);
    viewer.open_saved(&ctx, command);
    let mut dialog = viewer.tabs.saved.take().unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    loop {
        let out = ctx.test_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(405., 358.))),
                ..Default::default()
            },
            |ui| {
                manager.draw(ui, ui.ctx().content_rect(), &mut dialog, &viewer);
            },
        );
        let row = out
            .shapes
            .iter()
            .find_map(|p| match &p.shape {
                egui::Shape::Text(t) if t.galley.text() == "été / 東京한" => Some(t),
                _ => None,
            })
            .unwrap();
        let font = &row.galley.job.sections[0].format.font_id;
        if ctx.fonts_mut(|f| "été東京한".chars().all(|c| f.has_glyph(font, c))) {
            assert!(
                row.galley.rows[0]
                    .glyphs
                    .iter()
                    .filter(|g| !g.chr.is_whitespace())
                    .all(|g| g.uv_rect.size.y > 0.)
            );
            break;
        }
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

#[test]
fn tabs_without_stored_paths_keep_their_contents_summary() {
    use crate::test_ui::TestContext;
    let dir = tempfile::tempdir().unwrap();
    let ctx = Context::default();
    let mut viewer = crate::tabs::recovery_tests::config(pureviewer::preferences::Store::new(
        dir.path().join("preferences.toml"),
    ))
    .viewer(&ctx, egui::ViewportId::ROOT);
    viewer.session = Ok(Some(crate::session::Session::single_file(
        "piped.png".into(),
    )));
    viewer.apply_tab_command(&ctx, Command::New);
    let command = Command::Manager(None);
    let mut manager = Manager::new(&viewer, &command);
    viewer.open_saved(&ctx, command);
    let mut dialog = viewer.tabs.saved.take().unwrap();
    let frame = ctx.test_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(405., 358.))),
            ..Default::default()
        },
        |ui| {
            manager.draw(ui, ui.ctx().content_rect(), &mut dialog, &viewer);
        },
    );
    for expected in ["Current", "Empty", "1 image"] {
        assert!(
            frame
                .shapes
                .iter()
                .any(|p| matches!(&p.shape,egui::Shape::Text(t) if t.galley.text()==expected)),
            "missing {expected}"
        );
    }
}
