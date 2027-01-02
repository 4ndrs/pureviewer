use super::*;

fn frame(ctx: &egui::Context, v: &mut Viewer, events: Vec<Event>) -> crate::test_ui::TestOutput {
    ctx.test_ui(search_input(events), |ui| v.draw(ui, None))
}

fn search_input(events: Vec<Event>) -> egui::RawInput {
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
    egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(512., 300.),
        )),
        events,
        ..Default::default()
    }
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
fn gallery_search_keeps_folder_order_and_the_selected_match() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.gallery.visible = true;
    let paths = [
        "Album10/page1.png",
        "Album2/page10.png",
        "Album2/page2.png",
        "Album2/other.png",
    ]
    .map(PathBuf::from);
    v.session = Ok(Some(session::Session::synthetic_paths(
        paths.clone().into_iter(),
    )));
    gallery_sort(&ctx, &mut v, Sort::Folder);
    assert_eq!(gallery_session(&v).current(), paths[0]);
    draw(&ctx, &mut v, &[Key::Slash]);
    frame(&ctx, &mut v, vec![Event::Text("page".into())]);
    draw(&ctx, &mut v, &[Key::ArrowDown]);
    assert_eq!(gallery_session(&v).current(), paths[0]);
    draw(&ctx, &mut v, &[Key::Home]);
    for source in [2, 1, 0] {
        assert_eq!(gallery_session(&v).current(), paths[source]);
        draw(&ctx, &mut v, &[Key::ArrowRight]);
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
    assert_eq!(outline(&result).left(), 0.);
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
fn gallery_search_edits_text_without_copying_an_image() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    draw(&ctx, &mut v, &[Key::G]);
    frame(&ctx, &mut v, vec![press(Key::Slash)]);
    frame(&ctx, &mut v, vec![Event::Paste("hidden".into())]);
    let select_all = Event::Key {
        key: Key::A,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::COMMAND,
    };
    let copied = frame(&ctx, &mut v, vec![select_all, Event::Copy]);
    assert!(
        copied
            .platform_output
            .commands
            .contains(&egui::OutputCommand::CopyText("hidden".into()))
    );
    let cut = frame(&ctx, &mut v, vec![Event::Cut]);
    assert!(
        cut.platform_output
            .commands
            .contains(&egui::OutputCommand::CopyText("hidden".into()))
    );
    frame(&ctx, &mut v, vec![Event::Paste("three".into())]);
    draw(&ctx, &mut v, &[Key::Enter]);
    assert!(!v.gallery.visible);
    assert_eq!(v.session.unwrap().unwrap().index(), 2);
    assert!(v.copy.copied.is_none());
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
        frame(&ctx, &mut v, vec![press(Key::Escape)]);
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
    let output = frame(ctx, v, vec![]);
    let pos = match label {
        "Filters" => egui::pos2(444., 69.),
        "Clear text" => egui::pos2(409., 69.),
        _ => label_rect(&output, label).center(),
    };
    click_at(ctx, v, pos);
}

fn click_at(ctx: &egui::Context, v: &mut Viewer, pos: egui::Pos2) {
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
fn gallery_search_keyboard_opens_filters_and_escape_returns_to_typing() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    draw(&ctx, &mut v, &[Key::G]);
    frame(&ctx, &mut v, vec![press(Key::Slash)]);
    for _ in 0..15 {
        frame(&ctx, &mut v, vec![]);
    }
    let closed = frame(&ctx, &mut v, vec![]);
    assert!(
        !closed
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == "Path"))
    );
    frame(&ctx, &mut v, vec![press(Key::Tab)]);
    frame(&ctx, &mut v, vec![press(Key::Space)]);
    for _ in 0..12 {
        frame(&ctx, &mut v, vec![]);
    }
    let opened = frame(&ctx, &mut v, vec![]);
    assert_eq!(outline(&opened), outline(&closed));
    label_rect(&opened, "Path");
    label_rect(&opened, "JPEG");
    frame(&ctx, &mut v, vec![press(Key::Space)]);
    frame(&ctx, &mut v, vec![press(Key::Escape)]);
    label_rect(&frame(&ctx, &mut v, vec![]), "Search paths");
    frame(&ctx, &mut v, vec![Event::Text("two".into())]);
    assert_eq!(v.session.unwrap().unwrap().matches().len(), 1);
}

#[cfg(any(target_os = "macos", feature = "video"))]
#[test]
fn gallery_search_video_types_combine_before_other() {
    if !crate::video::test_process(false) {
        return;
    }
    let ctx = egui::Context::default();
    ctx.global_style_mut(|s| s.animation_time = 0.);
    let mut v = viewer(&ctx, None);
    let paths = ["a.WeBm", "b.MP4", "c.mov", "d.MkV", "e.unknown", "f.png"];
    v.session = Ok(Some(session::Session::synthetic_paths(
        paths.into_iter().map(PathBuf::from),
    )));
    let key = |v: &mut Viewer, keys: &[Key]| draw_at(&ctx, v, keys, egui::vec2(512., 500.));
    key(&mut v, &[Key::G]);
    key(&mut v, &[Key::Slash]);
    key(&mut v, &[]);
    key(&mut v, &[Key::Tab]);
    key(&mut v, &[Key::Enter]);
    key(&mut v, &[]);
    let tabs_to_ico = if cfg!(heic_decoder) { 9 } else { 8 };
    for _ in 0..tabs_to_ico {
        key(&mut v, &[Key::Tab]);
    }
    for (i, label) in ["WebM", "MP4", "MOV", "MKV", "Other"]
        .into_iter()
        .enumerate()
    {
        label_rect(&key(&mut v, &[Key::Tab]), label);
        key(&mut v, &[Key::Space]);
        let session = gallery_session(&v);
        let matches = session.matches();
        assert_eq!(matches.len(), i + 1, "{label}");
        assert_eq!(
            session.image(matches.session_index(i)),
            PathBuf::from(paths[i])
        );
    }
    key(&mut v, &[Key::Tab]);
    assert!(ctx.text_edit_focused());
}

#[test]
fn gallery_search_video_types_stay_saved_but_inactive_without_video() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.gallery.visible = true;
    v.session = Ok(Some(session::Session::synthetic_paths(
        ["a-hit.png", "b.png"].into_iter().map(PathBuf::from),
    )));
    let filter = session::Filter {
        text: "hit".into(),
        types: vec![session::FileType::Mp4],
        ..Default::default()
    };
    v.gallery.restore_filter(Some(filter.clone()));
    frame(&ctx, &mut v, vec![]);
    assert_eq!(gallery_session(&v).matches().len(), 1);
    click_control(&ctx, &mut v, "Filters");
    for _ in 0..12 {
        frame(&ctx, &mut v, vec![]);
    }
    let out = frame(&ctx, &mut v, vec![]);
    label_rect(&out, "JPEG");
    assert!(
        !out.shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Text(t)
        if matches!(t.galley.text(), "WebM" | "MP4" | "MOV" | "MKV" | "Clear types")))
    );
    assert!(v.gallery.saved_filter() == Some(&filter));
}

#[test]
fn gallery_search_tabs_through_scrolled_filters_and_back_to_the_field() {
    let ctx = egui::Context::default();
    ctx.global_style_mut(|s| s.animation_time = 0.);
    let mut v = viewer(&ctx, None);
    let mut key = |key| draw_at(&ctx, &mut v, key, egui::vec2(210., 168.));
    key(&[Key::G]);
    key(&[Key::Slash]);
    key(&[]);
    key(&[Key::Tab]);
    key(&[Key::Enter]);
    key(&[]);
    let tabs_to_other = if cfg!(heic_decoder) { 10 } else { 9 };
    for _ in 0..tabs_to_other {
        key(&[Key::Tab]);
    }
    let out = key(&[]);
    let other = label_rect(&out, "Other");
    assert!(ctx.content_rect().contains_rect(other), "{other:?}");
    key(&[Key::Space]);
    key(&[Key::Tab]);
    key(&[]);
    assert!(ctx.text_edit_focused());
    key(&[Key::Escape]);
    label_rect(&key(&[]), "1");
    key(&[Key::Tab]);
    key(&[Key::Enter]);
    let path = label_rect(&key(&[]), "Path");
    assert!(ctx.content_rect().contains_rect(path), "{path:?}");
    key(&[Key::Tab]);
    key(&[Key::Tab]);
    key(&[Key::Space]); // Clear types disappears. Focus continues at JPEG.
    key(&[]);
    key(&[Key::Space]);
    key(&[Key::Escape]);
    label_rect(&key(&[]), "1");
    assert_eq!(v.session.unwrap().unwrap().matches().len(), 0);
}

#[test]
fn gallery_search_dismissal_shields_the_grid_and_allows_immediate_reopening() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    draw(&ctx, &mut v, &[Key::G]);
    frame(&ctx, &mut v, vec![press(Key::Slash)]);
    click_control(&ctx, &mut v, "Filters");
    for _ in 0..12 {
        frame(&ctx, &mut v, vec![]);
    }
    let before = frame(&ctx, &mut v, vec![]);
    let path = label_rect(&before, "Path").center();
    click_at(&ctx, &mut v, egui::pos2(90., 100.));
    assert!(ctx.text_edit_focused());
    click_at(&ctx, &mut v, path);
    let after = frame(&ctx, &mut v, vec![]);
    assert_eq!(outline(&after), outline(&before));
    assert!(ctx.text_edit_focused());
    click_at(&ctx, &mut v, egui::pos2(444., 69.));
    click_control(&ctx, &mut v, "Path");
    frame(&ctx, &mut v, vec![press(Key::Escape)]);
    label_rect(&frame(&ctx, &mut v, vec![]), "Search paths");
}

