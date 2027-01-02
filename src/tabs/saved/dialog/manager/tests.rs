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
                dialog::apply(ui);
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
                if t.galley.text()=="Anime / Fall 2023" && p.clip_rect.expand(1.).contains_rect(t.visual_bounding_rect()) && t.galley.job.sections.iter().any(|s| s.format.background != Color32::TRANSPARENT))));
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
    std::fs::create_dir(dir.path().join("Selected")).unwrap();
    std::fs::write(dir.path().join("Selected/pick.png"), b"image").unwrap();
    let paths = crate::OpenPaths::new(
        root.clone(),
        vec![dir.path().join("Selected/pick.png")],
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
fn location_row_renders_mixed_scripts_with_file_info_off() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = Context::default();
    let mut viewer = crate::tabs::recovery_tests::config(pureviewer::preferences::Store::new(
        dir.path().join("preferences.toml"),
    ))
    .viewer(&ctx, egui::ViewportId::ROOT);
    assert!(!viewer.show_file_info);
    viewer.opening.remember_inputs(crate::OpenPaths::new(
        "/A very long collection of backgrounds/été東京한/very long photography archive/illustrations".into(),
        vec![],
        pureviewer::discovery::Depth::Shallow,
    ));
    let command = Command::Manager(None);
    let mut manager = Manager::new(&viewer, &command);
    viewer.open_saved(&ctx, command);
    let mut dialog = viewer.tabs.saved.take().unwrap();
    manager.filter[0] = "été東京한".into();
    for width in [405., 820.] {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        loop {
            let frame = manager_frame(&ctx, &viewer, &mut manager, &mut dialog, width, vec![]);
            let (row, clip) = frame
                .shapes
                .iter()
                .find_map(|p| match &p.shape {
                    egui::Shape::Text(t)
                        if t.galley.text().contains("été東京한")
                            && t.galley.text().contains('…')
                            && t.pos.x < 110. =>
                    {
                        Some((t, p.clip_rect))
                    }
                    _ => None,
                })
                .expect("mixed-script match in sidebar");
            let font = &row.galley.job.sections[0].format.font_id;
            if ctx.fonts_mut(|f| "été東京한".chars().all(|c| f.has_glyph(font, c))) {
                assert!(
                    row.galley
                        .job
                        .sections
                        .iter()
                        .any(|s| s.format.background != Color32::TRANSPARENT)
                );
                let line = &row.galley.rows[0];
                for glyph in line.glyphs.iter().filter(|g| "été東京한".contains(g.chr)) {
                    assert!(glyph.uv_rect.size.y > 0.);
                    let start = glyph.first_vertex as usize;
                    for v in &line.visuals.mesh.vertices[start..start + 4] {
                        assert!(
                            clip.expand(1.)
                                .contains(row.pos + line.pos.to_vec2() + v.pos.to_vec2())
                        );
                    }
                }
                assert!(
                    row.visual_bounding_rect().right() < visible(&frame, "Path").unwrap().x - 10.
                );
                break;
            }
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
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

#[test]
fn wide_quick_edit_discard_shows_only_confirmation() {
    use crate::test_ui::TestContext;
    let dir = tempfile::tempdir().unwrap();
    let ctx = Context::default();
    let mut viewer = crate::tabs::recovery_tests::config(pureviewer::preferences::Store::new(
        dir.path().join("preferences.toml"),
    ))
    .viewer(&ctx, egui::ViewportId::ROOT);
    let command = Command::EditTab(0);
    let mut manager = Manager::new(&viewer, &command);
    viewer.open_saved(&ctx, command);
    let mut dialog = viewer.tabs.saved.take().unwrap();
    manager.edit.as_mut().unwrap().name = "Draft".into();
    assert!(manager.apply(&ctx, &mut dialog, &mut viewer, Step::Close));
    let frame = ctx.test_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(820., 542.))),
            ..Default::default()
        },
        |ui| {
            dialog::apply(ui);
            manager.draw(ui, ui.ctx().content_rect(), &mut dialog, &viewer);
        },
    );
    let has = |label: &str| {
        frame
            .shapes
            .iter()
            .any(|p| matches!(&p.shape,egui::Shape::Text(t) if t.galley.text()==label))
    };
    assert!(has("Keep Editing") && !has("Open Tabs  1"));
    assert!(!manager.apply(&ctx, &mut dialog, &mut viewer, Step::Discard));
}

