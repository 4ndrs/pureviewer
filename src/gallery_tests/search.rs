use super::*;

fn frame(ctx: &egui::Context, v: &mut Viewer, events: Vec<Event>) -> crate::test_ui::TestOutput {
    let events = events
        .into_iter()
        .flat_map(|event| {
            let release = if let Event::Key { key, modifiers, .. } = event {
                Some(Event::Key {
                    key,
                    modifiers,
                    physical_key: None,
                    pressed: false,
                    repeat: false,
                })
            } else {
                None
            };
            std::iter::once(event).chain(release)
        })
        .collect();
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(512., 300.),
        )),
        events,
        ..Default::default()
    };
    ctx.test_ui(input, |ui| v.draw(ui, None))
}
fn press(key: Key) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Default::default(),
    }
}

#[test]
fn gallery_search_focus_filters_the_grid_and_down_leaves_the_outline_in_place() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    draw(&ctx, &mut v, &[Key::G]);
    frame(
        &ctx,
        &mut v,
        vec![press(Key::Slash), Event::Text("/".into())],
    );
    assert!(ctx.egui_wants_keyboard_input());
    let result = frame(&ctx, &mut v, vec![Event::Text("T".into())]);
    assert!(ctx.egui_wants_keyboard_input());
    assert_eq!(v.session.as_ref().unwrap().as_ref().unwrap().index(), 1);
    assert_eq!(outline(&result).left(), 1.);
    draw(&ctx, &mut v, &[Key::ArrowDown]);
    assert!(!ctx.egui_wants_keyboard_input());
    assert_eq!(v.session.as_ref().unwrap().as_ref().unwrap().index(), 1);
    draw(&ctx, &mut v, &[Key::ArrowRight, Key::Enter]);
    assert!(!v.gallery.visible);
    assert_eq!(v.session.as_ref().unwrap().as_ref().unwrap().index(), 2);
    draw(&ctx, &mut v, &[Key::ArrowRight]);
    assert_eq!(v.session.as_ref().unwrap().as_ref().unwrap().index(), 1);
    draw(&ctx, &mut v, &[Key::G, Key::End]);
    assert_eq!(v.session.as_ref().unwrap().as_ref().unwrap().index(), 2);
}

#[test]
fn gallery_search_protects_shortcuts_and_opens_only_a_highlighted_match() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    draw(&ctx, &mut v, &[Key::G]);
    frame(
        &ctx,
        &mut v,
        vec![Event::Key {
            key: Key::F,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::COMMAND,
        }],
    );
    assert!(ctx.egui_wants_keyboard_input());
    let keys = vec![
        press(Key::G),
        Event::Text("g".into()),
        press(Key::I),
        Event::Text("i".into()),
        press(Key::F),
        Event::Text("f".into()),
        press(Key::Q),
        Event::Text("q".into()),
    ];
    let out = frame(&ctx, &mut v, keys);
    assert!(v.gallery.visible);
    assert!(!v.show_file_info);
    assert!(
        !out.viewport_output[&egui::ViewportId::ROOT]
            .commands
            .iter()
            .any(|cmd| matches!(
                cmd,
                egui::ViewportCommand::Close | egui::ViewportCommand::Fullscreen(_)
            ))
    );
    assert!(
        out.shapes
            .iter()
            .any(|s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()=="No matches"))
    );
    draw(&ctx, &mut v, &[Key::Enter]);
    assert!(v.gallery.visible);
    assert!(ctx.egui_wants_keyboard_input());
    draw(&ctx, &mut v, &[Key::Backspace; 4]);
    frame(&ctx, &mut v, vec![Event::Text("three".into())]);
    draw(&ctx, &mut v, &[Key::Enter]);
    assert!(!v.gallery.visible);
    assert_eq!(v.session.as_ref().unwrap().as_ref().unwrap().index(), 2);
}