#[test]
fn gallery_search_holding_space_to_open_filters_does_not_switch_path() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    draw(&ctx, &mut v, &[Key::G]);
    frame(&ctx, &mut v, vec![press(Key::Slash)]);
    frame(&ctx, &mut v, vec![press(Key::Tab)]);
    for _ in 0..15 {
        frame(&ctx, &mut v, vec![]);
    }
    let mut held = || {
        ctx.test_ui(
            egui::RawInput {
                events: vec![press(Key::Space), Event::Text(" ".into())],
                ..Default::default()
            },
            |ui| v.draw(ui, None),
        )
    };
    held();
    held();
    frame(&ctx, &mut v, vec![press(Key::Escape)]);
    label_rect(&frame(&ctx, &mut v, vec![]), "Search filenames");
}

#[test]
fn gallery_search_does_not_restore_a_fading_panel_after_opening_an_image() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    draw(&ctx, &mut v, &[Key::G]);
    frame(&ctx, &mut v, vec![press(Key::Slash)]);
    click_control(&ctx, &mut v, "Filters");
    for _ in 0..12 {
        frame(&ctx, &mut v, vec![]);
    }
    frame(&ctx, &mut v, vec![press(Key::Escape)]);
    frame(&ctx, &mut v, vec![press(Key::Enter)]);
    assert!(!v.gallery.visible);
    draw(&ctx, &mut v, &[Key::G]);
    frame(&ctx, &mut v, vec![]);
    let returned = frame(&ctx, &mut v, vec![]);
    label_rect(&returned, "Search filenames");
    assert!(
        !returned
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == "Path"))
    );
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
    click_control(&ctx, &mut v, "Filters");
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
    label_rect(&frame(&ctx, &mut v, vec![]), "2");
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
    click_control(&ctx, &mut v, "Filters");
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
    click_control(&ctx, &mut v, "Clear types");
    frame(&ctx, &mut v, vec![press(Key::Escape)]);
    label_rect(&frame(&ctx, &mut v, vec![]), "2");
    click_control(&ctx, &mut v, "Clear text");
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
    label_rect(&frame(&ctx, &mut v, vec![]), "Search paths");
    assert!(ctx.egui_wants_keyboard_input());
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
    let ty = label_rect(&out, "Search filenames");
    assert!(
        ty.top() > 40.,
        "search should clear the grip and close button"
    );
    assert!(status.top() > ty.bottom());
    assert!(ctx.content_rect().contains_rect(ty));
    let closing = draw_at(&ctx, &mut v, &[Key::Escape], size);
    assert!(
        label_rect(&closing, "1 of 4").top() > label_rect(&closing, "Search filenames").bottom()
    );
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
    frame(&ctx, &mut v, vec![Event::Paste(".png".into())]);
    // The target may have uploaded before filtering moved it into cell two.
    let deadline = Instant::now() + std::time::Duration::from_secs(3);
    while !frame(&ctx, &mut v, vec![]).shapes.iter().any(|s| {
        matches!(&s.shape, egui::Shape::Mesh(mesh) if mesh.calc_bounds().center() == egui::pos2(385., 127.))
    }) {
        assert!(Instant::now() < deadline);
    }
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
    // Let the editor settle below the window controls.
    for _ in 0..12 {
        frame(&ctx, &mut v, vec![]);
    }
    let field_y = label_rect(&frame(&ctx, &mut v, vec![]), "one").center().y;
    right_click(&mut v, field_y);
    frame(&ctx, &mut v, vec![press(Key::Escape)]);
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
    v.show_file_info = true;
    send.send("a/skip.png".into()).unwrap();
    send.send("a/next.jpg".into()).unwrap();
    frame(&ctx, &mut v, vec![press(Key::Slash)]);
    frame(&ctx, &mut v, vec![Event::Text(".jpg".into())]);
    frame(&ctx, &mut v, vec![press(Key::Enter)]);
    label_rect(&frame(&ctx, &mut v, vec![]), "1 of 2");
    let renamed = PathBuf::from("a/renamed.png");
    send.send(Change::Rename {
        from: first,
        to: renamed.clone(),
    })
    .unwrap();
    let excluded = frame(&ctx, &mut v, vec![]);
    assert!(
        !excluded
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text().contains(" of ")))
    );
    assert!(!v.gallery.visible);
    assert_eq!(
        v.session.as_ref().unwrap().as_ref().unwrap().current(),
        renamed
    );
    label_rect(&frame(&ctx, &mut v, vec![press(Key::ArrowRight)]), "1 of 1");
    assert_eq!(
        v.session.as_ref().unwrap().as_ref().unwrap().current(),
        std::path::Path::new("a/next.jpg")
    );
    draw(&ctx, &mut v, &[Key::G]);
    frame(&ctx, &mut v, vec![press(Key::Slash)]);
    assert!(ctx.egui_wants_keyboard_input());
    let input = egui::RawInput {
        dropped_files: vec![session::dropped("tests/images/red.png".into())],
        ..Default::default()
    };
    ctx.test_ui(input, |ui| v.draw(ui, None));
    let deadline = Instant::now() + std::time::Duration::from_secs(3);
    while v.opening.started_at().is_some() || !v.loader.showing_image() {
        frame(&ctx, &mut v, vec![]);
        assert!(Instant::now() < deadline);
    }
    assert!(!ctx.egui_wants_keyboard_input());
    assert!(!v.gallery.visible);
    // G retires the displayed texture. The grid paints on the next frame.
    frame(&ctx, &mut v, vec![press(Key::G)]);
    assert!(v.gallery.visible);
    let out = frame(&ctx, &mut v, vec![]);
    assert!(!ctx.egui_wants_keyboard_input());
    let session = v.session.as_ref().unwrap().as_ref().unwrap();
    assert_eq!(
        session.current(),
        std::path::Path::new("tests/images/red.png")
    );
    assert_eq!(session.matches().len(), 1);
    assert_eq!(outline(&out).top(), 0.);
}

#[test]
fn gallery_search_escape_does_not_send_batched_typing_to_the_window() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    draw(&ctx, &mut v, &[Key::G]);
    frame(&ctx, &mut v, vec![press(Key::Slash)]);
    let out = frame(
        &ctx,
        &mut v,
        vec![
            press(Key::Q),
            Event::Text("q".into()),
            press(Key::G),
            press(Key::F),
            press(Key::Escape),
        ],
    );
    assert!(!ctx.egui_wants_keyboard_input());
    assert!(v.gallery.visible);
    assert!(
        !out.viewport_output[&egui::ViewportId::ROOT]
            .commands
            .iter()
            .any(|cmd| matches!(
                cmd,
                egui::ViewportCommand::Close | egui::ViewportCommand::Fullscreen(_)
            ))
    );
}

#[test]
fn gallery_search_enter_never_opens_an_unseen_arrival_or_a_renamed_hits_neighbor() {
    use crate::watch::Change;
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.gallery.visible = true;
    v.session = Ok(Some(session::Session::first_arrival(
        "root/skip.png".into(),
        Sort::Original,
    )));
    let send = v.opening.synthetic_arrivals();
    frame(&ctx, &mut v, vec![press(Key::Slash)]);
    let out = frame(&ctx, &mut v, vec![Event::Text(".jpg".into())]);
    label_rect(&out, "No matches");
    send.send("root/one.jpg".into()).unwrap();
    send.send("root/two.jpg".into()).unwrap();
    frame(&ctx, &mut v, vec![press(Key::Enter)]);
    assert!(v.gallery.visible);
    let matches = frame(&ctx, &mut v, vec![]);
    outline(&matches);
    send.send(Change::Rename {
        from: "root/one.jpg".into(),
        to: "root/one.png".into(),
    })
    .unwrap();
    frame(&ctx, &mut v, vec![press(Key::Enter)]);
    assert!(v.gallery.visible);
    frame(&ctx, &mut v, vec![]);
    frame(&ctx, &mut v, vec![press(Key::Enter)]);
    assert!(!v.gallery.visible);
    assert_eq!(
        v.session.unwrap().unwrap().current(),
        std::path::Path::new("root/two.jpg")
    );
}

#[test]
fn gallery_search_escape_cancels_same_frame_presses() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    draw(&ctx, &mut v, &[Key::G]);
    frame(&ctx, &mut v, vec![press(Key::Slash)]);
    frame(&ctx, &mut v, vec![Event::Text("two".into())]);
    let click = |pressed| Event::PointerButton {
        pos: egui::pos2(50., 100.),
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    frame(&ctx, &mut v, vec![click(true), press(Key::Escape)]);
    frame(&ctx, &mut v, vec![click(false)]);
    assert!(v.gallery.visible);
}

#[test]
fn gallery_search_uses_exact_modifiers_and_accepts_a_shifted_slash() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    draw(&ctx, &mut v, &[Key::G]);
    let modified = |key, modifiers| Event::Key {
        key,
        modifiers,
        physical_key: None,
        pressed: true,
        repeat: false,
    };
    frame(
        &ctx,
        &mut v,
        vec![modified(
            Key::F,
            egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
        )],
    );
    assert!(!ctx.egui_wants_keyboard_input());
    frame(
        &ctx,
        &mut v,
        vec![modified(
            Key::F,
            egui::Modifiers::COMMAND | egui::Modifiers::MAC_CMD | egui::Modifiers::CTRL,
        )],
    );
    assert!(!ctx.egui_wants_keyboard_input());
    frame(
        &ctx,
        &mut v,
        vec![
            modified(Key::Slash, egui::Modifiers::SHIFT),
            Event::Text("/".into()),
        ],
    );
    assert!(ctx.egui_wants_keyboard_input());
    frame(
        &ctx,
        &mut v,
        vec![modified(Key::ArrowDown, egui::Modifiers::SHIFT)],
    );
    assert!(ctx.egui_wants_keyboard_input());
    frame(
        &ctx,
        &mut v,
        vec![modified(Key::Enter, egui::Modifiers::ALT)],
    );
    assert!(v.gallery.visible);
    assert!(ctx.egui_wants_keyboard_input());
}