fn manager_frame(
    ctx: &Context,
    viewer: &Viewer,
    manager: &mut Manager,
    dialog: &mut Dialog,
    width: f32,
    events: Vec<egui::Event>,
) -> crate::test_ui::TestOutput {
    use crate::test_ui::TestContext;
    ctx.test_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 720.))),
            events,
            ..Default::default()
        },
        |ui| {
            dialog::apply(ui);
            manager.draw(ui, ui.ctx().content_rect(), dialog, viewer);
        },
    )
}

fn visible(frame: &crate::test_ui::TestOutput, label: &str) -> Option<egui::Pos2> {
    frame.shapes.iter().find_map(|p| match &p.shape {
        egui::Shape::Text(t)
            if t.galley.text() == label
                && p.clip_rect.contains(t.visual_bounding_rect().center()) =>
        {
            Some(t.visual_bounding_rect().center())
        }
        _ => None,
    })
}

#[test]
fn unavailable_selection_inputs_stay_neutral() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = Context::default();
    let mut viewer = crate::tabs::recovery_tests::config(pureviewer::preferences::Store::new(
        dir.path().join("preferences.toml"),
    ))
    .viewer(&ctx, egui::ViewportId::ROOT);
    let root = dir.path().join("photos");
    std::fs::create_dir(&root).unwrap();
    let file = dir.path().join("selected.png");
    std::fs::write(&file, b"image").unwrap();
    viewer.opening.submit(
        crate::OpenPaths::new(
            dir.path().join("offline"),
            vec![root, file, dir.path().join("disconnected")],
            pureviewer::discovery::Depth::Shallow,
        ),
        &ctx,
    );
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while viewer.opening.started_at().is_some() {
        viewer.opening.update(&ctx, &mut viewer.session);
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    let command = Command::Manager(None);
    let mut manager = Manager::new(&viewer, &command);
    viewer.open_saved(&ctx, command);
    let mut dialog = viewer.tabs.saved.take().unwrap();
    for (query, role) in [
        ("offline", "Path"),
        ("disconnected", "Path"),
        ("photos", "Folder"),
        ("selected.png", "1 file"),
    ] {
        manager.filter[0] = query.into();
        let frame = manager_frame(&ctx, &viewer, &mut manager, &mut dialog, 820., vec![]);
        assert!(visible(&frame, role).is_some(), "{query} expected {role}");
    }
}

fn click_at(pos: egui::Pos2) -> Vec<egui::Event> {
    let button = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    vec![egui::Event::PointerMoved(pos), button(true), button(false)]
}

#[test]
fn narrow_recursive_inspection_keeps_the_later_page_after_removal() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = Context::default();
    let mut viewer = crate::tabs::recovery_tests::config(pureviewer::preferences::Store::new(
        dir.path().join("preferences.toml"),
    ))
    .viewer(&ctx, egui::ViewportId::ROOT);
    let root = dir.path().join("photos");
    std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join("cover.png"), b"image").unwrap();
    let paths = crate::OpenPaths::new(
        root.clone(),
        vec![],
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
    for i in 0..10 {
        session.arrive_in_group(&root.join(format!("season{i}/pic.png")), &root, &roots);
    }
    let command = Command::Manager(None);
    let mut manager = Manager::new(&viewer, &command);
    viewer.open_saved(&ctx, command);
    let mut dialog = viewer.tabs.saved.take().unwrap();
    manager.filter[0] = "season".into();
    let frame = manager_frame(&ctx, &viewer, &mut manager, &mut dialog, 405., vec![]);
    let row = visible(&frame, "photos / season0").unwrap();
    manager_frame(
        &ctx,
        &viewer,
        &mut manager,
        &mut dialog,
        405.,
        click_at(row),
    );
    let frame = manager_frame(&ctx, &viewer, &mut manager, &mut dialog, 405., vec![]);
    let next = visible(&frame, "Next").unwrap();
    manager_frame(
        &ctx,
        &viewer,
        &mut manager,
        &mut dialog,
        405.,
        click_at(next),
    );
    let frame = manager_frame(&ctx, &viewer, &mut manager, &mut dialog, 405., vec![]);
    assert!(visible(&frame, "7–11 of 11").is_some());
    viewer
        .session
        .as_mut()
        .unwrap()
        .as_mut()
        .unwrap()
        .remove_in_group(&root.join("season9/pic.png"), &root, &roots)
        .unwrap();
    let frame = manager_frame(&ctx, &viewer, &mut manager, &mut dialog, 405., vec![]);
    assert!(visible(&frame, "7–10 of 10").is_some());
}