#[test]
fn gallery_search_escape_restores_the_original_position_unless_navigated() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    let initial = draw_at(&ctx, &mut v, &[Key::G, Key::End], egui::vec2(512., 300.));
    let before = outline(&initial);
    for moved in [false, true] {
        frame(&ctx, &mut v, vec![press(Key::Slash)]);
        frame(&ctx, &mut v, vec![Event::Text("t".into())]);
        if moved {
            frame(&ctx, &mut v, vec![press(Key::ArrowDown)]);
            frame(&ctx, &mut v, vec![press(Key::ArrowRight)]);
        }
        let after = frame(&ctx, &mut v, vec![press(Key::Escape)]);
        assert!(!ctx.egui_wants_keyboard_input());
        let session = v.session.as_ref().unwrap().as_ref().unwrap();
        assert_eq!(session.matches().len(), 4);
        assert_eq!(session.index(), if moved { 2 } else { 3 });
        if !moved {
            assert_eq!(outline(&after), before);
        }
    }
}

fn label_rect(out: &crate::test_ui::TestOutput, label: &str) -> egui::Rect {
    out.shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == label => Some(t.visual_bounding_rect()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("missing {label}"))
}

fn click_control(ctx: &egui::Context, v: &mut Viewer, label: &str) {
    for _ in 0..10 {
        frame(ctx, v, vec![]);
    }
    let pos = label_rect(&frame(ctx, v, vec![]), label).center();
    frame(ctx, v, vec![Event::PointerMoved(pos)]);
    for pressed in [true, false] {
        frame(
            ctx,
            v,
            vec![Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            }],
        );
    }
    assert!(v.gallery.visible);
}

#[test]
fn gallery_search_filter_controls_and_menu_escape_keep_the_grid_open() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.session = OpenPaths::new(
        "One/star.JPEG".into(),
        vec!["one/sea.png".into(), "sky.gif".into()],
        Depth::Shallow,
    )
    .open(&Default::default())
    .map(Some);
    draw(&ctx, &mut v, &[Key::G]);
    frame(&ctx, &mut v, vec![press(Key::Slash)]);
    click_control(&ctx, &mut v, "Type");
    click_control(&ctx, &mut v, "JPEG");
    assert_eq!(
        v.session
            .as_ref()
            .unwrap()
            .as_ref()
            .unwrap()
            .matches()
            .len(),
        1
    );
    click_control(&ctx, &mut v, "PNG");
    frame(&ctx, &mut v, vec![press(Key::Escape)]);
    assert_eq!(
        v.session
            .as_ref()
            .unwrap()
            .as_ref()
            .unwrap()
            .matches()
            .len(),
        2
    );
    frame(&ctx, &mut v, vec![press(Key::Slash)]);
    frame(&ctx, &mut v, vec![Event::Text("One/".into())]);
    assert_eq!(
        v.session
            .as_ref()
            .unwrap()
            .as_ref()
            .unwrap()
            .matches()
            .len(),
        0
    );
    click_control(&ctx, &mut v, "Path");
    assert_eq!(
        v.session
            .as_ref()
            .unwrap()
            .as_ref()
            .unwrap()
            .matches()
            .len(),
        2
    );
    click_control(&ctx, &mut v, "Match Case");
    assert_eq!(
        v.session
            .as_ref()
            .unwrap()
            .as_ref()
            .unwrap()
            .matches()
            .len(),
        1
    );
    frame(&ctx, &mut v, vec![press(Key::Escape)]);
    assert_eq!(
        v.session
            .as_ref()
            .unwrap()
            .as_ref()
            .unwrap()
            .matches()
            .len(),
        3
    );
}

#[test]
fn gallery_search_keeps_the_position_below_the_bar_in_a_compact_window() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.show_file_info = true;
    let size = egui::vec2(260., 210.);
    draw_at(&ctx, &mut v, &[Key::G], size);
    draw_at(&ctx, &mut v, &[Key::Slash], size);
    for _ in 0..12 {
        draw_at(&ctx, &mut v, &[], size);
    }
    let out = draw_at(&ctx, &mut v, &[], size);
    let status = label_rect(&out, "1 of 4");
    let ty = label_rect(&out, "Type");
    assert!(status.top() > ty.bottom());
    assert!(ctx.content_rect().contains_rect(ty));
}