#[test]
fn gallery_search_restores_the_last_deliberate_choice_after_further_edits() {
    for browse_image in [false, true] {
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx, None);
        draw(&ctx, &mut v, &[Key::G]);
        frame(&ctx, &mut v, vec![press(Key::Slash)]);
        frame(&ctx, &mut v, vec![Event::Text("t".into())]);
        frame(&ctx, &mut v, vec![press(Key::ArrowDown)]);
        if browse_image {
            frame(&ctx, &mut v, vec![press(Key::Enter)]);
        }
        frame(&ctx, &mut v, vec![press(Key::ArrowRight)]);
        if browse_image {
            frame(&ctx, &mut v, vec![press(Key::G)]);
        }
        assert_eq!(v.session.as_ref().unwrap().as_ref().unwrap().index(), 2);
        frame(&ctx, &mut v, vec![press(Key::Slash)]);
        frame(
            &ctx,
            &mut v,
            vec![press(Key::Backspace), Event::Text("one".into())],
        );
        assert_eq!(v.session.as_ref().unwrap().as_ref().unwrap().index(), 0);
        frame(&ctx, &mut v, vec![press(Key::Escape)]);
        frame(&ctx, &mut v, vec![press(Key::Escape)]);
        assert_eq!(v.session.as_ref().unwrap().as_ref().unwrap().index(), 2);
    }
}

#[test]
fn gallery_search_reveals_end_through_a_large_name_sort() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.gallery.visible = true;
    v.session = Ok(Some(session::Session::synthetic_paths(
        (0..140_000).map(|_| PathBuf::from("a.jpg")),
    )));
    let size = egui::vec2(253., 650.);
    draw_at(&ctx, &mut v, &[Key::Slash], size);
    frame(&ctx, &mut v, vec![Event::Text(".jpg".into())]);
    let deadline = Instant::now() + std::time::Duration::from_secs(8);
    while v.session.as_ref().unwrap().as_ref().unwrap().searching() {
        draw_at(&ctx, &mut v, &[], size);
        assert!(Instant::now() < deadline);
    }
    draw_at(&ctx, &mut v, &[Key::ArrowDown], size);
    draw_at(&ctx, &mut v, &[Key::End], size);
    let session = v.session.as_mut().unwrap().as_mut().unwrap();
    let last = session.current_occurrence();
    session.request_sort(Sort::Name);
    loop {
        let out = draw_at(&ctx, &mut v, &[], size);
        let session = v.session.as_ref().unwrap().as_ref().unwrap();
        assert_eq!(session.current_occurrence(), last);
        if session.pending_since().is_none() && !session.searching() {
            assert!(ctx.content_rect().intersects(outline(&out)));
            break;
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

#[test]
fn gallery_search_moves_one_actual_match_after_a_reorder() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.gallery.visible = true;
    v.session = Ok(Some(session::Session::synthetic_paths(
        (0..80_000).map(|_| PathBuf::from("a.jpg")),
    )));
    frame(&ctx, &mut v, vec![press(Key::Slash)]);
    frame(&ctx, &mut v, vec![Event::Text(".jpg".into())]);
    let deadline = Instant::now() + std::time::Duration::from_secs(8);
    while v.session.as_ref().unwrap().as_ref().unwrap().searching() {
        frame(&ctx, &mut v, vec![]);
        assert!(Instant::now() < deadline);
    }
    frame(&ctx, &mut v, vec![press(Key::ArrowDown)]);
    frame(&ctx, &mut v, vec![press(Key::End)]);
    v.session
        .as_mut()
        .unwrap()
        .as_mut()
        .unwrap()
        .request_sort(Sort::Name);
    while v
        .session
        .as_ref()
        .unwrap()
        .as_ref()
        .unwrap()
        .pending_since()
        .is_some()
    {
        frame(&ctx, &mut v, vec![]);
        assert!(Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    frame(&ctx, &mut v, vec![press(Key::ArrowLeft)]);
    while v.session.as_ref().unwrap().as_ref().unwrap().searching() {
        frame(&ctx, &mut v, vec![]);
        assert!(Instant::now() < deadline);
    }
    assert_eq!(v.session.unwrap().unwrap().index(), 79_998);
}

fn image_with_deferred_search_step(ctx: &egui::Context) -> Viewer {
    let mut v = viewer(ctx, None);
    v.gallery.visible = true;
    v.session = Ok(Some(session::Session::synthetic_paths(
        (0..205_000).map(|_| PathBuf::from("tests/images/red.png")),
    )));
    frame(ctx, &mut v, vec![press(Key::Slash)]);
    frame(ctx, &mut v, vec![Event::Text(".png".into())]);
    let deadline = Instant::now() + std::time::Duration::from_secs(8);
    while v.session.as_ref().unwrap().as_ref().unwrap().searching() {
        frame(ctx, &mut v, vec![]);
        assert!(Instant::now() < deadline);
    }
    frame(ctx, &mut v, vec![press(Key::Enter)]);
    while !v.loader.showing_image() {
        frame(ctx, &mut v, vec![]);
        assert!(Instant::now() < deadline);
    }
    v.session
        .as_mut()
        .unwrap()
        .as_mut()
        .unwrap()
        .request_sort(Sort::Name);
    while v
        .session
        .as_ref()
        .unwrap()
        .as_ref()
        .unwrap()
        .pending_since()
        .is_some()
    {
        frame(ctx, &mut v, vec![]);
        assert!(Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    frame(ctx, &mut v, vec![press(Key::ArrowLeft)]);
    assert!(
        v.session
            .as_ref()
            .unwrap()
            .as_ref()
            .unwrap()
            .reordering_matches()
    );
    v
}

#[test]
fn gallery_search_cancels_a_step_on_two_immediate_view_switches() {
    let ctx = egui::Context::default();
    let mut v = image_with_deferred_search_step(&ctx);
    frame(&ctx, &mut v, vec![press(Key::G)]);
    assert!(v.gallery.visible);
    frame(&ctx, &mut v, vec![press(Key::G)]);
    assert!(!v.gallery.visible);
    let deadline = Instant::now() + std::time::Duration::from_secs(8);
    while v.session.as_ref().unwrap().as_ref().unwrap().searching() {
        frame(&ctx, &mut v, vec![]);
        assert!(Instant::now() < deadline);
    }
    frame(&ctx, &mut v, vec![]);
    assert_eq!(v.session.unwrap().unwrap().index(), 0);
}

#[test]
fn gallery_search_cancels_deferred_navigation_when_switching_views() {
    let ctx = egui::Context::default();
    let mut v = image_with_deferred_search_step(&ctx);
    let deadline = Instant::now() + std::time::Duration::from_secs(8);
    frame(&ctx, &mut v, vec![press(Key::G)]);
    assert!(v.gallery.visible);
    while v.session.as_ref().unwrap().as_ref().unwrap().searching() {
        frame(&ctx, &mut v, vec![]);
        assert!(Instant::now() < deadline);
    }
    frame(&ctx, &mut v, vec![press(Key::ArrowRight)]);
    frame(&ctx, &mut v, vec![press(Key::Enter)]);
    frame(&ctx, &mut v, vec![]);
    assert!(!v.gallery.visible);
    assert_eq!(v.session.unwrap().unwrap().index(), 1);
}

#[test]
fn gallery_search_opening_does_not_retarget_a_queued_press() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    frame(&ctx, &mut v, vec![press(Key::G)]);
    let click = |pressed| Event::PointerButton {
        pos: egui::pos2(50., 275.),
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    frame(&ctx, &mut v, vec![click(true), press(Key::Slash)]);
    frame(&ctx, &mut v, vec![click(false)]);
    assert!(v.gallery.visible);
    assert!(ctx.egui_wants_keyboard_input());
}

#[test]
fn gallery_search_floats_over_the_scrolled_grid_and_leaves_the_sides_clickable() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.session = Ok(Some(session::Session::synthetic_paths(
        (0..100).map(|_| PathBuf::from("a.jpg")),
    )));
    let size = egui::vec2(1024., 420.);
    let top = draw_at(&ctx, &mut v, &[Key::G], size);
    let opened = draw_at(&ctx, &mut v, &[Key::Slash], size);
    assert_eq!(outline(&opened), outline(&top));
    draw_at(&ctx, &mut v, &[Key::Escape], size);
    let before = draw_at(&ctx, &mut v, &[Key::End], size);
    draw_at(&ctx, &mut v, &[Key::Slash], size);
    for _ in 0..15 {
        draw_at(&ctx, &mut v, &[], size);
    }
    let after = draw_at(&ctx, &mut v, &[], size);
    assert_eq!(outline(&after), outline(&before));
    assert_eq!(
        scrollbar::thumb(&after).unwrap(),
        scrollbar::thumb(&before).unwrap()
    );
    assert!(label_rect(&after, "Search filenames").left() > 100.);
    let input = egui::RawInput {
        screen_rect: Some(ctx.content_rect()),
        events: [true, false]
            .map(|pressed| Event::PointerButton {
                pos: egui::pos2(55., 24.),
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            })
            .into(),
        ..Default::default()
    };
    let selected = ctx.test_ui(input.clone(), |ui| v.draw(ui, None));
    assert!(v.gallery.visible);
    assert!(!ctx.egui_wants_keyboard_input());
    assert_eq!(v.session.as_ref().unwrap().as_ref().unwrap().index(), 92);
    assert!(outline(&selected).contains(egui::pos2(55., 24.)));
    assert_eq!(scrollbar::thumb(&selected), scrollbar::thumb(&after));
    ctx.test_ui(input, |ui| v.draw(ui, None));
    assert!(!v.gallery.visible);
    assert_eq!(v.session.unwrap().unwrap().index(), 92);
}

#[test]
fn gallery_search_only_frames_the_outer_overlay() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    draw(&ctx, &mut v, &[Key::G]);
    frame(&ctx, &mut v, vec![press(Key::Slash)]);
    for _ in 0..15 {
        frame(&ctx, &mut v, vec![]);
    }
    for events in [vec![], vec![press(Key::ArrowDown)]] {
        let out = frame(&ctx, &mut v, events);
        let text = label_rect(&out, "Search filenames");
        let controls = egui::pos2(480., 69.);
        let frames: Vec<_> = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Rect(r)
                    if r.rect.contains(text.center())
                        && r.stroke.width > 0.
                        && r.fill != Color32::TRANSPARENT =>
                {
                    Some(r.rect)
                }
                _ => None,
            })
            .collect();
        assert_eq!(frames.len(), 1, "{frames:?}");
        assert!(frames[0].contains(controls));
    }
}

fn timed_search(
    ctx: &egui::Context,
    v: &mut Viewer,
    time: f64,
    events: Vec<Event>,
) -> crate::test_ui::TestOutput {
    let input = egui::RawInput {
        time: Some(time),
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(512., 300.),
        )),
        events,
        ..Default::default()
    };
    ctx.test_ui(input, |ui| v.draw(ui, None))
}