#[test]
fn clearing_path_search_keeps_the_inspected_tab() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = Context::default();
    let mut viewer = crate::tabs::recovery_tests::config(pureviewer::preferences::Store::new(
        dir.path().join("preferences.toml"),
    ))
    .viewer(&ctx, egui::ViewportId::ROOT);
    viewer.opening.remember_inputs(crate::OpenPaths::new(
        "/Archive/Anime/Fall 2023".into(),
        vec![],
        pureviewer::discovery::Depth::Shallow,
    ));
    viewer.apply_tab_command(&ctx, Command::New);
    let command = Command::Manager(None);
    let mut manager = Manager::new(&viewer, &command);
    viewer.open_saved(&ctx, command);
    let mut dialog = viewer.tabs.saved.take().unwrap();
    let frame = manager_frame(&ctx, &viewer, &mut manager, &mut dialog, 820., vec![]);
    assert!(visible(&frame, "Search tabs or paths").is_some());
    manager.filter[0] = "archive".into();
    let frame = manager_frame(&ctx, &viewer, &mut manager, &mut dialog, 820., vec![]);
    let clear = visible(&frame, "×").unwrap();
    assert!(visible(&frame, "Current").is_none());
    manager_frame(
        &ctx,
        &viewer,
        &mut manager,
        &mut dialog,
        820.,
        click_at(clear),
    );
    let frame = manager_frame(&ctx, &viewer, &mut manager, &mut dialog, 820., vec![]);
    assert!(visible(&frame, "Current").is_some());
    assert_eq!(manager.index[0], 0);
    assert_eq!(viewer.active_tab(), 1);
}

#[test]
fn file_disclosure_keeps_its_label_and_indents_names() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = Context::default();
    let mut viewer = crate::tabs::recovery_tests::config(pureviewer::preferences::Store::new(
        dir.path().join("preferences.toml"),
    ))
    .viewer(&ctx, egui::ViewportId::ROOT);
    let folder = format!("/Studio/{}/City lights", "verylongcomponent".repeat(10));
    let paths = crate::OpenPaths::new(
        format!("{folder}/Night-01.png").into(),
        vec![format!("{folder}/Night-02.png").into()],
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
    let frame = manager_frame(&ctx, &viewer, &mut manager, &mut dialog, 820., vec![]);
    assert!(frame.shapes.iter().any(|p|matches!(&p.shape,egui::Shape::Text(t) if t.galley.text()==folder && t.galley.rows.len()>1 && p.clip_rect.expand(1.).contains_rect(t.visual_bounding_rect()))),"wrapped inspector path");
    let label = visible(&frame, "File names").unwrap();
    assert!(visible(&frame, "Night-01.png").is_none());
    manager_frame(
        &ctx,
        &viewer,
        &mut manager,
        &mut dialog,
        820.,
        click_at(label),
    );
    let frame = manager_frame(&ctx, &viewer, &mut manager, &mut dialog, 820., vec![]);
    assert_eq!(visible(&frame, "File names"), Some(label));
    let focus_ring = |frame: &crate::test_ui::TestOutput| {
        frame.shapes.iter().any(|p|matches!(&p.shape,egui::Shape::Rect(r) if r.rect.contains(label)&&r.rect.width()<125. &&r.stroke.width>0.))
    };
    assert!(
        !focus_ring(&frame),
        "mouse click should not box the disclosure"
    );
    let first = visible(&frame, "Night-01.png").unwrap();
    assert!(first.x > label.x && visible(&frame, "Night-02.png").unwrap().y - first.y >= 21.);
    let enter = egui::Event::Key {
        key: Key::Enter,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Default::default(),
    };
    manager_frame(&ctx, &viewer, &mut manager, &mut dialog, 820., vec![enter]);
    let frame = manager_frame(&ctx, &viewer, &mut manager, &mut dialog, 820., vec![]);
    assert!(
        visible(&frame, "Night-01.png").is_none(),
        "keyboard collapse"
    );
    for shift in [false, true] {
        let tab = egui::Event::Key {
            key: Key::Tab,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers {
                shift,
                ..Default::default()
            },
        };
        manager_frame(&ctx, &viewer, &mut manager, &mut dialog, 820., vec![tab]);
        manager_frame(&ctx, &viewer, &mut manager, &mut dialog, 820., vec![]);
    }
    let frame = manager_frame(&ctx, &viewer, &mut manager, &mut dialog, 820., vec![]);
    assert!(focus_ring(&frame), "keyboard focus must stay visible");
}