#[test]
fn gallery_search_survives_an_empty_live_selection_and_can_be_closed_there() {
    use crate::watch::Change;
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    let roots = session::Roots::new([(0, PathBuf::from("a")), (1, PathBuf::from("b"))].into());
    let first = PathBuf::from("a/first.jpg");
    v.session = Ok(session::Session::from_empty(
        first.clone(),
        Sort::Original,
        roots.clone(),
    ));
    let changes = v.opening.silent_folders(roots, None);
    v.gallery.visible = true;
    frame(&ctx, &mut v, vec![press(Key::Slash)]);
    frame(&ctx, &mut v, vec![Event::Text("first".into())]);
    changes.send(Change::Remove(first)).unwrap();
    frame(&ctx, &mut v, vec![]);
    let out = frame(&ctx, &mut v, vec![press(Key::Enter)]);
    assert!(v.gallery.visible);
    label_rect(&out, "first");
    frame(&ctx, &mut v, vec![press(Key::Escape)]);
    assert!(!ctx.egui_wants_keyboard_input());
    frame(&ctx, &mut v, vec![press(Key::Slash)]);
    frame(&ctx, &mut v, vec![Event::Text("next".into())]);
    changes.send(Change::Upsert("b/second.jpg".into())).unwrap();
    let out = frame(&ctx, &mut v, vec![]);
    label_rect(&out, "No matches");
    frame(&ctx, &mut v, vec![press(Key::Enter)]);
    assert!(v.gallery.visible);
    changes.send(Change::Upsert("a/next.png".into())).unwrap();
    frame(&ctx, &mut v, vec![]);
    frame(&ctx, &mut v, vec![press(Key::Enter)]);
    assert!(!v.gallery.visible);
    assert_eq!(
        v.session.unwrap().unwrap().current(),
        std::path::Path::new("a/next.png")
    );
}

#[test]
fn gallery_search_keeps_drag_and_copy_on_the_pressed_filtered_occurrence() {
    let _guard = clipboard::COPY_TEST.lock().unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    let target = PathBuf::from("tests/images/corners-mirror.png");
    v.session = OpenPaths::new(
        "hidden.jpg".into(),
        vec!["tests/images/red.png".into(), target.clone()],
        Depth::Shallow,
    )
    .open(&Default::default())
    .map(Some);
    draw(&ctx, &mut v, &[Key::G]);
    frame(&ctx, &mut v, vec![press(Key::Slash)]);
    frame(&ctx, &mut v, vec![Event::Text(".png".into())]);
    wait_for_copy_thumbnail(&ctx, &mut v);
    frame(&ctx, &mut v, vec![press(Key::ArrowDown)]);
    let pos = egui::pos2(350., 100.);
    let press_file = |pressed| Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    frame(&ctx, &mut v, vec![press_file(true)]);
    frame(
        &ctx,
        &mut v,
        vec![Event::PointerMoved(egui::pos2(120., 100.))],
    );
    assert_eq!(
        v.gallery.drag.offered,
        [std::path::absolute(&target).unwrap()]
    );
    frame(&ctx, &mut v, vec![press_file(false)]);
    let deadline = Instant::now() + std::time::Duration::from_secs(3);
    copy_second_thumbnail(&ctx, &mut v);
    while v.copy.copied.is_none() {
        assert!(Instant::now() < deadline);
        frame(&ctx, &mut v, vec![]);
    }
    let pixels = image::load_from_memory(&v.copy.copied.unwrap().bytes)
        .unwrap()
        .into_rgba8();
    assert_eq!(pixels.dimensions(), (3, 2));
    assert_eq!(pixels.get_pixel(0, 0)[0], 30);
    assert_eq!(v.session.unwrap().unwrap().index(), 1);
    assert!(v.gallery.visible);
}