fn search_panel(out: &crate::test_ui::TestOutput) -> Option<(f32, u8)> {
    out.shapes.iter().find_map(|s| match &s.shape {
        egui::Shape::Rect(r) if r.rect.width() > 400. && r.corner_radius.nw == 16 => {
            Some((r.rect.top(), r.fill.a()))
        }
        _ => None,
    })
}

#[test]
fn gallery_search_slides_and_fades_both_ways_from_the_first_shortcut() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.gallery.visible = true;
    timed_search(
        &ctx,
        &mut v,
        1.,
        vec![Event::Text("/".into()), Event::Text("t".into())],
    );
    assert!(ctx.egui_wants_keyboard_input());
    assert_eq!(v.session.as_ref().unwrap().as_ref().unwrap().index(), 1);
    let opening = search_panel(&timed_search(&ctx, &mut v, 1.10, vec![])).unwrap();
    let shown = search_panel(&timed_search(&ctx, &mut v, 1.22, vec![])).unwrap();
    assert!(
        opening.0 < shown.0 && 0 < opening.1 && opening.1 < shown.1,
        "{opening:?} {shown:?}"
    );
    timed_search(&ctx, &mut v, 1.3, vec![press(Key::Escape)]);
    assert!(!ctx.egui_wants_keyboard_input());
    let closing = search_panel(&timed_search(
        &ctx,
        &mut v,
        1.38,
        vec![press(Key::ArrowRight)],
    ))
    .unwrap();
    assert!(
        closing.0 < shown.0 && 0 < closing.1 && closing.1 < shown.1,
        "{closing:?} {shown:?}"
    );
    assert_eq!(v.session.as_ref().unwrap().as_ref().unwrap().index(), 2);
    assert!(search_panel(&timed_search(&ctx, &mut v, 1.46, vec![])).is_none());
}

#[test]
fn gallery_filter_panel_stops_requesting_immediate_repaints_when_settled() {
    for reduced in [false, true] {
        let ctx = egui::Context::default();
        if reduced {
            ctx.global_style_mut(|s| s.animation_time = 0.);
        }
        // Drawing the grid would let thumbnail completions wake this viewport.
        let mut gallery = gallery::Gallery::new(None, memory::Budget::new(32 << 20));
        gallery.visible = true;
        let mut find = Some(gallery::Find::default());
        let mut frame = |time, events| {
            let mut input = search_input(events);
            input.time = Some(time);
            ctx.test_ui(input, |ui| {
                gallery.search_input(ui.ctx(), None, false, find.take().as_slice())
            })
        };
        frame(0., vec![]);
        frame(0.3, vec![]);
        frame(0.4, vec![press(Key::Tab)]);
        frame(0.5, vec![press(Key::Enter)]);
        frame(0.6, vec![]);
        frame(0.8, vec![]);
        let shown = frame(1., vec![]);
        assert!(shown.shapes.iter().any(|s| {
            matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == "Match Case")
        }));
        assert!(
            shown.viewport_output[&egui::ViewportId::ROOT].repaint_delay
                > std::time::Duration::ZERO
        );
    }
}

#[test]
fn gallery_filter_panel_animates_both_ways_and_respects_reduced_motion() {
    fn panel(out: &egui::FullOutput) -> Option<(f32, u8)> {
        out.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Rect(r) if r.corner_radius.nw == 17 => Some((r.rect.top(), r.fill.a())),
            _ => None,
        })
    }

    for reduced in [false, true] {
        let ctx = egui::Context::default();
        if reduced {
            ctx.global_style_mut(|s| s.animation_time = 0.);
        }
        let mut v = viewer(&ctx, None);
        v.gallery.visible = true;
        frame(&ctx, &mut v, vec![press(Key::Slash)]);
        let start = search_panel(&frame(&ctx, &mut v, vec![])).unwrap();
        for _ in 0..15 {
            frame(&ctx, &mut v, vec![]);
        }
        let end = search_panel(&frame(&ctx, &mut v, vec![press(Key::Tab)])).unwrap();
        assert_eq!(start == end, reduced);
        frame(&ctx, &mut v, vec![press(Key::Enter)]);
        let opening = panel(&frame(&ctx, &mut v, vec![])).unwrap();
        for _ in 0..20 {
            frame(&ctx, &mut v, vec![]);
        }
        let shown = frame(&ctx, &mut v, vec![]);
        let settled = panel(&shown).unwrap();
        assert_eq!(opening.0 < settled.0 && opening.1 < settled.1, !reduced);
        frame(&ctx, &mut v, vec![press(Key::Escape)]);
        for _ in 0..3 {
            frame(&ctx, &mut v, vec![]);
        }
        let closing = panel(&frame(&ctx, &mut v, vec![]));
        if reduced {
            assert!(closing.is_none());
        } else {
            let closing = closing.unwrap();
            assert!(closing.0 < settled.0 && closing.1 < settled.1);
        }
        for _ in 0..15 {
            frame(&ctx, &mut v, vec![]);
        }
        assert!(panel(&frame(&ctx, &mut v, vec![])).is_none());
    }
}

#[test]
fn gallery_search_protects_the_grid_only_while_the_fading_panel_covers_it() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.gallery.visible = true;
    timed_search(&ctx, &mut v, 1., vec![press(Key::Slash)]);
    timed_search(&ctx, &mut v, 1.22, vec![]);
    timed_search(&ctx, &mut v, 1.30, vec![press(Key::Escape)]);
    let clicks = |button| {
        [true, false]
            .map(|pressed| Event::PointerButton {
                pos: egui::pos2(50., 60.),
                button,
                pressed,
                modifiers: Default::default(),
            })
            .into()
    };
    timed_search(&ctx, &mut v, 1.32, clicks(egui::PointerButton::Primary));
    assert!(v.gallery.visible);
    timed_search(&ctx, &mut v, 1.34, clicks(egui::PointerButton::Secondary));
    assert!(!v.menu.is_open());
    timed_search(&ctx, &mut v, 1.46, vec![]);
    timed_search(&ctx, &mut v, 1.47, clicks(egui::PointerButton::Primary));
    assert!(!v.gallery.visible);
}

fn second_match(pressed: bool) -> Event {
    Event::PointerButton {
        pos: egui::pos2(350., 100.),
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    }
}

#[test]
fn gallery_search_click_selects_the_repeated_occurrence_and_refocusing_rearms_it() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    draw(&ctx, &mut v, &[Key::G]);
    frame(&ctx, &mut v, vec![press(Key::Slash)]);
    frame(&ctx, &mut v, vec![Event::Text("one".into())]);
    frame(&ctx, &mut v, vec![second_match(true)]);
    frame(&ctx, &mut v, vec![]);
    let selected = frame(&ctx, &mut v, vec![second_match(false)]);
    assert!(v.gallery.visible);
    assert!(!ctx.egui_wants_keyboard_input());
    assert!(outline(&selected).contains(egui::pos2(350., 100.)));
    assert_eq!(v.session.as_ref().unwrap().as_ref().unwrap().index(), 3);
    frame(&ctx, &mut v, vec![press(Key::ArrowLeft)]);
    assert_eq!(v.session.as_ref().unwrap().as_ref().unwrap().index(), 0);
    click_control(&ctx, &mut v, "one");
    assert!(ctx.egui_wants_keyboard_input());
    frame(&ctx, &mut v, vec![second_match(true), second_match(false)]);
    assert!(v.gallery.visible);
    frame(&ctx, &mut v, vec![press(Key::Enter)]);
    assert!(!v.gallery.visible);
    let session = v.session.unwrap().unwrap();
    assert_eq!(session.index(), 3);
    assert_eq!(session.matches().len(), 2);
}