#[test]
fn similar_locations_keep_their_distinguishing_ancestor_and_search_match_visible() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = Context::default();
    let mut viewer = crate::tabs::recovery_tests::config(pureviewer::preferences::Store::new(
        dir.path().join("preferences.toml"),
    ))
    .viewer(&ctx, egui::ViewportId::ROOT);
    for parent in ["Archive", "Studio"] {
        if parent == "Studio" {
            viewer.apply_tab_command(&ctx, Command::New);
        }
        viewer.opening.remember_inputs(crate::OpenPaths::new(
            format!("/{parent}/Anime/Fall 2023 extra long photography collection").into(),
            vec![],
            pureviewer::discovery::Depth::Shallow,
        ));
    }
    let command = Command::Manager(None);
    let mut manager = Manager::new(&viewer, &command);
    viewer.open_saved(&ctx, command);
    let mut dialog = viewer.tabs.saved.take().unwrap();
    for width in [820., 405.] {
        for q in ["", "fall 2023"] {
            manager.filter[0] = q.into();
            let frame = manager_frame(&ctx, &viewer, &mut manager, &mut dialog, width, vec![]);
            if width > 685. {
                let (t, clip) = frame
                    .shapes
                    .iter()
                    .find_map(|p| match &p.shape {
                        egui::Shape::Text(t) if t.galley.text().starts_with("/Studio/Anime/") => {
                            Some((t, p.clip_rect))
                        }
                        _ => None,
                    })
                    .unwrap();
                assert!(clip.expand(1.).contains_rect(t.visual_bounding_rect()));
            }
            for parent in ["Archive", "Studio"] {
                assert!(frame.shapes.iter().any(|p|matches!(&p.shape,egui::Shape::Text(t) if t.galley.text().contains(parent) && t.galley.text().contains("Fall 2023") && t.galley.text().contains('…') && p.clip_rect.expand(1.).contains_rect(t.visual_bounding_rect()))),"{width} {parent} {q}");
            }
        }
    }
}

#[test]
fn unique_leaf_outlives_an_oversized_parent() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = Context::default();
    let mut viewer = crate::tabs::recovery_tests::config(pureviewer::preferences::Store::new(
        dir.path().join("preferences.toml"),
    ))
    .viewer(&ctx, egui::ViewportId::ROOT);
    viewer.opening.remember_inputs(crate::OpenPaths::new(
        "/Recovered Background Illustrations and Night Photography/City lights".into(),
        vec![],
        pureviewer::discovery::Depth::Shallow,
    ));
    let command = Command::Manager(None);
    let mut manager = Manager::new(&viewer, &command);
    viewer.open_saved(&ctx, command);
    let mut dialog = viewer.tabs.saved.take().unwrap();
    let frame = manager_frame(&ctx, &viewer, &mut manager, &mut dialog, 820., vec![]);
    assert!(visible(&frame, "City lights").is_some());
}

#[test]
fn limited_depth_preserves_folder_and_selected_file_roles() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = Context::default();
    let root = dir.path().join("photos");
    std::fs::create_dir(&root).unwrap();
    let files: Vec<_> = ["a.png", "b.png"].map(|name| dir.path().join(name)).into();
    for file in &files {
        std::fs::write(file, b"image").unwrap();
    }
    for depth in 0..=2 {
        let mut viewer = crate::tabs::recovery_tests::config(pureviewer::preferences::Store::new(
            dir.path().join("preferences.toml"),
        ))
        .viewer(&ctx, egui::ViewportId::ROOT);
        viewer.opening.submit(
            crate::OpenPaths::new(
                root.clone(),
                files.clone(),
                pureviewer::discovery::Depth::Limited(depth),
            ),
            &ctx,
        );
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while viewer.opening.started_at().is_some() {
            viewer.opening.update(&ctx, &mut viewer.session);
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        let command = Command::Manager(None);
        let mut manager = Manager::new(&viewer, &command);
        viewer.open_saved(&ctx, command);
        let mut dialog = viewer.tabs.saved.take().unwrap();
        let frame = manager_frame(&ctx, &viewer, &mut manager, &mut dialog, 820., vec![]);
        assert!(
            visible(&frame, "2 selected files").is_some(),
            "depth {depth}"
        );
        assert!(
            visible(
                &frame,
                if depth == 2 {
                    "Recursive folder"
                } else {
                    "Opened folder"
                }
            )
            .is_some(),
            "depth {depth}"
        );
    }
}