#[test]
fn gallery_search_accepts_a_typed_slash_and_the_rest_of_a_batched_query() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    draw(&ctx, &mut v, &[Key::G]);
    frame(
        &ctx,
        &mut v,
        vec![Event::Text("/".into()), Event::Text("two".into())],
    );
    assert!(ctx.egui_wants_keyboard_input());
    assert_eq!(v.session.as_ref().unwrap().as_ref().unwrap().index(), 1);
    let out = frame(&ctx, &mut v, vec![Event::Text("/".into())]);
    label_rect(&out, "No matches");
}

#[test]
fn gallery_search_keeps_the_context_menu_over_the_grid_and_off_the_field() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    draw(&ctx, &mut v, &[Key::G]);
    frame(&ctx, &mut v, vec![press(Key::Slash)]);
    frame(&ctx, &mut v, vec![Event::Text("one".into())]);
    let right_click = |v: &mut Viewer, y| {
        let pos = egui::pos2(45., y);
        frame(
            &ctx,
            v,
            vec![
                Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Secondary,
                    pressed: true,
                    modifiers: Default::default(),
                },
                Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Secondary,
                    pressed: false,
                    modifiers: Default::default(),
                },
            ],
        );
    };
    right_click(&mut v, 120.);
    frame(&ctx, &mut v, vec![press(Key::Escape)]);
    assert_eq!(
        v.session
            .as_ref()
            .unwrap()
            .as_ref()
            .unwrap()
            .matches()
            .len(),
        2
    );
    right_click(&mut v, 20.);
    frame(&ctx, &mut v, vec![press(Key::Escape)]);
    assert_eq!(
        v.session
            .as_ref()
            .unwrap()
            .as_ref()
            .unwrap()
            .matches()
            .len(),
        4
    );
}

#[test]
fn gallery_search_keeps_a_renamed_image_open_and_clears_on_replacement() {
    use crate::watch::Change;
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.gallery.visible = true;
    let first = PathBuf::from("a/first.jpg");
    v.session = Ok(Some(session::Session::first_arrival(
        first.clone(),
        Sort::Original,
    )));
    let send = v.opening.synthetic_arrivals();
    send.send("a/skip.png".into()).unwrap();
    send.send("a/next.jpg".into()).unwrap();
    frame(&ctx, &mut v, vec![press(Key::Slash)]);
    frame(&ctx, &mut v, vec![Event::Text(".jpg".into())]);
    frame(&ctx, &mut v, vec![press(Key::Enter)]);
    let renamed = PathBuf::from("a/renamed.png");
    send.send(Change::Rename {
        from: first,
        to: renamed.clone(),
    })
    .unwrap();
    frame(&ctx, &mut v, vec![]);
    assert!(!v.gallery.visible);
    assert_eq!(
        v.session.as_ref().unwrap().as_ref().unwrap().current(),
        renamed
    );
    frame(&ctx, &mut v, vec![press(Key::ArrowRight)]);
    assert_eq!(
        v.session.as_ref().unwrap().as_ref().unwrap().current(),
        std::path::Path::new("a/next.jpg")
    );
    draw(&ctx, &mut v, &[Key::G]);
    frame(&ctx, &mut v, vec![press(Key::Slash)]);
    let input = egui::RawInput {
        dropped_files: vec![session::dropped("tests/images/red.png".into())],
        ..Default::default()
    };
    ctx.test_ui(input, |ui| v.draw(ui, None));
    let deadline = Instant::now() + std::time::Duration::from_secs(3);
    while v.opening.started_at().is_some() {
        frame(&ctx, &mut v, vec![]);
        assert!(Instant::now() < deadline);
    }
    let out = frame(&ctx, &mut v, vec![press(Key::G)]);
    assert!(!ctx.egui_wants_keyboard_input());
    assert_eq!(
        v.session
            .as_ref()
            .unwrap()
            .as_ref()
            .unwrap()
            .matches()
            .len(),
        1
    );
    assert_eq!(outline(&out).top(), 1.);
}