#[test]
fn gallery_search_file_drag_does_not_consume_the_first_click() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    draw(&ctx, &mut v, &[Key::G]);
    frame(&ctx, &mut v, vec![press(Key::Slash)]);
    frame(&ctx, &mut v, vec![Event::Text("t".into())]);
    frame(&ctx, &mut v, vec![second_match(true)]);
    frame(
        &ctx,
        &mut v,
        vec![Event::PointerMoved(egui::pos2(300., 100.))],
    );
    assert_eq!(
        v.gallery.drag.offered,
        [std::path::absolute("three").unwrap()]
    );
    assert_eq!(v.session.as_ref().unwrap().as_ref().unwrap().index(), 1);
    frame(
        &ctx,
        &mut v,
        vec![second_match(false), second_match(true), second_match(false)],
    );
    assert!(v.gallery.visible);
    frame(&ctx, &mut v, vec![press(Key::Escape)]);
    assert_eq!(v.session.unwrap().unwrap().index(), 2);
}

#[test]
fn gallery_search_does_not_highlight_a_removed_match_or_its_neighbor() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.gallery.visible = true;
    v.session = Ok(Some(session::Session::first_arrival(
        "root/first.jpg".into(),
        Sort::Original,
    )));
    let send = v.opening.synthetic_arrivals();
    send.send("root/second.jpg".into()).unwrap();
    send.send("root/third.jpg".into()).unwrap();
    frame(&ctx, &mut v, vec![press(Key::Slash)]);
    frame(&ctx, &mut v, vec![Event::Text(".jpg".into())]);
    frame(&ctx, &mut v, vec![second_match(true)]);
    send.send(crate::watch::Change::Remove("root/second.jpg".into()))
        .unwrap();
    frame(&ctx, &mut v, vec![second_match(false)]);
    frame(&ctx, &mut v, vec![]);
    assert!(v.gallery.visible);
    let session = v.session.unwrap().unwrap();
    assert_eq!(session.matches().len(), 2);
    assert_eq!(session.current(), std::path::Path::new("root/first.jpg"));
}

#[test]
fn gallery_search_cancelled_press_cannot_consume_the_next_click_in_the_batch() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    draw(&ctx, &mut v, &[Key::G]);
    frame(&ctx, &mut v, vec![press(Key::Slash)]);
    frame(
        &ctx,
        &mut v,
        vec![
            second_match(true),
            Event::PointerGone,
            second_match(true),
            second_match(false),
        ],
    );
    assert!(v.gallery.visible);
    assert_eq!(v.session.unwrap().unwrap().index(), 1);
}

#[test]
fn gallery_search_enter_uses_the_highlight_at_its_place_in_the_batch() {
    for split in [false, true] {
        for enter_first in [false, true] {
            let ctx = egui::Context::default();
            let mut v = viewer(&ctx, None);
            draw(&ctx, &mut v, &[Key::G]);
            frame(&ctx, &mut v, vec![press(Key::Slash)]);
            frame(&ctx, &mut v, vec![Event::Text("one".into())]);
            let mut events = vec![second_match(true), second_match(false)];
            if split {
                frame(&ctx, &mut v, vec![events.remove(0)]);
            }
            events.insert(
                if enter_first { 0 } else { events.len() },
                press(Key::Enter),
            );
            frame(&ctx, &mut v, events);
            assert!(!v.gallery.visible);
            assert_eq!(
                v.session.unwrap().unwrap().index(),
                if enter_first { 0 } else { 3 }
            );
        }
    }
}

#[test]
fn gallery_search_arrows_follow_a_click_in_the_same_batch() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    draw(&ctx, &mut v, &[Key::G]);
    frame(&ctx, &mut v, vec![press(Key::Slash)]);
    frame(
        &ctx,
        &mut v,
        vec![
            second_match(true),
            second_match(false),
            press(Key::ArrowRight),
            press(Key::Enter),
        ],
    );
    assert!(!v.gallery.visible);
    assert_eq!(v.session.unwrap().unwrap().index(), 2);
}

#[test]
fn gallery_search_uses_focus_shortcuts_before_a_batched_click() {
    for shortcut_first in [true, false] {
        for (refocus, secondary) in [(true, false), (false, false), (true, true)] {
            let ctx = egui::Context::default();
            if secondary {
                ctx.global_style_mut(|s| s.animation_time = 0.);
            }
            let mut v = viewer(&ctx, None);
            draw(&ctx, &mut v, &[Key::G]);
            frame(&ctx, &mut v, vec![press(Key::Slash)]);
            let shortcut = if refocus {
                frame(&ctx, &mut v, vec![press(Key::ArrowDown)]);
                Event::Key {
                    key: Key::F,
                    modifiers: egui::Modifiers::COMMAND,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                }
            } else {
                press(Key::ArrowDown)
            };
            let mut events = vec![second_match(true), second_match(false)];
            events.insert(if shortcut_first { 0 } else { 2 }, shortcut);
            if secondary {
                let panel = frame(&ctx, &mut v, vec![]);
                let top = search_panel(&panel).unwrap().0;
                events.splice(
                    0..0,
                    [true, false].map(|pressed| Event::PointerButton {
                        pos: egui::pos2(256., top + 18.),
                        button: egui::PointerButton::Secondary,
                        pressed,
                        modifiers: Default::default(),
                    }),
                );
            }
            frame(&ctx, &mut v, events);
            assert_eq!(v.gallery.visible, refocus == shortcut_first);
            assert_eq!(
                v.session.unwrap().unwrap().index(),
                if !shortcut_first && !refocus { 3 } else { 1 }
            );
        }
    }
}

#[test]
fn gallery_search_enter_after_a_cancelled_click_cannot_open_another_cell() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    draw(&ctx, &mut v, &[Key::G]);
    frame(&ctx, &mut v, vec![press(Key::Slash)]);
    frame(
        &ctx,
        &mut v,
        vec![
            second_match(true),
            Event::PointerGone,
            second_match(false),
            press(Key::Enter),
        ],
    );
    assert!(v.gallery.visible);
    assert_eq!(v.session.unwrap().unwrap().index(), 0);
}

#[test]
fn gallery_search_refocusing_after_a_click_keeps_the_next_click_in_the_grid() {
    use pureviewer::shortcuts::{Action, Chord};

    for (key, initial_find, grid_focused) in [
        (Key::F, false, false),
        (Key::F, true, false),
        (Key::F, true, true),
        (Key::L, true, true),
    ] {
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx, None);
        if key != Key::F {
            v.shortcuts
                .edit(
                    Action::Search,
                    Some(1),
                    Some(Chord::new(key, egui::Modifiers::COMMAND)),
                )
                .unwrap();
        }
        draw(&ctx, &mut v, &[Key::G]);
        frame(&ctx, &mut v, vec![press(Key::Slash)]);
        if grid_focused {
            frame(&ctx, &mut v, vec![press(Key::ArrowDown)]);
        }
        let find = Event::Key {
            key,
            modifiers: egui::Modifiers::COMMAND,
            physical_key: None,
            pressed: true,
            repeat: false,
        };
        // search_input pairs each press with its release.
        let mut events = vec![
            second_match(true),
            second_match(false),
            find.clone(),
            press(Key::ArrowRight),
        ];
        if initial_find {
            events.insert(0, find);
        }
        frame(&ctx, &mut v, events);
        assert!(v.gallery.visible);
        assert!(ctx.egui_wants_keyboard_input());
        assert_eq!(v.session.as_ref().unwrap().as_ref().unwrap().index(), 1);
        frame(&ctx, &mut v, vec![second_match(true), second_match(false)]);
        assert!(v.gallery.visible);
        assert!(!ctx.egui_wants_keyboard_input());
    }
}

#[test]
fn holding_find_does_not_refocus_search_after_a_thumbnail_click() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    draw(&ctx, &mut v, &[Key::G]);
    frame(&ctx, &mut v, vec![press(Key::Slash)]);
    let find = Event::Key {
        key: Key::F,
        modifiers: egui::Modifiers::COMMAND,
        physical_key: None,
        pressed: true,
        repeat: false,
    };
    let mut input = search_input(vec![second_match(true), second_match(false), find.clone()]);
    // No release before the click, so egui marks the second press as a repeat.
    input.events.insert(0, find);
    ctx.test_ui(input, |ui| v.draw(ui, None));
    assert!(v.gallery.visible);
    assert_eq!(gallery_session(&v).index(), 1);
    assert!(!ctx.egui_wants_keyboard_input());
}

#[test]
fn resort_waits_for_the_scrolled_match_beyond_the_first_search_batch() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.gallery.visible = true;
    v.session = Ok(Some(session::Session::synthetic_paths(
        (0..67_000).map(|_| PathBuf::from("a.jpg")),
    )));
    frame(&ctx, &mut v, vec![press(Key::Slash)]);
    frame(&ctx, &mut v, vec![Event::Text(".jpg".into())]);
    let deadline = Instant::now() + std::time::Duration::from_secs(8);
    let settle = |v: &mut Viewer| loop {
        draw_at(&ctx, v, &[], egui::Vec2::splat(256.));
        let session = v.session.as_ref().unwrap().as_ref().unwrap();
        if session.pending_since().is_none() && !session.searching() {
            break;
        }
        assert!(Instant::now() < deadline);
    };
    settle(&mut v);
    draw_at(&ctx, &mut v, &[Key::ArrowDown], egui::Vec2::splat(256.));
    // Each 256-point row has a four-point gap before the next row.
    gallery_page(&ctx, &mut v, -(66_000. * 260. / 256. + 0.25));
    v.session
        .as_mut()
        .unwrap()
        .as_mut()
        .unwrap()
        .request_sort(Sort::Name);
    settle(&mut v);
    click(&ctx, &mut v, 180.);
    assert_eq!(v.session.unwrap().unwrap().index(), 66_000);
}