#[test]
fn finishing_streamed_discovery_keeps_the_inspected_page() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = Context::default();
    let mut viewer = crate::tabs::recovery_tests::config(pureviewer::preferences::Store::new(
        dir.path().join("preferences.toml"),
    ))
    .viewer(&ctx, egui::ViewportId::ROOT);
    let root = dir.path().join("seasons");
    for i in 0..70 {
        let folder = root.join(format!("season{i}"));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("image.png"), b"image").unwrap();
    }
    // The producer can pause after just two images if the UI drains each
    // batch immediately. Keep a second page available even in that case.
    let selected = dir.path().join("selected.png");
    std::fs::write(&selected, b"image").unwrap();
    let resume = viewer.opening.pause_after_prefix();
    viewer.opening.submit(
        crate::OpenPaths::new(
            root,
            vec![selected; 7],
            pureviewer::discovery::Depth::Recursive,
        )
        .for_gallery(true)
        .sorted(Some(crate::Sort::Original)),
        &ctx,
    );
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
    while !matches!(&viewer.session, Ok(Some(_))) {
        viewer.opening.update(&ctx, &mut viewer.session);
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert!(viewer.opening.started_at().is_some());
    let command = Command::Manager(None);
    let mut manager = Manager::new(&viewer, &command);
    viewer.open_saved(&ctx, command);
    let mut dialog = viewer.tabs.saved.take().unwrap();
    manager.filter[0] = "season".into();
    let frame = manager_frame(&ctx, &viewer, &mut manager, &mut dialog, 820., vec![]);
    let next = visible(&frame, "Next").unwrap();
    manager_frame(
        &ctx,
        &viewer,
        &mut manager,
        &mut dialog,
        820.,
        click_at(next),
    );
    resume.send(()).unwrap();
    while viewer.opening.started_at().is_some() {
        viewer.opening.update(&ctx, &mut viewer.session);
        manager_frame(&ctx, &viewer, &mut manager, &mut dialog, 820., vec![]);
        assert!(std::time::Instant::now() < deadline);
    }
    let frame = manager_frame(&ctx, &viewer, &mut manager, &mut dialog, 820., vec![]);
    assert!(visible(&frame, "7–12 of 72").is_some());
}

#[test]
fn location_rows_distinguish_shared_suffixes_and_long_components() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = Context::default();
    let mut viewer = crate::tabs::recovery_tests::config(pureviewer::preferences::Store::new(
        dir.path().join("preferences.toml"),
    ))
    .viewer(&ctx, egui::ViewportId::ROOT);
    for (i, path) in [
        "/A/X/Fall/",
        "/B/X/Fall/",
        "/A/Y/Fall/",
        "/B/Y/Fall/",
        "/Photos/Early summer photography collection curated portraits and landscapes 2022",
        "/Photos/Early summer photography collection curated portraits and landscapes 2023",
        "/Long identical parent folder containing summer photography and portraits alpha/Art",
        "/Long identical parent folder containing summer photography and portraits omega/Art",
    ]
    .iter()
    .enumerate()
    {
        if i > 0 {
            viewer.apply_tab_command(&ctx, Command::New);
        }
        viewer.opening.remember_inputs(crate::OpenPaths::new(
            (*path).into(),
            vec![],
            pureviewer::discovery::Depth::Shallow,
        ));
    }
    let command = Command::Manager(None);
    let mut manager = Manager::new(&viewer, &command);
    viewer.open_saved(&ctx, command);
    let mut dialog = viewer.tabs.saved.take().unwrap();
    for width in [820., 405.] {
        let frame = manager_frame(&ctx, &viewer, &mut manager, &mut dialog, width, vec![]);
        for expected in [
            "A / X / Fall",
            "B / X / Fall",
            "A / Y / Fall",
            "B / Y / Fall",
            "·",
        ] {
            assert!(visible(&frame, expected).is_some(), "missing {expected}");
        }
        let labels: Vec<_> = frame
            .shapes
            .iter()
            .filter_map(|p| match &p.shape {
                egui::Shape::Text(t)
                    if t.pos.x < 100.
                        && t.galley.text().contains('…')
                        && p.clip_rect
                            .expand(1.)
                            .contains_rect(t.visual_bounding_rect()) =>
                {
                    Some(t.galley.text())
                }
                _ => None,
            })
            .collect();
        for year in ["2022", "2023"] {
            assert!(
                labels
                    .iter()
                    .any(|s| s.starts_with("Early") && s.ends_with(year)),
                "{labels:?}"
            );
        }
        for suffix in ["pha / Art", "ega / Art"] {
            assert!(
                labels
                    .iter()
                    .any(|s| s.starts_with("Lo") && s.ends_with(suffix)),
                "{labels:?}"
            );
        }
    }
}