#[test]
fn gallery_search_text_contrasts_with_the_overlay_in_both_themes() {
    for theme in [egui::Theme::Light, egui::Theme::Dark] {
        let ctx = egui::Context::default();
        ctx.set_theme(theme);
        let mut v = viewer(&ctx, None);
        draw(&ctx, &mut v, &[Key::G]);
        frame(&ctx, &mut v, vec![press(Key::Slash)]);
        for _ in 0..15 {
            frame(&ctx, &mut v, vec![]);
        }
        let hint = frame(&ctx, &mut v, vec![]);
        frame(&ctx, &mut v, vec![Event::Text("one".into())]);
        let query = frame(&ctx, &mut v, vec![]);
        hint.assert_contrast(theme, &["Search filenames"]);
        query.assert_contrast(theme, &["one"]);
        click_control(&ctx, &mut v, "Filters");
        for size in [egui::vec2(360., 288.), egui::vec2(210., 420.)] {
            for _ in 0..15 {
                draw_at(&ctx, &mut v, &[], size);
            }
            let out = draw_at(&ctx, &mut v, &[], size);
            let labels = ["one", "Path", "Match Case", "Type", "JPEG", "Other"];
            out.assert_contrast(theme, &labels);
            for label in labels {
                let rect = label_rect(&out, label);
                assert!(
                    ctx.content_rect().contains_rect(rect),
                    "{label} at {rect:?}"
                );
            }
            let jpeg = label_rect(&out, "JPEG");
            let gif = label_rect(&out, "GIF");
            assert_eq!(jpeg.center().y == gif.center().y, size.x > 240.);
            assert!(label_rect(&out, "Path").top() > label_rect(&out, "one").bottom());
        }
    }
}

#[test]
fn image_position_follows_filtered_duplicate_occurrences_through_navigation() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.show_file_info = true;
    draw(&ctx, &mut v, &[Key::G]);
    draw(&ctx, &mut v, &[Key::Slash]);
    frame(&ctx, &mut v, vec![Event::Text("one".into())]);
    draw(&ctx, &mut v, &[Key::ArrowDown]);
    draw(&ctx, &mut v, &[Key::End]);
    label_rect(&frame(&ctx, &mut v, vec![]), "2 of 2");
    draw(&ctx, &mut v, &[Key::Enter]);
    assert!(!v.gallery.visible);
    let opened = frame(&ctx, &mut v, vec![]);
    let count = label_rect(&opened, "2 of 2");
    assert!(count.left() < 30. && count.top() < 30.);
    label_rect(&frame(&ctx, &mut v, vec![press(Key::ArrowRight)]), "1 of 2");
}

#[test]
fn reopened_image_view_uses_the_first_match_without_a_surviving_selection() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path();
    for name in ["a.png", "b-hit.png", "c-hit.png"] {
        std::fs::copy("tests/images/red.png", folder.join(name)).unwrap();
    }
    for (selected, expected) in [
        (None, "b-hit.png"),
        (Some("c-hit.png"), "c-hit.png"),
        (Some("removed-hit.png"), "b-hit.png"),
    ] {
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx, None);
        v.session = Ok(None);
        v.gallery.restore_filter(Some(session::Filter {
            text: "hit".into(),
            ..Default::default()
        }));
        let inputs = OpenPaths::new(folder.into(), vec![], Depth::Shallow).sorted(Some(Sort::Name));
        v.opening.reopen(
            inputs,
            1,
            selected.map(|name| (2, folder.join(name))),
            crate::opening::LoadTiming::Now,
        );
        v.opening.restore_image_view = true;
        v.opening
            .start_latest(crate::window::Repaint::current(&ctx));
        let deadline = Instant::now() + std::time::Duration::from_secs(3);
        while v.session.as_ref().unwrap().is_none() {
            assert!(Instant::now() < deadline);
            draw(&ctx, &mut v, &[]);
        }
        assert!(!v.gallery.visible);
        assert_eq!(
            v.session.as_ref().unwrap().as_ref().unwrap().current(),
            folder.join(expected)
        );
    }
}

#[test]
fn restored_image_search_waits_for_late_matches_and_shows_the_grid_if_none_remain() {
    for name in ["last-hit.png", "last.png"] {
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx, None);
        v.session = Ok(Some(session::Session::synthetic_paths(
            std::iter::repeat_n(PathBuf::from("a.png"), 65_536).chain([PathBuf::from(name)]),
        )));
        v.gallery.restore_filter(Some(session::Filter {
            text: "hit".into(),
            ..Default::default()
        }));
        let deadline = Instant::now() + std::time::Duration::from_secs(3);
        loop {
            assert!(Instant::now() < deadline);
            draw(&ctx, &mut v, &[]);
            let session = v.session.as_ref().unwrap().as_ref().unwrap();
            if !session.searching() {
                if name == "last-hit.png" {
                    assert!(!v.gallery.visible);
                    assert_eq!(session.index(), 65_536);
                } else {
                    assert!(v.gallery.visible);
                    assert_eq!(session.matches().len(), 0);
                }
                break;
            }
        }
    }
}

#[test]
fn about_returns_to_the_focused_gallery_search_without_a_copy_target() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    draw(&ctx, &mut v, &[Key::G]);
    frame(&ctx, &mut v, vec![press(Key::Slash)]);
    frame(&ctx, &mut v, vec![Event::Text("absent".into())]);
    let focus = ctx.memory(|m| m.focused()).unwrap();
    frame(
        &ctx,
        &mut v,
        [true, false]
            .map(|pressed| Event::PointerButton {
                pos: egui::pos2(45., 120.),
                button: egui::PointerButton::Secondary,
                pressed,
                modifiers: Default::default(),
            })
            .to_vec(),
    );
    let menu = frame(&ctx, &mut v, vec![]);
    label_rect(&menu, "Copy Image");
    label_rect(&menu, "About PureViewer");
    frame(
        &ctx,
        &mut v,
        vec![press(Key::ArrowUp), press(Key::ArrowUp), press(Key::Enter)],
    );
    frame(&ctx, &mut v, vec![]);
    label_rect(&frame(&ctx, &mut v, vec![]), "Developed by");
    frame(&ctx, &mut v, vec![press(Key::Escape)]);
    frame(&ctx, &mut v, vec![]);
    label_rect(&frame(&ctx, &mut v, vec![]), "No matches");
    assert!(v.gallery.visible);
    assert_eq!(ctx.memory(|m| m.focused()), Some(focus));
}

#[test]
fn short_gallery_keeps_the_query_and_scrolling_filters_visible_beside_window_controls() {
    for size in [egui::vec2(176., 128.), egui::vec2(160., 120.)] {
        let ctx = egui::Context::default();
        ctx.global_style_mut(|s| s.animation_time = 0.);
        let mut v = viewer(&ctx, None);
        draw_at(&ctx, &mut v, &[Key::G], size);
        draw_at(&ctx, &mut v, &[Key::Slash], size);
        ctx.test_ui(
            egui::RawInput {
                events: vec![Event::Text("one".into())],
                ..Default::default()
            },
            |ui| v.draw(ui, None),
        );
        let mut key = |keys| draw_at(&ctx, &mut v, keys, size);
        let out = key(&[]);
        let query = label_rect(&out, "one");
        assert!(
            out.shapes
                .iter()
                .any(|s| matches!(&s.shape, egui::Shape::Text(t)
            if t.galley.text() == "one" && s.clip_rect.contains_rect(query))),
            "query clipped at {size:?}"
        );
        key(&[Key::Tab]);
        key(&[Key::Enter]);
        let path = label_rect(&key(&[]), "Path");
        assert!(ctx.content_rect().contains_rect(path), "{path:?}");
        for _ in 0..10 {
            key(&[Key::Tab]);
        }
        let other = label_rect(&key(&[]), "Other");
        assert!(ctx.content_rect().contains_rect(other), "{other:?}");
    }
}

#[test]
fn customized_shortcuts_reuse_keys_across_views_and_leave_search_text_alone() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    std::fs::write(&path, "[shortcuts]\nnext_image = ['N']\nmove_right = ['N']\ntoggle_gallery = ['B']\nsearch_gallery = ['S']").unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(pureviewer::preferences::Store::new(path)));
    draw(&ctx, &mut v, &[Key::B]);
    assert!(v.gallery.visible);
    draw(&ctx, &mut v, &[Key::N, Key::Enter]);
    assert!(!v.gallery.visible);
    assert_eq!(gallery_session(&v).index(), 1);
    draw(&ctx, &mut v, &[Key::N]);
    assert_eq!(gallery_session(&v).index(), 2);
    draw(&ctx, &mut v, &[Key::B]);
    frame(
        &ctx,
        &mut v,
        vec![press(Key::Slash), Event::Text("/".into())],
    );
    assert!(!v.gallery.search_visible());
    frame(
        &ctx,
        &mut v,
        vec![
            press(Key::S),
            Event::Text("s".into()),
            Event::Text("two".into()),
        ],
    );
    assert!(v.gallery.search_visible());
    assert_eq!(gallery_session(&v).matches().len(), 1);
    frame(&ctx, &mut v, vec![press(Key::B), Event::Text("b".into())]);
    assert!(v.gallery.visible);
    assert_eq!(gallery_session(&v).matches().len(), 0);
}

#[test]
fn customized_slash_moves_once_and_replaced_settings_chord_stays_inactive_while_typing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    std::fs::write(
        &path,
        "[shortcuts]\nmove_right = ['Slash']\nsettings = ['J']\nsearch_gallery = ['S']",
    )
    .unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(pureviewer::preferences::Store::new(path)));
    draw(&ctx, &mut v, &[Key::G]);
    frame(
        &ctx,
        &mut v,
        vec![press(Key::Slash), Event::Text("/".into())],
    );
    assert_eq!(gallery_session(&v).index(), 1);
    assert!(!v.gallery.search_visible());
    frame(&ctx, &mut v, vec![press(Key::S), Event::Text("s".into())]);
    assert!(ctx.text_edit_focused());
    frame(&ctx, &mut v, vec![press(Key::J), Event::Text("j".into())]);
    assert!(v.settings.is_none());
    let mut old = press(Key::Comma);
    if let Event::Key { modifiers, .. } = &mut old {
        *modifiers = if cfg!(target_os = "macos") {
            egui::Modifiers::MAC_CMD
        } else {
            egui::Modifiers::CTRL
        };
    }
    frame(&ctx, &mut v, vec![old]);
    assert!(v.settings.is_none());
}

#[test]
fn restored_search_finishes_under_live_arrivals_and_keeps_the_selected_duplicate() {
    const INITIAL_COUNT: usize = 80_000;
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    let mut session =
        session::Session::synthetic_paths((0..INITIAL_COUNT).map(|_| PathBuf::from("page.png")));
    session.enable_roots(std::sync::Arc::new([(1, PathBuf::from("album"))].into()));
    session.select(INITIAL_COUNT - 1);
    let selected = session.current_occurrence();
    v.session = Ok(Some(session));
    v.gallery.visible = true;
    v.gallery.restore_filter(Some(session::Filter {
        text: "page".into(),
        ..Default::default()
    }));
    v.gallery.preserve_selection();
    let send = v.opening.synthetic_arrivals();

    v.update_collection(&ctx, false);
    assert!(gallery_session(&v).searching());
    let deadline = Instant::now() + std::time::Duration::from_secs(8);
    let mut added = 0;
    while gallery_session(&v).searching() {
        added += 1;
        send.try_send(PathBuf::from(format!("album/page{added}.png")).into())
            .unwrap();
        v.update_collection(&ctx, false);
        assert_eq!(gallery_session(&v).len(), INITIAL_COUNT);
        assert_eq!(gallery_session(&v).current_occurrence(), selected);
        assert!(Instant::now() < deadline);
    }
    assert_eq!(gallery_session(&v).matches().len(), INITIAL_COUNT);
    while gallery_session(&v).searching() || gallery_session(&v).len() < INITIAL_COUNT + added {
        v.update_collection(&ctx, false);
        assert!(Instant::now() < deadline);
    }
    assert_eq!(gallery_session(&v).matches().len(), INITIAL_COUNT + added);
    assert_eq!(gallery_session(&v).current_occurrence(), selected);
}

#[test]
fn gallery_search_refocus_after_a_cancelled_close_or_grip_click_precedes_the_thumbnail_click() {
    for grip in [false, true] {
        let ctx = egui::Context::default();
        ctx.global_style_mut(|s| s.animation_time = 0.);
        let mut v = viewer(&ctx, None);
        draw(&ctx, &mut v, &[Key::G]);
        frame(&ctx, &mut v, vec![press(Key::Slash)]);
        frame(&ctx, &mut v, vec![press(Key::ArrowDown)]);
        let button = |pressed, y| Event::PointerButton {
            pos: egui::pos2(if grip { 256. } else { 487. }, y),
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        let mut events = if grip {
            vec![button(true, 25.), button(false, 25.)]
        } else {
            frame(&ctx, &mut v, vec![button(true, 25.)]);
            vec![button(false, 120.)]
        };
        assert!(!ctx.text_edit_focused());
        events.extend([
            Event::Key {
                key: Key::F,
                modifiers: egui::Modifiers::COMMAND,
                physical_key: None,
                pressed: true,
                repeat: false,
            },
            second_match(true),
            second_match(false),
        ]);
        frame(&ctx, &mut v, events);
        assert!(v.gallery.visible, "grip={grip}");
        assert_eq!(gallery_session(&v).index(), 1);
    }
}

#[test]
fn switching_gallery_views_reapplies_the_query_without_enabling_path() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.session = Ok(Some(session::Session::synthetic_paths(
        [
            "Sunrise/SUNFLOWERS/01.png",
            "Sunrise/SUNFLOWERS/deep/02.jpg",
            "Sunrise/sun.png",
            "Sunrise/other.png",
        ]
        .into_iter()
        .map(Into::into),
    )));
    draw(&ctx, &mut v, &[Key::G]);
    frame(&ctx, &mut v, vec![press(Key::Slash)]);
    let toggle = |v: &mut Viewer| click_at(&ctx, v, egui::pos2(484., 272.));
    toggle(&mut v);
    label_rect(&frame(&ctx, &mut v, vec![]), "Search files and folders");
    toggle(&mut v);
    label_rect(&frame(&ctx, &mut v, vec![]), "Search filenames");
    frame(&ctx, &mut v, vec![press(Key::Slash)]);
    frame(&ctx, &mut v, vec![Event::Text("sun".into())]);
    let count = |v: &Viewer| gallery_session(v).matches().len();
    assert_eq!(count(&v), 1);
    toggle(&mut v);
    assert_eq!(count(&v), 3);
    toggle(&mut v);
    assert_eq!(count(&v), 1);
    toggle(&mut v);
    assert_eq!(count(&v), 3);
    click_control(&ctx, &mut v, "Filters");
    click_control(&ctx, &mut v, "Match Case");
    assert_eq!(count(&v), 1);
    click_control(&ctx, &mut v, "Match Case");
    click_control(&ctx, &mut v, "PNG");
    assert_eq!(count(&v), 2);
    click_control(&ctx, &mut v, "Path");
    assert_eq!(count(&v), 3);
    click_control(&ctx, &mut v, "Path");
    assert_eq!(count(&v), 2);
}

#[test]
fn gallery_search_folds_and_reverses_without_resetting_results() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.gallery.visible = true;
    timed_search(
        &ctx,
        &mut v,
        1.,
        vec![Event::Text("/".into()), Event::Text("two".into())],
    );
    timed_search(&ctx, &mut v, 1.3, vec![]);
    assert_eq!(gallery_session(&v).matches().len(), 1);
    timed_search(
        &ctx,
        &mut v,
        1.4,
        search_input(vec![press(Key::Escape)]).events,
    );
    assert_eq!(gallery_session(&v).matches().len(), 1);
    let half = search_panel(&timed_search(&ctx, &mut v, 1.475, vec![])).unwrap();
    let reverse =
        search_panel(&timed_search(&ctx, &mut v, 1.475, vec![press(Key::Slash)])).unwrap();
    assert_eq!(half, reverse);
    timed_search(&ctx, &mut v, 1.8, vec![]);
    timed_search(
        &ctx,
        &mut v,
        1.9,
        search_input(vec![press(Key::Escape)]).events,
    );
    let folded = timed_search(&ctx, &mut v, 2.2, vec![]);
    assert!(search_panel(&folded).is_none());
    assert!(label_rect(&folded, "two").left() < 160.);
    assert_eq!(gallery_session(&v).matches().len(), 1);
    timed_search(
        &ctx,
        &mut v,
        2.3,
        search_input(vec![press(Key::Escape)]).events,
    );
    assert_eq!(gallery_session(&v).matches().len(), 4);
}

#[test]
fn gallery_search_pill_clicks_reopen_and_clear_without_opening_a_thumbnail() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.gallery.visible = true;
    v.show_file_info = true;
    frame(
        &ctx,
        &mut v,
        vec![Event::Text("/".into()), Event::Text("two".into())],
    );
    for _ in 0..18 {
        frame(&ctx, &mut v, vec![]);
    }
    click_at(&ctx, &mut v, egui::pos2(480., 69.));
    for _ in 0..18 {
        frame(&ctx, &mut v, vec![]);
    }
    let folded = frame(&ctx, &mut v, vec![]);
    assert!(search_panel(&folded).is_none());
    let label = label_rect(&folded, "two");
    click_at(&ctx, &mut v, label.center());
    for _ in 0..18 {
        frame(&ctx, &mut v, vec![]);
    }
    assert!(search_panel(&frame(&ctx, &mut v, vec![])).is_some());
    assert!(ctx.egui_wants_keyboard_input());
    frame(&ctx, &mut v, vec![press(Key::Escape)]);
    for _ in 0..18 {
        frame(&ctx, &mut v, vec![]);
    }
    click_at(&ctx, &mut v, label.right_center() + egui::vec2(17., 0.));
    assert!(v.gallery.visible);
    assert_eq!(gallery_session(&v).matches().len(), 4);
}

#[test]
fn collapsed_search_is_visible_without_info_even_with_no_results_and_reduced_motion() {
    let ctx = egui::Context::default();
    ctx.global_style_mut(|s| s.animation_time = 0.);
    let mut v = viewer(&ctx, None);
    v.show_file_info = false;
    v.gallery.visible = true;
    frame(&ctx, &mut v, vec![press(Key::Slash)]);
    frame(&ctx, &mut v, vec![Event::Text("夏日".into())]);
    let folded = frame(&ctx, &mut v, vec![press(Key::Escape)]);
    assert!(search_panel(&folded).is_none());
    assert_eq!(gallery_session(&v).matches().len(), 0);
    let pill = label_rect(&folded, "夏日");
    assert!(pill.left() < 100.);
    assert!(!pill.intersects(label_rect(&folded, "No matches")));
    click_at(&ctx, &mut v, pill.center());
    assert!(search_panel(&frame(&ctx, &mut v, vec![])).is_some());
    assert_eq!(v.gallery.saved_filter().unwrap().text, "夏日");
    assert!(ctx.text_edit_focused());
}

#[test]
fn a_second_click_on_the_fading_clear_button_does_not_open_an_image() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.gallery.visible = true;
    frame(&ctx, &mut v, vec![press(Key::Slash)]);
    frame(&ctx, &mut v, vec![Event::Text("two".into())]);
    frame(&ctx, &mut v, vec![press(Key::Escape)]);
    for _ in 0..15 {
        frame(&ctx, &mut v, vec![]);
    }
    let clear =
        label_rect(&frame(&ctx, &mut v, vec![]), "two").right_center() + egui::vec2(17., 0.);
    click_at(&ctx, &mut v, clear);
    click_at(&ctx, &mut v, clear);
    assert!(v.gallery.visible);
    assert!(v.gallery.saved_filter().is_none());
}

#[test]
fn reopening_search_ignores_the_fading_clear_target() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.gallery.visible = true;
    v.gallery.frame_enabled = false;
    frame(&ctx, &mut v, vec![press(Key::Slash)]);
    frame(&ctx, &mut v, vec![Event::Text("two".into())]);
    frame(&ctx, &mut v, vec![press(Key::Escape)]);
    for _ in 0..15 {
        frame(&ctx, &mut v, vec![]);
    }
    let clear =
        label_rect(&frame(&ctx, &mut v, vec![]), "two").right_center() + egui::vec2(17., 0.);
    frame(&ctx, &mut v, vec![press(Key::Slash)]);
    click_at(&ctx, &mut v, clear);
    assert_eq!(gallery_session(&v).matches().len(), 1);
    assert!(v.gallery.saved_filter().is_some());
}

#[test]
fn collapsed_search_leaves_room_for_the_pill_below_snapshot_details() {
    let ctx = egui::Context::default();
    ctx.global_style_mut(|s| s.animation_time = 0.);
    let mut v = viewer(&ctx, None);
    v.show_file_info = true;
    v.gallery.visible = true;
    v.opening
        .silent_folders(std::sync::Arc::new([(0, "input".into())].into()), None);
    v.opening
        .set_coverage(0, opening::Coverage::Snapshot("Notifications unavailable"));
    let size = egui::vec2(300., 128.);
    draw_at(&ctx, &mut v, &[], size);
    draw_at(&ctx, &mut v, &[Key::Tab], size);
    draw_at(&ctx, &mut v, &[Key::Enter], size);
    v.gallery.restore_filter(Some(session::Filter {
        text: "two".into(),
        ..Default::default()
    }));
    draw_at(&ctx, &mut v, &[], size);
    draw_at(&ctx, &mut v, &[Key::Escape], size);
    let out = draw_at(&ctx, &mut v, &[], size);
    let pill = label_rect(&out, "two");
    assert!(pill.bottom() <= size.y - 8., "{pill:?}");
    assert!(!refresh::panel_rect(&out).intersects(pill));
}

#[test]
fn gallery_search_clearing_text_reveals_the_selected_duplicate() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.gallery.visible = true;
    v.session = Ok(Some(session::Session::synthetic_paths((0..100).map(|i| {
        PathBuf::from(if i % 2 == 0 { "skip.png" } else { "hit.jpg" })
    }))));
    frame(&ctx, &mut v, vec![press(Key::Slash)]);
    frame(&ctx, &mut v, vec![Event::Text("h".into())]);
    assert_eq!(gallery_session(&v).matches().len(), 50);
    frame(&ctx, &mut v, vec![press(Key::ArrowDown)]);
    frame(&ctx, &mut v, vec![press(Key::End)]);
    assert_eq!(gallery_session(&v).index(), 99);
    frame(&ctx, &mut v, vec![press(Key::Slash)]);
    let cleared = frame(&ctx, &mut v, vec![press(Key::Backspace)]);
    assert_eq!(gallery_session(&v).matches().len(), 100);
    assert_eq!(gallery_session(&v).index(), 99);
    assert!(ctx.content_rect().intersects(outline(&cleared)));
    assert!(ctx.egui_wants_keyboard_input());
}

#[test]
fn gallery_search_edits_keep_a_late_match_until_its_rank_settles() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.gallery.visible = true;
    v.session = Ok(Some(session::Session::synthetic_paths((0..70_000).map(
        |i| PathBuf::from(if i % 2 == 0 { "hat.png" } else { "hit.png" }),
    ))));
    frame(&ctx, &mut v, vec![press(Key::End)]);
    frame(&ctx, &mut v, vec![press(Key::Slash)]);
    let deadline = Instant::now() + std::time::Duration::from_secs(8);
    for event in [
        Event::Text("h".into()),
        Event::Text("i".into()),
        press(Key::Backspace),
    ] {
        let out = frame(&ctx, &mut v, vec![event]);
        assert!(gallery_session(&v).searching());
        assert_eq!(gallery_session(&v).index(), 69_999);
        assert!(ctx.content_rect().intersects(outline(&out)));
    }
    while gallery_session(&v).searching() {
        let out = frame(&ctx, &mut v, vec![]);
        assert_eq!(gallery_session(&v).index(), 69_999);
        assert!(ctx.content_rect().intersects(outline(&out)));
        assert!(Instant::now() < deadline);
    }
    assert_eq!(gallery_session(&v).matches().len(), 70_000);
    frame(&ctx, &mut v, vec![Event::Text("at".into())]);
    assert_eq!(gallery_session(&v).index(), 0);
}

#[test]
fn gallery_search_clear_button_keeps_types_and_does_not_revive_a_missing_match() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.gallery.visible = true;
    v.session = Ok(Some(session::Session::synthetic_paths((0..100).map(|i| {
        PathBuf::from(if i % 2 == 0 { "skip.jpg" } else { "hit.png" })
    }))));
    frame(&ctx, &mut v, vec![press(Key::Slash)]);
    click_control(&ctx, &mut v, "Filters");
    click_control(&ctx, &mut v, "PNG");
    frame(&ctx, &mut v, vec![press(Key::Escape)]);
    frame(&ctx, &mut v, vec![Event::Text("hit".into())]);
    frame(&ctx, &mut v, vec![press(Key::ArrowDown)]);
    frame(&ctx, &mut v, vec![press(Key::End)]);
    frame(&ctx, &mut v, vec![press(Key::Slash)]);
    click_control(&ctx, &mut v, "Clear text");
    assert!(ctx.egui_wants_keyboard_input());
    assert_eq!(gallery_session(&v).matches().len(), 50);
    assert_eq!(gallery_session(&v).index(), 99);
    frame(&ctx, &mut v, vec![Event::Text("hit".into())]);
    let mut select_all = press(Key::A);
    if let Event::Key { modifiers, .. } = &mut select_all {
        *modifiers = egui::Modifiers::COMMAND;
    }
    frame(&ctx, &mut v, vec![select_all, press(Key::Backspace)]);
    assert_eq!(v.gallery.saved_filter().unwrap().text, "");
    assert_eq!(gallery_session(&v).index(), 99);
    frame(&ctx, &mut v, vec![Event::Text("missing".into())]);
    assert_eq!(gallery_session(&v).matches().len(), 0);
    frame(&ctx, &mut v, vec![press(Key::Enter)]);
    assert!(v.gallery.visible);
    click_control(&ctx, &mut v, "Clear text");
    assert_eq!(gallery_session(&v).index(), 1);
}

#[test]
fn editing_as_a_sort_publishes_only_follows_a_highlighted_match() {
    for empty in [false, true] {
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx, None);
        v.gallery.visible = true;
        v.session = Ok(Some(session::Session::synthetic_paths(
            ["b.png", "c.png", "a.png"].into_iter().map(PathBuf::from),
        )));
        gallery_sort(&ctx, &mut v, Sort::Name);
        frame(&ctx, &mut v, vec![press(Key::End)]);
        frame(&ctx, &mut v, vec![press(Key::Slash)]);
        frame(&ctx, &mut v, vec![Event::Text("p".into())]);
        assert!(gallery_session(&v).current().ends_with("c.png"));
        if empty {
            frame(&ctx, &mut v, vec![Event::Text("z".into())]);
            assert_eq!(gallery_session(&v).matches().len(), 0);
        }
        // Original order publishes synchronously on the next frame.
        v.session
            .as_mut()
            .unwrap()
            .as_mut()
            .unwrap()
            .request_sort(Sort::Original);
        let edit = if empty {
            press(Key::Backspace)
        } else {
            Event::Text("n".into())
        };
        frame(&ctx, &mut v, vec![edit]);
        assert_eq!(gallery_session(&v).sort(), Sort::Original);
        assert_eq!(gallery_session(&v).matches().len(), 3);
        assert!(
            gallery_session(&v)
                .current()
                .ends_with(if empty { "b.png" } else { "c.png" })
        );
    }
}

#[test]
fn right_then_enter_opens_the_next_published_match_while_typing_results_arrive() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.gallery.visible = true;
    v.session = Ok(Some(session::Session::synthetic_paths(
        (0..200_000).map(|_| PathBuf::from("hit.png")),
    )));
    frame(&ctx, &mut v, vec![press(Key::Slash)]);
    frame(&ctx, &mut v, vec![Event::Text("hit".into())]);
    frame(&ctx, &mut v, vec![press(Key::ArrowDown)]);
    assert!(gallery_session(&v).matches().len() > 1);
    frame(
        &ctx,
        &mut v,
        vec![press(Key::ArrowRight), press(Key::Enter)],
    );
    assert!(gallery_session(&v).searching());
    assert!(!v.gallery.visible);
    assert_eq!(gallery_session(&v).index(), 1);
}
