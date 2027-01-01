use super::*;
use crate::test_ui::TestContext;
use egui::{Event, Key};
fn viewer(ctx: &egui::Context, store: Option<pureviewer::preferences::Store>) -> Viewer {
    let config = ViewerConfig {
        store,
        budget: memory::Budget::new(32 << 20),
        prefetch: [0; 2],
        alpha: false,
    };
    let mut viewer = config.viewer(ctx, egui::ViewportId::ROOT);
    viewer.session = OpenPaths::new(
        "one".into(),
        vec!["two".into(), "three".into(), "one".into()],
        Depth::Shallow,
    )
    .open(&Default::default())
    .map(Some);
    viewer
}
fn draw(ctx: &egui::Context, viewer: &mut Viewer, keys: &[Key]) {
    draw_at(ctx, viewer, keys, egui::vec2(512., 256.));
}
fn draw_at(
    ctx: &egui::Context,
    viewer: &mut Viewer,
    keys: &[Key],
    size: egui::Vec2,
) -> crate::test_ui::TestOutput {
    let mut input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
        ..Default::default()
    };
    for &key in keys {
        for pressed in [true, false] {
            input.events.push(Event::Key {
                key,
                pressed,
                physical_key: None,
                repeat: false,
                modifiers: Default::default(),
            })
        }
    }
    ctx.test_ui(input, |ui| viewer.draw(ui, None))
}

fn tab_strip_style(out: &egui::FullOutput) -> (Color32, egui::Stroke) {
    out.shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Rect(r) if r.rect.left() == 10. && r.rect.width() == 28. => {
                Some((r.fill, r.stroke))
            }
            _ => None,
        })
        .expect("tab strip")
}

fn outline(out: &crate::test_ui::TestOutput) -> egui::Rect {
    out.shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Rect(r) if r.stroke.color == egui::Color32::LIGHT_GRAY => {
                Some(r.rect.intersect(s.clip_rect))
            }
            _ => None,
        })
        .unwrap()
}

#[test]
fn gallery_shares_the_full_width_even_for_an_incomplete_first_row() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    let frame = draw_at(&ctx, &mut v, &[Key::G, Key::End], egui::vec2(1096., 600.));
    assert_eq!(
        outline(&frame),
        egui::Rect::from_min_max(egui::pos2(825., 0.), egui::pos2(1096., 271.))
    );
    let frame = draw_at(&ctx, &mut v, &[Key::Home], egui::vec2(1370., 600.));
    assert_eq!(
        outline(&frame),
        egui::Rect::from_min_max(egui::pos2(0., 0.), egui::pos2(270.8, 270.8))
    );
}

#[test]
fn gallery_keeps_spacing_between_rows_and_scrolls_the_last_tile_flush() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    std::fs::write(&path, "thumbnail_spacing = 16").unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(pureviewer::preferences::Store::new(path)));
    let size = egui::vec2(512., 300.);
    let first = draw_at(&ctx, &mut v, &[Key::G], size);
    let last = draw_at(&ctx, &mut v, &[Key::End], size);
    assert_eq!(
        outline(&first),
        egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::splat(248.))
    );
    assert_eq!(
        outline(&last),
        egui::Rect::from_min_max(egui::pos2(264., 52.), egui::pos2(512., 300.))
    );
}

#[test]
fn gallery_fits_the_last_column_at_fractional_scale_for_every_preference() {
    for spacing in [4, 8, 16] {
        for framed in [false, true] {
            // Keep each viewer’s asynchronous size saves out of the next layout case.
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("preferences.toml");
            let inset = if framed { 0. } else { spacing as f32 * 0.5 };
            std::fs::write(
                &path,
                format!("thumbnail_spacing = {spacing}\ngallery_frame = {framed}"),
            )
            .unwrap();
            let ctx = egui::Context::default();
            let mut v = viewer(&ctx, Some(pureviewer::preferences::Store::new(path)));
            v.session = OpenPaths::new("one".into(), vec!["one".into(); 12], Depth::Shallow)
                .open(&Default::default())
                .map(Some);
            ctx.set_pixels_per_point(1.25);
            draw(&ctx, &mut v, &[Key::G, Key::Minus, Key::Minus]);
            // 1,251 physical pixels across, from the 128 through 512 point settings.
            for (step, columns) in [8, 5, 4, 3, 3, 2].into_iter().enumerate() {
                let mut keys = vec![Key::Home];
                if step > 0 {
                    keys.push(Key::Plus);
                }
                keys.extend(std::iter::repeat_n(Key::ArrowRight, columns - 1));
                let frame = draw_at(&ctx, &mut v, &keys, egui::vec2(1000.8, 600.));
                assert_eq!(frame.pixels_per_point, 1.25);
                let rect = outline(&frame);
                assert_eq!(rect.top(), inset);
                assert!((ctx.content_rect().right() - rect.right() - inset).abs() < 0.001);
                assert!((rect.width() - rect.height()).abs() < 0.001);
            }
        }
    }
}

#[test]
fn gallery_keeps_the_highlight_at_its_scroll_anchor_across_column_changes() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.session = OpenPaths::new("one".into(), vec!["one".into(); 30], Depth::Shallow)
        .open(&Default::default())
        .map(Some);
    let mut keys = vec![Key::G];
    keys.extend([Key::ArrowDown; 4]);
    let first = draw_at(&ctx, &mut v, &keys, egui::vec2(768., 600.));
    let top = outline(&first).top();
    assert!((top - 346.6667).abs() < 0.01);
    let wider = draw_at(&ctx, &mut v, &[], egui::vec2(1024., 600.));
    assert!((outline(&wider).top() - top).abs() < 0.01);
    let smaller = draw_at(&ctx, &mut v, &[Key::Minus], egui::vec2(1024., 600.));
    assert!((outline(&smaller).top() - top).abs() < 0.01);
    assert_eq!(v.session.unwrap().unwrap().index(), 12);
}

#[test]
fn gallery_pages_keep_the_column_and_reveal_the_selected_occurrence() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.session = OpenPaths::new("one".into(), vec!["one".into(); 12], Depth::Shallow)
        .open(&Default::default())
        .map(Some);
    draw(&ctx, &mut v, &[Key::G, Key::ArrowRight]);
    let size = egui::vec2(768., 600.);
    for (key, expected) in [
        (Key::PageDown, 7),
        (Key::PageUp, 1),
        (Key::PageUp, 1),
        (Key::PageDown, 7),
        (Key::PageDown, 12),
        (Key::PageDown, 12),
        (Key::Home, 0),
        (Key::End, 12),
    ] {
        let out = draw_at(&ctx, &mut v, &[key], size);
        assert_eq!(
            v.session.as_ref().unwrap().as_ref().unwrap().index(),
            expected
        );
        let tile = outline(&out);
        assert!((tile.width() - 253.33333).abs() < 0.001);
        assert!((tile.height() - tile.width()).abs() < 0.001);
    }
    draw(
        &ctx,
        &mut v,
        &[Key::Plus, Key::PageUp, Key::PageUp, Key::Enter],
    );
    assert!(!v.gallery.visible);
    assert_eq!(v.session.as_ref().unwrap().as_ref().unwrap().index(), 8);
}
#[test]
fn gallery_enter_opens_selected_row_and_return_tracks_current_image() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    draw(&ctx, &mut v, &[Key::G]);
    draw(&ctx, &mut v, &[Key::ArrowDown, Key::Enter]);
    assert_eq!(
        v.session.as_ref().unwrap().as_ref().unwrap().current(),
        std::path::Path::new("three")
    );
    draw(&ctx, &mut v, &[Key::ArrowRight]);
    draw(&ctx, &mut v, &[Key::G]);
    draw(&ctx, &mut v, &[Key::ArrowUp, Key::Enter]);
    assert_eq!(
        v.session.as_ref().unwrap().as_ref().unwrap().current(),
        std::path::Path::new("two")
    );
}

#[test]
fn gallery_saves_size_within_bounds() {
    let dir = tempfile::tempdir().unwrap();
    let store = pureviewer::preferences::Store::new(dir.path().join("preferences.toml"));
    let ctx = egui::Context::default();
    let close_after_save = |mut v: Viewer| {
        let deadline = Instant::now() + std::time::Duration::from_secs(3);
        while v.gallery.poll_thumbnail_size().pending {
            assert!(Instant::now() < deadline, "thumbnail size save timed out");
            std::thread::yield_now();
        }
    };
    let mut v = viewer(&ctx, Some(store.clone()));
    draw(&ctx, &mut v, &[Key::G, Key::Plus]);
    close_after_save(v);
    assert_eq!(store.read().unwrap().thumbnail_size, 320);
    let mut v = viewer(&ctx, Some(store.clone()));
    draw(&ctx, &mut v, &[Key::G, Key::Minus]);
    close_after_save(v);
    assert_eq!(store.read().unwrap().thumbnail_size, 256);
    for (key, size) in [(Key::Minus, 128), (Key::Plus, 512)] {
        let mut v = viewer(&ctx, Some(store.clone()));
        draw(&ctx, &mut v, &[Key::G]);
        draw(&ctx, &mut v, &[key; 8]);
        close_after_save(v);
        assert_eq!(store.read().unwrap().thumbnail_size, size);
    }
}

#[test]
fn gallery_only_uploads_visible_cells_and_retains_the_oriented_selection() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    let file = PathBuf::from("tests/images/corners-rotate.png");
    v.session = OpenPaths::new(file.clone(), vec!["missing".into(), file], Depth::Shallow)
        .open(&Default::default())
        .map(Some);
    draw(&ctx, &mut v, &[Key::G]);
    let mut uploads = vec![];
    for _ in 0..100 {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(512., 256.),
            )),
            ..Default::default()
        };
        let out = ctx.test_ui(input, |ui| v.draw(ui, None));
        uploads.extend(
            out.uploads()
                .filter(|(_, d)| d.image.resolution() == [2, 3])
                .map(|(id, _)| id),
        );
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert_eq!(uploads.len(), 1);
    let out = ctx.test_ui(
        egui::RawInput {
            events: vec![Event::Key {
                key: Key::G,
                pressed: true,
                physical_key: None,
                repeat: false,
                modifiers: Default::default(),
            }],
            ..Default::default()
        },
        |ui| v.draw(ui, None),
    );
    assert!(!out.textures_delta.free.contains(&uploads[0]));
}

fn open_sort_submenu(ctx: &egui::Context, v: &mut Viewer) {
    let _ = ctx.test_ui(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(512., 256.),
            )),
            events: vec![Event::PointerButton {
                // The gap has no copy target, so Down skips Copy Image.
                pos: egui::pos2(256., 120.),
                button: egui::PointerButton::Secondary,
                pressed: true,
                modifiers: Default::default(),
            }],
            ..Default::default()
        },
        |ui| v.draw(ui, None),
    );
    assert!(v.menu.is_open());
    let selected = v.session.as_ref().unwrap().as_ref().unwrap().index();
    draw(ctx, v, &[Key::Home, Key::PageDown, Key::End]);
    assert_eq!(
        v.session.as_ref().unwrap().as_ref().unwrap().index(),
        selected
    );
    draw(ctx, v, &[Key::ArrowDown, Key::ArrowRight]);
}

fn gallery_session(v: &Viewer) -> &session::Session {
    v.session.as_ref().unwrap().as_ref().unwrap()
}

fn gallery_sort(ctx: &egui::Context, v: &mut Viewer, sort: Sort) {
    choose_gallery_order(ctx, v, menu::Action::Sort(sort));
}

fn choose_gallery_order(ctx: &egui::Context, v: &mut Viewer, action: menu::Action) {
    let row = menu::SORTS
        .into_iter()
        .map(menu::Action::Sort)
        .chain([menu::Action::Reshuffle])
        .position(|item| item == action)
        .unwrap();
    open_sort_submenu(ctx, v);
    for _ in 0..row {
        draw(ctx, v, &[Key::ArrowDown]);
    }
    draw(ctx, v, &[Key::Enter]);
    assert!(!v.menu.is_open());
    assert!(v.gallery.visible);
    let deadline = Instant::now() + std::time::Duration::from_secs(3);
    while gallery_session(v).pending_since().is_some() {
        assert!(Instant::now() < deadline);
        draw(ctx, v, &[]);
    }
}

#[test]
fn image_view_folder_dialog_handles_keyboard_input_without_changing_images() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.session = OpenPaths::new(
        "tests/images/red.png".into(),
        vec!["tests/images/red.jpg".into()],
        Depth::Shallow,
    )
    .open(&Default::default())
    .map(Some);
    refresh::wait_for_image(&ctx, &mut v);
    v.menu.add_folder_options(&ctx);
    draw(&ctx, &mut v, &[]);
    draw(&ctx, &mut v, &[]);
    let tab = draw_at(&ctx, &mut v, &[Key::Tab], egui::vec2(512., 256.));
    let plus = tab
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == "+" => {
                Some(t.visual_bounding_rect().center())
            }
            _ => None,
        })
        .unwrap();
    assert!(
        tab.shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Rect(r)
        if r.rect.contains(plus) && r.stroke.width >= 2.))
    );
    let frame = draw_at(&ctx, &mut v, &[Key::Enter], egui::vec2(512., 256.));
    assert!(
        frame
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == "Add Folders"))
    );
    assert!(v.menu.is_open());
    let next = draw_at(&ctx, &mut v, &[], egui::vec2(512., 256.));
    assert!(
        next.shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == "2"))
    );
    draw(&ctx, &mut v, &[Key::Escape]);
    assert!(!v.menu.is_open());
    assert!(!v.picker.is_open());
    assert_eq!(v.session.unwrap().unwrap().index(), 0);
}

#[test]
fn cancelling_folder_dialog_preserves_the_gallery_highlight() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    let before = draw_at(&ctx, &mut v, &[Key::G, Key::End], egui::vec2(512., 256.));
    ctx.test_ui(
        egui::RawInput {
            events: vec![Event::PointerButton {
                pos: egui::pos2(100., 100.),
                button: egui::PointerButton::Secondary,
                pressed: true,
                modifiers: Default::default(),
            }],
            ..Default::default()
        },
        |ui| v.draw(ui, None),
    );
    for key in [Key::ArrowRight, Key::ArrowUp, Key::Enter] {
        draw(&ctx, &mut v, &[key]);
    }
    draw(&ctx, &mut v, &[]);
    let options = draw_at(&ctx, &mut v, &[], egui::vec2(512., 256.));
    assert!(
        options
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == "Max depth"))
    );
    assert!(!v.picker.is_open());
    assert!(v.menu.is_open());
    draw(&ctx, &mut v, &[Key::Escape]);
    assert!(!v.menu.is_open());
    assert!(!v.picker.is_open());
    let after = draw_at(&ctx, &mut v, &[], egui::vec2(512., 256.));
    assert_eq!(outline(&after), outline(&before));
    assert_eq!(v.session.unwrap().unwrap().index(), 3);
}

#[test]
fn gallery_menu_preserves_duplicate_occurrences_across_shuffle_and_reshuffle() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    draw(&ctx, &mut v, &[Key::G, Key::ArrowDown, Key::ArrowRight]);
    let index = |v: &Viewer| v.session.as_ref().unwrap().as_ref().unwrap().index();
    assert_eq!(index(&v), 3);
    gallery_sort(&ctx, &mut v, Sort::Shuffle);
    assert_eq!(index(&v), 0);
    draw(&ctx, &mut v, &[Key::End]);
    assert_eq!(index(&v), 3);
    draw_at(&ctx, &mut v, &[Key::PageUp], egui::vec2(512., 900.));
    assert_eq!(index(&v), 1);
    gallery_sort(&ctx, &mut v, Sort::Shuffle);
    assert_eq!(index(&v), 1);
    draw(&ctx, &mut v, &[Key::ArrowLeft]);
    choose_gallery_order(&ctx, &mut v, menu::Action::Reshuffle);
    assert_eq!(index(&v), 0);
    gallery_sort(&ctx, &mut v, Sort::Original);
    assert_eq!(index(&v), 3);
}

#[test]
fn only_directory_menu_choices_persist_and_cli_overrides_last_one_launch() {
    use pureviewer::preferences::Store;
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("directory");
    std::fs::create_dir(&dir).unwrap();
    for name in ["z.png", "a.png"] {
        std::fs::write(dir.join(name), []).unwrap();
    }
    let store = Store::new(temp.path().join("settings.toml"));
    let ctx = egui::Context::default();
    let launch = |sort| {
        let mut v = viewer(&ctx, Some(store.clone()));
        v.session = Ok(None);
        v.startup = Some(OpenPaths::new(dir.clone(), vec![], Depth::Shallow).sorted(sort));
        v.gallery.visible = true;
        let deadline = Instant::now() + std::time::Duration::from_secs(3);
        loop {
            draw(&ctx, &mut v, &[]);
            if v.opening.started_at().is_none() {
                break;
            }
            assert!(Instant::now() < deadline);
        }
        v
    };
    let mut directory = launch(None);
    gallery_sort(&ctx, &mut directory, Sort::Shuffle);
    drop(directory);
    assert_eq!(store.read().unwrap().directory_sort, Sort::Shuffle);
    let mut selection = viewer(&ctx, Some(store.clone()));
    selection.gallery.visible = true;
    gallery_sort(&ctx, &mut selection, Sort::Name);
    drop(selection);
    let mut stream = viewer(&ctx, Some(store.clone()));
    stream.session = Ok(None);
    stream.gallery.visible = true;
    stream.stdin = Some(path_stream::PathStream::start(&ctx, 0, || {
        std::io::Cursor::new(b"b.png\0a.png")
    }));
    let deadline = Instant::now() + std::time::Duration::from_secs(3);
    while stream.stdin.is_some() {
        draw(&ctx, &mut stream, &[]);
        assert!(Instant::now() < deadline);
    }
    assert_eq!(
        stream.session.as_ref().unwrap().as_ref().unwrap().sort(),
        Sort::Original
    );
    gallery_sort(&ctx, &mut stream, Sort::Name);
    drop(stream);
    let override_once = launch(Some(Sort::Original));
    assert_eq!(
        override_once.session.unwrap().unwrap().sort(),
        Sort::Original
    );
    let mut next = launch(None);
    assert_eq!(
        next.session.as_ref().unwrap().as_ref().unwrap().sort(),
        Sort::Shuffle
    );
    gallery_sort(&ctx, &mut next, Sort::Original);
    drop(next);
    assert_eq!(store.read().unwrap().directory_sort, Sort::Original);
}

#[test]
fn gallery_keeps_selection_as_sort_requests_change_during_discovery() {
    use std::{
        io::{BufReader, Write},
        os::unix::net::UnixStream,
    };
    let (read, mut send) = UnixStream::pair().unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.gallery.visible = true;
    v.session = Ok(None);
    v.stdin = Some(path_stream::PathStream::start(&ctx, 0, move || {
        BufReader::new(read)
    }));
    let ready = |v: &mut Viewer, count, sort| {
        let deadline = Instant::now() + std::time::Duration::from_secs(3);
        loop {
            draw(&ctx, v, &[]);
            if let Ok(Some(s)) = &v.session
                && s.len() == count
                && s.sort() == sort
                && s.pending_since().is_none()
            {
                break;
            }
            assert!(Instant::now() < deadline, "order did not settle");
            std::thread::yield_now();
        }
    };
    send.write_all(b"z\0z\0").unwrap();
    ready(&mut v, 2, Sort::Original);
    draw(&ctx, &mut v, &[Key::ArrowRight]);
    let current = |v: &mut Viewer, sort| {
        v.session
            .as_mut()
            .unwrap()
            .as_mut()
            .unwrap()
            .request_sort(sort);
        draw(&ctx, v, &[]);
        let s = v.session.as_ref().unwrap().as_ref().unwrap();
        assert_eq!(s.index(), 1);
        assert_eq!(s.current(), std::path::Path::new("z"));
        assert_eq!(s.sort(), sort);
        assert_eq!(s.pending_since().is_some(), sort != Sort::Original);
    };
    current(&mut v, Sort::Shuffle);
    current(&mut v, Sort::Original);
    send.write_all(b"b\0").unwrap();
    ready(&mut v, 3, Sort::Original);
    current(&mut v, Sort::Oldest);
    current(&mut v, Sort::Name);
    send.write_all(b"a\0").unwrap();
    drop(send);
    ready(&mut v, 4, Sort::Name);
    assert_eq!(v.session.as_ref().unwrap().as_ref().unwrap().index(), 3);
    current(&mut v, Sort::Original);
}

#[test]
fn gallery_keeps_position_while_stdin_appends_and_opens_clicked_occurrence() {
    use std::{
        io::{BufReader, Write},
        os::unix::net::UnixStream,
    };
    let (read, mut send) = UnixStream::pair().unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.gallery.visible = true;
    v.session = Ok(None);
    v.stdin = Some(path_stream::PathStream::start(&ctx, 0, move || {
        BufReader::new(read)
    }));
    let wait_for = |v: &mut Viewer, n| {
        let deadline = Instant::now() + std::time::Duration::from_secs(3);
        loop {
            draw(&ctx, v, &[]);
            if let Ok(Some(s)) = &v.session
                && s.len() == n
            {
                break;
            }
            assert!(Instant::now() < deadline);
            std::thread::yield_now();
        }
    };
    draw(
        &ctx,
        &mut v,
        &[Key::End, Key::PageDown, Key::PageUp, Key::Home],
    );
    assert!(v.gallery.visible);
    send.write_all(b"first\0second\0first\0fourth\0").unwrap();
    wait_for(&mut v, 4);
    draw(&ctx, &mut v, &[Key::End]);
    assert_eq!(v.session.as_ref().unwrap().as_ref().unwrap().index(), 3);
    draw(&ctx, &mut v, &[Key::Home]);
    assert_eq!(v.session.as_ref().unwrap().as_ref().unwrap().index(), 0);
    draw(&ctx, &mut v, &[Key::ArrowDown]);
    send.write_all(b"fifth\0").unwrap();
    wait_for(&mut v, 5);
    assert_eq!(v.session.as_ref().unwrap().as_ref().unwrap().index(), 2);
    let pos = egui::pos2(350., 120.);
    let mut events = vec![Event::PointerMoved(pos)];
    for pressed in [true, false] {
        events.push(Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        });
    }
    let _ = ctx.test_ui(
        egui::RawInput {
            events,
            ..Default::default()
        },
        |ui| v.draw(ui, None),
    );
    assert_eq!(v.session.as_ref().unwrap().as_ref().unwrap().index(), 3);
    assert!(!v.gallery.visible);
}

#[test]
fn gallery_reveals_selection_after_fast_scroll_and_narrow_resize() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    draw(&ctx, &mut v, &[Key::G]);
    let mut events = vec![Event::MouseWheel {
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        unit: egui::MouseWheelUnit::Line,
        delta: egui::vec2(0., -50.),
        modifiers: Default::default(),
    }];
    for width in [512., 100.] {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(width, 100.),
            )),
            events: std::mem::take(&mut events),
            ..Default::default()
        };
        let _ = ctx.test_ui(input, |ui| v.draw(ui, None));
    }
    let pos = egui::pos2(50., 50.);
    let events = [true, false]
        .map(|pressed| Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        })
        .to_vec();
    let _ = ctx.test_ui(
        egui::RawInput {
            events,
            ..Default::default()
        },
        |ui| v.draw(ui, None),
    );
    assert_eq!(v.session.as_ref().unwrap().as_ref().unwrap().index(), 0);
    assert!(!v.gallery.visible);
}

#[test]
fn gallery_and_viewer_can_reuse_a_tight_budget_after_texture_retirement() {
    let dir = tempfile::tempdir().unwrap();
    let large = dir.path().join("large.bmp");
    let small = dir.path().join("small.bmp");
    image::RgbaImage::new(512, 512).save(&large).unwrap();
    image::RgbaImage::new(256, 256).save(&small).unwrap();
    let ctx = egui::Context::default();
    let config = ViewerConfig {
        store: None,
        budget: memory::Budget::new(5 << 20),
        prefetch: [0; 2],
        alpha: false,
    };
    let mut v = config.viewer(&ctx, egui::ViewportId::ROOT);
    v.session = OpenPaths::new(large, vec![small.clone(), small], Depth::Shallow)
        .open(&Default::default())
        .map(Some);
    let mut frame = |toggle| {
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(768., 256.),
            )),
            ..Default::default()
        };
        if toggle {
            for pressed in [true, false] {
                input.events.push(Event::Key {
                    key: Key::G,
                    pressed,
                    physical_key: None,
                    repeat: false,
                    modifiers: Default::default(),
                });
            }
        }
        let out = ctx.test_ui(input, |ui| v.draw(ui, None));
        out.uploads()
            .map(|(_, d)| d.image.resolution())
            .collect::<Vec<_>>()
    };
    for (toggle, edge, count) in [(false, 512, 1), (true, 256, 3), (true, 512, 1)] {
        let mut uploads: Vec<_> = frame(toggle)
            .into_iter()
            .filter(|size| *size == [edge; 2])
            .collect();
        let deadline = Instant::now() + std::time::Duration::from_secs(2);
        while uploads.len() < count && Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(2));
            uploads.extend(frame(false).into_iter().filter(|size| *size == [edge; 2]));
        }
        assert_eq!(uploads, vec![[edge; 2]; count]);
    }
}

#[test]
fn escape_returns_to_the_current_occurrence_and_stops_in_the_gallery() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    draw(
        &ctx,
        &mut v,
        &[Key::G, Key::ArrowDown, Key::ArrowRight, Key::Enter],
    );
    assert!(!v.gallery.visible);
    draw(&ctx, &mut v, &[Key::Escape]);
    assert!(v.gallery.visible);
    draw(&ctx, &mut v, &[Key::Escape]);
    assert!(v.gallery.visible);
    assert_eq!(v.session.as_ref().unwrap().as_ref().unwrap().index(), 3);
    draw(&ctx, &mut v, &[Key::G]);
    assert!(!v.gallery.visible);
}

fn fullscreen_key(ctx: &egui::Context, v: &mut Viewer, key: Key) -> bool {
    fullscreen_input(ctx, v, key, egui::Modifiers::NONE, &[true, false])
}

fn fullscreen_input(
    ctx: &egui::Context,
    v: &mut Viewer,
    key: Key,
    modifiers: egui::Modifiers,
    presses: &[bool],
) -> bool {
    let mut input = egui::RawInput::default();
    input
        .viewports
        .get_mut(&egui::ViewportId::ROOT)
        .unwrap()
        .fullscreen = Some(true);
    input
        .events
        .extend(presses.iter().map(|&pressed| Event::Key {
            key,
            pressed,
            repeat: false,
            physical_key: None,
            modifiers,
        }));
    let out = ctx.test_ui(input, |ui| v.draw(ui, None));
    out.viewport_output[&egui::ViewportId::ROOT]
        .commands
        .contains(&ViewportCommand::Fullscreen(false))
}

#[test]
fn fullscreen_escape_returns_to_a_direct_open_even_without_a_gallery_binding() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    std::fs::write(&path, "[shortcuts]\ntoggle_gallery = []").unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(pureviewer::preferences::Store::new(path)));
    v.session = Ok(Some(session::Session::single_file(
        "tests/images/red.png".into(),
    )));
    draw(&ctx, &mut v, &[Key::G]);
    assert!(!v.gallery.visible);
    assert!(fullscreen_input(
        &ctx,
        &mut v,
        Key::Escape,
        egui::Modifiers::SHIFT,
        &[true, false]
    ));
    assert!(!v.gallery.visible);
    assert!(!fullscreen_key(&ctx, &mut v, Key::Escape));
    assert!(v.gallery.visible);
    assert_eq!(gallery_session(&v).matches().len(), 1);
    v.session = Ok(None);
    v.gallery.visible = false;
    assert!(fullscreen_key(&ctx, &mut v, Key::Escape));
    assert!(!v.gallery.visible);
}

#[test]
fn fullscreen_escape_preserves_the_filtered_duplicate_before_dismissing_search() {
    for (collapsed, taps) in [(false, 1), (true, 1), (false, 2), (true, 2)] {
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx, None);
        draw(&ctx, &mut v, &[Key::G]);
        draw(&ctx, &mut v, &[Key::Slash]);
        let _ = ctx.test_ui(
            egui::RawInput {
                events: vec![Event::Text("one".into())],
                ..Default::default()
            },
            |ui| v.draw(ui, None),
        );
        assert_eq!(gallery_session(&v).matches().len(), 2);
        if collapsed {
            draw(&ctx, &mut v, &[Key::Escape]);
        } else {
            draw(&ctx, &mut v, &[Key::ArrowDown]);
        }
        draw(&ctx, &mut v, &[Key::End, Key::Enter]);
        assert!(!v.gallery.visible);
        assert!(!fullscreen_input(
            &ctx,
            &mut v,
            Key::Escape,
            egui::Modifiers::NONE,
            &[true, false].repeat(taps)
        ));
        let escape = |v: &mut Viewer| fullscreen_key(&ctx, v, Key::Escape);
        assert!(v.gallery.visible);
        assert_eq!(gallery_session(&v).index(), 3);
        assert_eq!(gallery_session(&v).matches().len(), 2);
        if !collapsed {
            assert!(!escape(&mut v));
            assert_eq!(gallery_session(&v).matches().len(), 2);
        }
        assert!(!escape(&mut v));
        assert_eq!(gallery_session(&v).matches().len(), 4);
        assert!(escape(&mut v));
    }
}

#[cfg(any(target_os = "macos", feature = "video"))]
#[test]
#[ignore = "requires libmpv and two-second bars.webm under PUREVIEWER_TEST_CLIPS"]
fn fullscreen_video_continues_on_f_and_restarts_after_escape() {
    if !crate::video::test_process(true) {
        return;
    }
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    let path = PathBuf::from(std::env::var_os("PUREVIEWER_TEST_CLIPS").unwrap()).join("bars.webm");
    v.session = Ok(Some(session::Session::single_file(path)));
    let wait_for_position = |v: &mut Viewer, minimum| {
        let start = Instant::now();
        loop {
            draw(&ctx, v, &[]);
            assert!(!v.loader.showing_error());
            if let Some(clip) = &v.loader.clip
                && clip.playback_position() >= minimum
            {
                return clip.playback_position();
            }
            assert!(start.elapsed().as_secs() < 5);
            std::thread::sleep(std::time::Duration::from_millis(8));
        }
    };
    let position = wait_for_position(&mut v, 0.5);
    assert!(fullscreen_key(&ctx, &mut v, Key::F));
    assert!(!v.gallery.visible);
    assert!(v.loader.clip.as_ref().unwrap().playback_position() >= position);
    assert!(!fullscreen_key(&ctx, &mut v, Key::Escape));
    assert!(v.gallery.visible);
    assert!(v.loader.clip.is_none());
    draw(&ctx, &mut v, &[Key::Enter]);
    assert!(wait_for_position(&mut v, 0.01) < position);
}

#[test]
fn holding_escape_dismisses_one_layer_at_a_time() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    draw(&ctx, &mut v, &[Key::G]);
    open_sort_submenu(&ctx, &mut v);
    let escape = |v: &mut Viewer, pressed| {
        fullscreen_input(&ctx, v, Key::Escape, egui::Modifiers::NONE, &[pressed])
    };
    assert!(!escape(&mut v, true));
    assert!(v.menu.is_open());
    assert!(!escape(&mut v, true));
    assert!(v.menu.is_open());
    assert!(!escape(&mut v, false));
    assert!(!escape(&mut v, true));
    assert!(!v.menu.is_open());
    assert!(!escape(&mut v, false));
    draw(&ctx, &mut v, &[Key::Enter]);
    assert!(!escape(&mut v, true));
    assert!(v.gallery.visible);
    assert!(!escape(&mut v, true));
    assert!(!escape(&mut v, false));
    assert!(escape(&mut v, true));
}

#[test]
fn gallery_return_preserves_a_row_covering_the_window() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    draw(&ctx, &mut v, &[Key::G]);
    let input = |events| egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(512., 180.),
        )),
        events,
        ..Default::default()
    };
    let out = ctx.test_ui(
        input(vec![Event::MouseWheel {
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0., -48.),
            modifiers: Default::default(),
        }]),
        |ui| v.draw(ui, None),
    );
    let selection_top = |out: crate::test_ui::TestOutput| {
        out.shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Rect(rect) if rect.stroke.width > 0. => Some(rect.rect.top()),
                _ => None,
            })
            .unwrap()
    };
    let top = selection_top(out);
    assert!(top < 0.);
    let _ = ctx.test_ui(
        input(vec![Event::Key {
            key: Key::Enter,
            pressed: true,
            repeat: false,
            physical_key: None,
            modifiers: Default::default(),
        }]),
        |ui| v.draw(ui, None),
    );
    let events = vec![Event::Key {
        key: Key::G,
        pressed: true,
        repeat: false,
        physical_key: None,
        modifiers: Default::default(),
    }];
    let out = ctx.test_ui(input(events), |ui| v.draw(ui, None));
    assert_eq!(selection_top(out), top);
}

#[test]
fn gallery_resizing_can_finish_before_preferences_lock_is_released() {
    let dir = tempfile::tempdir().unwrap();
    let store = pureviewer::preferences::Store::new(dir.path().join("preferences.toml"));
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(store.clone()));
    let lock = std::fs::File::create(dir.path().join(".preferences.lock")).unwrap();
    lock.lock().unwrap();
    let (done, wait) = std::sync::mpsc::channel();
    let release = std::thread::spawn(move || {
        let finished = wait.recv_timeout(std::time::Duration::from_secs(2)).is_ok();
        drop(lock);
        finished
    });
    draw(&ctx, &mut v, &[Key::G, Key::Plus]);
    draw(&ctx, &mut v, &[Key::Plus]);
    let _ = done.send(());
    assert!(release.join().unwrap());
    drop(v);
    assert_eq!(store.read().unwrap().thumbnail_size, 384);
}

#[test]
fn gallery_discards_a_pending_crop_when_the_user_scrolls_to_an_error() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.session = OpenPaths::new(
        "tests/images/corners-rotate.png".into(),
        vec!["tests/images/corrupt.png".into(), "missing".into()],
        Depth::Shallow,
    )
    .open(&Default::default())
    .map(Some);
    draw(&ctx, &mut v, &[Key::G]);
    let mut events = vec![Event::MouseWheel {
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        unit: egui::MouseWheelUnit::Page,
        delta: egui::vec2(0., -1.),
        modifiers: Default::default(),
    }];
    let deadline = Instant::now() + std::time::Duration::from_secs(3);
    loop {
        let out = ctx.test_ui(
            egui::RawInput {
                events: std::mem::take(&mut events),
                ..Default::default()
            },
            |ui| v.draw(ui, None),
        );
        assert!(
            !out.uploads()
                .any(|(_, delta)| delta.image.resolution() == [2, 3])
        );
        if out
            .shapes
            .iter()
            .any(|s| matches!(s.shape, egui::Shape::LineSegment { .. }))
        {
            break;
        }
        assert!(Instant::now() < deadline);
        std::thread::yield_now();
    }
    draw(&ctx, &mut v, &[Key::ArrowDown, Key::Enter]);
    assert_eq!(v.session.as_ref().unwrap().as_ref().unwrap().index(), 2);
}

#[test]
fn gallery_platform_scroll_shortcut_changes_the_saved_size() {
    let dir = tempfile::tempdir().unwrap();
    let store = pureviewer::preferences::Store::new(dir.path().join("preferences.toml"));
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(store.clone()));
    draw(&ctx, &mut v, &[Key::G]);
    let events = vec![Event::MouseWheel {
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        unit: egui::MouseWheelUnit::Line,
        delta: egui::vec2(0., -1.),
        modifiers: egui::Modifiers::COMMAND,
    }];
    let _ = ctx.test_ui(
        egui::RawInput {
            events,
            ..Default::default()
        },
        |ui| v.draw(ui, None),
    );
    drop(v);
    assert_eq!(store.read().unwrap().thumbnail_size, 192);
}

fn check_window_drag(ctx: &egui::Context, viewer: &mut Viewer) {
    let modifier = if cfg!(target_os = "macos") {
        egui::Modifiers::MAC_CMD | egui::Modifiers::COMMAND
    } else {
        egui::Modifiers::ALT
    };
    for layout in [Layout::Unknown, Layout::Tiled, Layout::Floating] {
        for modifiers in [egui::Modifiers::NONE, modifier] {
            for pressed in [true, false] {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(600., 256.),
                    )),
                    events: vec![Event::PointerButton {
                        pos: egui::pos2(if viewer.gallery.visible { 300. } else { 1. }, 120.),
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers,
                    }],
                    ..Default::default()
                };
                let output =
                    ctx.test_ui(input, |ui| viewer.draw_with_window(ui, None, layout, None));
                assert_eq!(
                    output.viewport_output[&egui::ViewportId::ROOT]
                        .commands
                        .contains(&ViewportCommand::StartDrag),
                    pressed && (layout != Layout::Tiled || modifiers == modifier)
                );
            }
        }
    }
}

#[test]
fn gallery_background_tracks_tiling_without_a_resize() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    draw(&ctx, &mut v, &[Key::G]);
    check_window_drag(&ctx, &mut v);
}

#[test]
fn error_placeholder_tracks_tiling_without_a_resize() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.session = Err(loading::LoadError::new(
        std::path::Path::new("broken"),
        "Unreadable",
    ));
    check_window_drag(&ctx, &mut v);
}

#[test]
fn fitted_image_tracks_tiling_without_a_resize() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("large.png");
    image::RgbaImage::new(768, 384).save(&path).unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.session = Ok(Some(session::Session::single_file(path)));
    let deadline = Instant::now() + std::time::Duration::from_secs(2);
    while !v.loader.showing_image() {
        draw(&ctx, &mut v, &[]);
        assert!(Instant::now() < deadline);
    }
    check_window_drag(&ctx, &mut v);

    draw(&ctx, &mut v, &[Key::Num1]);
    let input = egui::RawInput {
        events: vec![
            Event::PointerButton {
                pos: egui::pos2(256., 128.),
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
            Event::PointerMoved(egui::pos2(286., 148.)),
        ],
        ..Default::default()
    };
    let output = ctx.test_ui(input, |ui| {
        v.draw_with_window(ui, None, Layout::Tiled, None)
    });
    assert!(
        !output.viewport_output[&egui::ViewportId::ROOT]
            .commands
            .contains(&ViewportCommand::StartDrag)
    );
    assert!(output.shapes.iter().any(|s| matches!(&s.shape,
        egui::Shape::Mesh(mesh) if mesh.calc_bounds().center() == egui::pos2(286., 148.)
    )));
}

#[test]
fn gallery_moves_window_on_background_or_modified_press_and_never_opens_on_release() {
    use egui::{Modifiers, PointerButton};
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    draw(&ctx, &mut v, &[Key::G]);
    let modifier = if cfg!(target_os = "macos") {
        Modifiers::MAC_CMD | Modifiers::COMMAND
    } else {
        Modifiers::ALT
    };
    let tile = egui::pos2(350., 120.);
    let blank = egui::pos2(300., 120.);
    let button = |pos, pressed, modifiers| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers,
    };
    let frame = |v: &mut Viewer, events| {
        let input = egui::RawInput {
            events,
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(600., 256.),
            )),
            ..Default::default()
        };
        let out = ctx.test_ui(input, |ui| v.draw(ui, None));
        out.viewport_output[&egui::ViewportId::ROOT]
            .commands
            .contains(&ViewportCommand::StartDrag)
    };
    for pos in [tile, blank] {
        assert!(frame(&mut v, vec![button(pos, true, modifier)]));
        assert!(!frame(&mut v, vec![button(pos, false, Modifiers::NONE)]));
        assert!(v.gallery.visible);
        let end = pos + egui::vec2(20., 0.);
        assert_eq!(
            frame(&mut v, vec![button(pos, true, Modifiers::NONE)]),
            pos == blank
        );
        assert!(!frame(
            &mut v,
            vec![
                Event::PointerMoved(end),
                button(end, false, Modifiers::NONE)
            ]
        ));
        assert!(v.gallery.visible);
    }
    assert_eq!(v.session.as_ref().unwrap().as_ref().unwrap().index(), 0);
    assert!(!frame(
        &mut v,
        vec![
            button(tile, true, Modifiers::NONE),
            button(tile, false, Modifiers::NONE)
        ]
    ));
    assert!(!v.gallery.visible);
    assert_eq!(v.session.as_ref().unwrap().as_ref().unwrap().index(), 1);
}

#[test]
fn gallery_loads_other_visible_images_while_a_read_is_blocked() {
    let dir = tempfile::tempdir().unwrap();
    let slow = dir.path().join("slow.png");
    assert!(
        std::process::Command::new("mkfifo")
            .arg(&slow)
            .status()
            .unwrap()
            .success()
    );
    // Hold a writer open without sending any bytes so the first header read blocks.
    let writer = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&slow)
        .unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.session = OpenPaths::new(
        slow,
        vec!["tests/images/corners-rotate.png".into()],
        Depth::Shallow,
    )
    .open(&Default::default())
    .map(Some);
    draw(&ctx, &mut v, &[Key::G]);
    let deadline = Instant::now() + std::time::Duration::from_secs(2);
    loop {
        let out = ctx.test_ui(Default::default(), |ui| v.draw(ui, None));
        if out
            .uploads()
            .any(|(_, delta)| delta.image.resolution() == [2, 3])
        {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the blocked read stalled the entire gallery"
        );
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    draw(&ctx, &mut v, &[Key::ArrowRight, Key::Enter]);
    assert!(!v.gallery.visible);
    drop(writer);
}

fn click(ctx: &egui::Context, v: &mut Viewer, y: f32) -> crate::test_ui::TestOutput {
    let input = egui::RawInput {
        events: [true, false]
            .map(|pressed| Event::PointerButton {
                pos: egui::pos2(45., y),
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            })
            .into(),
        ..Default::default()
    };
    ctx.test_ui(input, |ui| v.draw(ui, None))
}

fn gallery_page(ctx: &egui::Context, v: &mut Viewer, pages: f32) -> crate::test_ui::TestOutput {
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(256., 256.),
        )),
        events: vec![Event::MouseWheel {
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            unit: egui::MouseWheelUnit::Page,
            delta: egui::vec2(0., pages),
            modifiers: Default::default(),
        }],
        ..Default::default()
    };
    ctx.test_ui(input, |ui| v.draw(ui, None))
}

mod activation;
mod add;
mod arrivals;
mod multi_folder;
mod preview;
mod refresh;
mod scrollbar;

fn wait_for_gallery_texture(ctx: &egui::Context, v: &mut Viewer, edge: usize) -> egui::TextureId {
    let deadline = Instant::now() + std::time::Duration::from_secs(3);
    loop {
        let out = gallery_page(ctx, v, 0.);
        if let Some((id, _)) = out
            .uploads()
            .find(|(_, d)| d.image.resolution().into_iter().min() == Some(edge))
        {
            return id;
        }
        assert!(
            Instant::now() < deadline,
            "no {edge} px gallery texture uploaded"
        );
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

#[test]
fn gallery_keeps_a_sharp_texture_through_small_resizes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("large.bmp");
    image::RgbaImage::new(512, 512).save(&path).unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.session = Ok(Some(session::Session::single_file(path)));
    v.gallery.visible = true;
    let texture = wait_for_gallery_texture(&ctx, &mut v, 256);
    for width in [255., 248., 254.] {
        let out = draw_at(&ctx, &mut v, &[], egui::vec2(width, 300.));
        assert!(!out.textures_delta.free.contains(&texture));
        assert_eq!(outline(&out).width(), width);
    }
}

#[cfg(any(target_os = "macos", feature = "video"))]
#[test]
#[ignore = "requires libmpv and synthetic PUREVIEWER_TEST_CLIPS/bars.webm"]
fn gallery_distinguishes_video_filmstrips_from_animation_and_stills() {
    if !crate::video::test_process(true) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let still = dir.path().join("still.png");
    image::RgbaImage::new(4, 4).save(&still).unwrap();
    let video = PathBuf::from(std::env::var_os("PUREVIEWER_TEST_CLIPS").unwrap()).join("bars.webm");
    for edge in [128, 256] {
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx, None);
        v.session = OpenPaths::new(
            video.clone(),
            vec!["tests/images/red.gif".into(), still.clone()],
            Depth::Shallow,
        )
        .open(&Default::default())
        .map(Some);
        v.gallery.visible = true;
        v.gallery.apply_thumbnail_size(edge);
        let width = edge as f32;
        let size = egui::vec2(3. * width, 400.);
        let start = Instant::now();
        while draw_at(&ctx, &mut v, &[], size)
            .shapes
            .iter()
            .filter(|s| matches!(&s.shape, egui::Shape::Mesh(m) if m.calc_bounds().width() > 100.))
            .count()
            < 3
        {
            assert!(
                start.elapsed().as_secs() < 5,
                "missing mixed gallery thumbnails"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        for (theme, ink) in [
            (egui::Theme::Light, Color32::BLACK),
            (egui::Theme::Dark, Color32::WHITE),
        ] {
            ctx.set_theme(theme);
            let out = draw_at(&ctx, &mut v, &[], size);
            let mut triangles = vec![];
            let mut badges = vec![];
            let mut holes = vec![];
            let mut film = None;
            for shape in &out.shapes {
                match &shape.shape {
                    egui::Shape::Path(p)
                        if p.fill == ink && p.points.len() == 3 && p.points[0].y < 40. =>
                    {
                        triangles.push((p.points[0].x / width) as usize)
                    }
                    egui::Shape::Rect(r)
                        if r.rect.top() < 40. && r.rect.size() == egui::Vec2::splat(18.) =>
                    {
                        badges.push((r.rect.center().x / width) as usize)
                    }
                    egui::Shape::Rect(r)
                        if r.fill == ink && r.rect.size() == egui::vec2(14., 12.) =>
                    {
                        film = Some(r.rect);
                    }
                    egui::Shape::Rect(r)
                        if r.rect.center().x < 32.
                            && r.rect.center().y < 32.
                            && r.rect.size() == egui::Vec2::splat(2.)
                            && r.fill != ink =>
                    {
                        holes.push(r.rect.center())
                    }
                    _ => {}
                }
            }
            assert_eq!(triangles, [1]);
            assert_eq!(badges, [0, 1]);
            assert_eq!(holes.len(), 6);
            holes.sort_by(|a, b| a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x)));
            let frame = film.expect("contrasting film frame");
            for [left, right] in holes.as_chunks::<2>().0 {
                assert!(frame.contains(*left) && frame.contains(*right));
                assert_eq!(left.y, right.y);
                assert!(right.x - left.x >= 8.);
            }
        }
    }
}

#[test]
fn gallery_marks_only_animated_gifs_with_a_contrasting_play_triangle() {
    let dir = tempfile::tempdir().unwrap();
    let still = dir.path().join("still.gif");
    image::RgbaImage::new(4, 4).save(&still).unwrap();
    let panorama = dir.path().join("panorama.gif");
    {
        let mut encoder = gif::Encoder::new(
            std::fs::File::create(&panorama).unwrap(),
            32,
            4,
            &[255, 0, 0, 0, 255, 0],
        )
        .unwrap();
        for index in [0, 1] {
            encoder
                .write_frame(&gif::Frame {
                    width: 32,
                    height: 4,
                    buffer: vec![index; 128].into(),
                    ..Default::default()
                })
                .unwrap();
        }
    }
    for (path, animated) in [
        (still, false),
        (panorama, true),
        ("tests/images/red.gif".into(), true),
    ] {
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx, None);
        v.session = Ok(Some(session::Session::single_file(path)));
        v.gallery.visible = true;
        wait_for_gallery_texture(&ctx, &mut v, 4);
        for (theme, color) in [
            (egui::Theme::Light, Color32::BLACK),
            (egui::Theme::Dark, Color32::WHITE),
        ] {
            ctx.set_theme(theme);
            let out = gallery_page(&ctx, &mut v, 0.);
            let marked = out.shapes.iter().any(|s| {
                let egui::Shape::Path(p) = &s.shape else {
                    return false;
                };
                p.fill == color
                    && p.points.len() == 3
                    && p.points.iter().all(|pt| pt.x < 40. && pt.y < 40.)
            });
            assert_eq!(marked, animated);
        }
    }
}

#[test]
fn gallery_reuses_a_loaded_thumbnail_on_return_and_frees_offscreen_images_on_exit() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    let path = PathBuf::from("tests/images/corners-rotate.png");
    v.session = OpenPaths::new(path.clone(), vec![path], Depth::Shallow)
        .open(&Default::default())
        .map(Some);
    v.gallery.visible = true;
    let first = wait_for_gallery_texture(&ctx, &mut v, 2);
    let away = gallery_page(&ctx, &mut v, -1.);
    assert!(!away.textures_delta.free.contains(&first));
    let second = wait_for_gallery_texture(&ctx, &mut v, 2);
    let back = gallery_page(&ctx, &mut v, 1.);
    assert!(
        back.shapes
            .iter()
            .any(|s| matches!(&s.shape,egui::Shape::Mesh(mesh) if mesh.texture_id==first))
    );
    let out = ctx.test_ui(
        egui::RawInput {
            events: vec![Event::Key {
                key: Key::Enter,
                pressed: true,
                repeat: false,
                physical_key: None,
                modifiers: Default::default(),
            }],
            ..Default::default()
        },
        |ui| v.draw(ui, None),
    );
    assert!(out.textures_delta.free.contains(&second));
    assert!(!out.textures_delta.free.contains(&first));
}

#[test]
fn gallery_evicts_hidden_textures_before_retrying_a_visible_budget_miss() {
    let dir = tempfile::tempdir().unwrap();
    let small = dir.path().join("small.bmp");
    let large = dir.path().join("large.bmp");
    image::RgbaImage::new(256, 256).save(&small).unwrap();
    image::RgbaImage::new(512, 512).save(&large).unwrap();
    // A cached 256 px thumbnail fits the 512 KiB reuse allowance. The next
    // image needs the entire 4 MiB budget for its full decode.
    let ctx = egui::Context::default();
    let config = ViewerConfig {
        store: None,
        budget: memory::Budget::new(4 << 20),
        prefetch: [0; 2],
        alpha: false,
    };
    let mut v = config.viewer(&ctx, egui::ViewportId::ROOT);
    v.session = OpenPaths::new(small, vec![large], Depth::Shallow)
        .open(&Default::default())
        .map(Some);
    v.gallery.visible = true;
    let first = wait_for_gallery_texture(&ctx, &mut v, 256);
    let away = gallery_page(&ctx, &mut v, -1.);
    assert!(!away.textures_delta.free.contains(&first));
    let large = wait_for_gallery_texture(&ctx, &mut v, 256);
    assert_ne!(first, large);
}

#[test]
fn gallery_shows_a_thumbnail_when_the_full_png_exceeds_the_budget() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("wide.png");
    // The full raster estimate alone exceeds this viewer's 32 MiB budget.
    image::RgbaImage::new(2200, 1024).save(&path).unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.session = Ok(Some(session::Session::single_file(path)));
    v.gallery.visible = true;
    wait_for_gallery_texture(&ctx, &mut v, 256);
}

fn blocked_path(dir: &std::path::Path) -> (PathBuf, std::sync::mpsc::Receiver<std::fs::File>) {
    let slow = dir.join("slow.bmp");
    assert!(
        std::process::Command::new("mkfifo")
            .arg(&slow)
            .status()
            .unwrap()
            .success()
    );
    // Opening the write end completes only once a thumbnail reader has opened the pipe.
    let (writer, reader) = std::sync::mpsc::channel();
    let path = slow.clone();
    std::thread::spawn(move || {
        let file = std::fs::OpenOptions::new().write(true).open(path).unwrap();
        let _ = writer.send(file);
    });
    (slow, reader)
}

#[test]
fn gallery_retries_a_budget_miss_while_canceled_read_stays_blocked() {
    let dir = tempfile::tempdir().unwrap();
    let (slow, opened) = blocked_path(dir.path());
    let small = dir.path().join("small.bmp");
    let large = dir.path().join("large.bmp");
    image::RgbaImage::new(256, 256).save(&small).unwrap();
    image::RgbaImage::new(512, 512).save(&large).unwrap();
    let ctx = egui::Context::default();
    let config = ViewerConfig {
        store: None,
        budget: memory::Budget::new(4 << 20),
        prefetch: [0; 2],
        alpha: false,
    };
    let mut v = config.viewer(&ctx, egui::ViewportId::ROOT);
    v.session = OpenPaths::new(small, vec![slow, large], Depth::Shallow)
        .open(&Default::default())
        .map(Some);
    v.gallery.visible = true;
    wait_for_gallery_texture(&ctx, &mut v, 256);
    gallery_page(&ctx, &mut v, -1.);
    let writer = opened
        .recv_timeout(std::time::Duration::from_secs(2))
        .unwrap();
    gallery_page(&ctx, &mut v, -1.);
    wait_for_gallery_texture(&ctx, &mut v, 256);
    // Opening the last cell needs all 4 MiB, including the preview's share.
    draw(
        &ctx,
        &mut v,
        &[Key::ArrowRight, Key::ArrowRight, Key::Enter],
    );
    let deadline = Instant::now() + std::time::Duration::from_secs(2);
    while !v.loader.showing_image() {
        draw(&ctx, &mut v, &[]);
        assert!(Instant::now() < deadline, "preview blocked the full image");
    }
    drop(writer);
}

#[test]
fn gallery_repeated_blocked_path_cannot_fill_all_slots_across_replacement() {
    let dir = tempfile::tempdir().unwrap();
    let (slow, opened) = blocked_path(dir.path());
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.session = Ok(Some(session::Session::single_file(slow.clone())));
    v.gallery.visible = true;
    gallery_page(&ctx, &mut v, 0.);
    let writer = opened
        .recv_timeout(std::time::Duration::from_secs(2))
        .unwrap();
    let fast = PathBuf::from("tests/images/corners-rotate.png");
    v.session = OpenPaths::new(
        slow.clone(),
        vec![slow.clone(), slow.clone(), slow, fast],
        Depth::Shallow,
    )
    .open(&Default::default())
    .map(Some);
    let deadline = Instant::now() + std::time::Duration::from_secs(2);
    loop {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280., 256.),
            )),
            ..Default::default()
        };
        let out = ctx.test_ui(input, |ui| v.draw(ui, None));
        if out
            .uploads()
            .any(|(_, delta)| delta.image.resolution() == [2, 3])
        {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the repeated path occupied all workers"
        );
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    draw(&ctx, &mut v, &[Key::ArrowRight; 4]);
    assert_eq!(v.session.as_ref().unwrap().as_ref().unwrap().index(), 4);
    drop(v);
    drop(writer);
}

#[test]
fn gallery_budget_misses_settle_without_retrying_one_another() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("a.bmp");
    let b = dir.path().join("b.bmp");
    for path in [&a, &b] {
        image::RgbaImage::new(256, 256).save(path).unwrap();
    }
    let ctx = egui::Context::default();
    let budget = memory::Budget::new(1 << 20);
    let _other_window = budget.reserve(1).unwrap();
    let config = ViewerConfig {
        store: None,
        budget,
        prefetch: [0; 2],
        alpha: false,
    };
    let mut v = config.viewer(&ctx, egui::ViewportId::ROOT);
    v.session = OpenPaths::new(a, vec![b], Depth::Shallow)
        .open(&Default::default())
        .map(Some);
    draw(&ctx, &mut v, &[Key::G]);
    let deadline = Instant::now() + std::time::Duration::from_secs(2);
    loop {
        let out = ctx.test_ui(Default::default(), |ui| v.draw(ui, None));
        let marks = out
            .shapes
            .iter()
            // Only count the diagonal strokes of the failed thumbnails.
            .filter(|s| matches!(s.shape, egui::Shape::LineSegment { points: [a,b], .. } if a.x != b.x && a.y != b.y && a.y > 50. && b.y > 50.))
            .count();
        if marks == 4 && !v.gallery.draining() {
            break;
        }
        assert!(Instant::now() < deadline, "failed thumbnails kept retrying");
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    draw(&ctx, &mut v, &[Key::ArrowRight, Key::Enter]);
    assert_eq!(v.session.as_ref().unwrap().as_ref().unwrap().index(), 1);
}

#[test]
fn failed_gallery_entry_shows_only_its_requested_path() {
    check_gallery_file_info(InfoLayout::Inline);
    check_gallery_file_info(InfoLayout::Wrapped);
    check_gallery_file_info(InfoLayout::Abbreviated);
}

#[derive(PartialEq)]
enum InfoLayout {
    Inline,
    Wrapped,
    Abbreviated,
}

fn check_gallery_file_info(layout: InfoLayout) {
    let abbreviated = layout == InfoLayout::Abbreviated;
    // Give egui spaces to break at inside the fixture. With only slashes,
    // a space or hyphen in the temporary root can win the first line break.
    let long_folder = "my album/".repeat(28);
    let (subfolder, width) = match layout {
        InfoLayout::Inline => (String::new(), 640.),
        InfoLayout::Wrapped => (long_folder, 1024.),
        InfoLayout::Abbreviated => (long_folder, 512.),
    };
    let dir = tempfile::tempdir().unwrap();
    let store = pureviewer::preferences::Store::new(dir.path().join("preferences.toml"));
    store.set_show_file_info(true).unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(store.clone()));
    // Allow room for the host's temporary directory in full-path cases.
    let mut size = egui::vec2(width, 256.);
    if !abbreviated {
        ctx.test_ui(Default::default(), |ui| {
            size.x += ui
                .painter()
                .layout_no_wrap(
                    dir.path().display().to_string(),
                    egui::FontId::proportional(11.),
                    egui::Color32::WHITE,
                )
                .size()
                .x;
        });
    }
    let folder = dir.path().join(subfolder);
    std::fs::create_dir_all(&folder).unwrap();
    let good = folder.join("corners-rotate.png");
    let bad = folder.join("corrupt.png");
    // Return from a one-row error path to a taller panel for the wrapped image.
    let missing = if abbreviated {
        folder.as_path()
    } else {
        dir.path()
    }
    .join("été 猫.png");
    std::fs::copy("tests/images/corners-rotate.png", &good).unwrap();
    std::fs::copy("tests/images/corrupt.png", &bad).unwrap();
    v.session = OpenPaths::new(
        good.clone(),
        vec![bad.clone(), missing.clone()],
        Depth::Shallow,
    )
    .open(&Default::default())
    .map(Some);
    let draw = |v: &mut Viewer, keys: &[Key]| draw_at(&ctx, v, keys, size);
    let check = |v: &mut Viewer, path: &std::path::Path, valid: bool| {
        let expected = if abbreviated {
            format!("…/{}", path.file_name().unwrap().to_string_lossy())
        } else {
            std::path::absolute(path).unwrap().display().to_string()
        };
        let deadline = Instant::now() + std::time::Duration::from_secs(3);
        let mut saw_path = false;
        loop {
            let out = draw(v, &[]);
            let texts: Vec<_> = out
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) => Some(t),
                    _ => None,
                })
                .collect();
            let labels: Vec<_> = texts.iter().map(|t| t.galley.text()).collect();
            // The bottom-anchored panel uses its previous height on the first
            // frame, which can put the new details row below the viewport.
            if saw_path {
                let label = texts
                    .iter()
                    .find(|t| t.galley.text() == expected)
                    .unwrap_or_else(|| panic!("{labels:?}"));
                let wrapped = layout == InfoLayout::Wrapped && path != missing;
                assert_eq!(
                    label.galley.rows.len(),
                    if wrapped { 2 } else { 1 },
                    "{labels:?}"
                );
                assert!(!label.galley.elided, "{labels:?}");
                if valid {
                    let details = texts
                        .iter()
                        .find(|t| t.galley.text().starts_with("2 × 3"))
                        .unwrap_or_else(|| panic!("{labels:?}"));
                    let path_rect = label.visual_bounding_rect();
                    let details_rect = details.visual_bounding_rect();
                    if layout == InfoLayout::Inline {
                        assert!(
                            (path_rect.center().y - details_rect.center().y).abs() <= 2.,
                            "{labels:?}"
                        );
                    } else {
                        assert!(details_rect.top() >= path_rect.bottom(), "{labels:?}");
                    }
                } else {
                    assert!(
                        !labels
                            .iter()
                            .any(|&s| s != expected && (s.contains('×') || s.contains(" · "))),
                        "{labels:?}"
                    );
                }
                return;
            }
            saw_path = labels.contains(&expected.as_str());
            assert!(
                Instant::now() < deadline,
                "expected {expected:?}, saw {labels:?}"
            );
            if !saw_path {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        }
    };
    check(&mut v, &good, true);
    draw(&mut v, &[Key::G]);
    draw(&mut v, &[Key::ArrowRight, Key::Enter]);
    check(&mut v, &bad, false);
    draw(&mut v, &[Key::ArrowRight]);
    check(&mut v, &missing, false);
    draw(&mut v, &[Key::I]);
    assert!(!store.read().unwrap().show_file_info);
    draw(&mut v, &[Key::I]);
    assert!(store.read().unwrap().show_file_info);
    draw(&mut v, &[Key::ArrowLeft]);
    draw(&mut v, &[Key::ArrowLeft]);
    check(&mut v, &good, true);
}

#[test]
fn clicking_abbreviated_missing_path_copies_without_dragging() {
    let _guard = crate::clipboard::COPY_TEST.lock().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let store = pureviewer::preferences::Store::new(dir.path().join("preferences.toml"));
    store.set_show_file_info(true).unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(store));
    let path = dir
        .path()
        .join("album/".repeat(30))
        .join("été 猫 avec un très long nom de fichier à copier en entier.png");
    v.session = Ok(Some(session::Session::single_file(path.clone())));
    let mut frame = |events| {
        ctx.test_ui(
            egui::RawInput {
                events,
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(210., 370.),
                )),
                ..Default::default()
            },
            |ui| v.draw(ui, None),
        )
    };
    let deadline = Instant::now() + std::time::Duration::from_secs(3);
    let pos = loop {
        if let Some(pos) = frame(vec![]).shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text().starts_with('…') => {
                Some(t.visual_bounding_rect().center())
            }
            _ => None,
        }) {
            break pos;
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(5));
    };
    let click = |pressed| Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    let menu = |pressed| Event::PointerButton {
        pos: egui::pos2(5., 5.),
        button: egui::PointerButton::Secondary,
        pressed,
        modifiers: Default::default(),
    };
    frame(vec![menu(true)]);
    frame(vec![menu(false)]);
    for key in [Key::ArrowDown, Key::ArrowRight] {
        frame(vec![Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        }]);
    }
    let opened = frame(vec![]);
    assert!(
        opened
            .shapes
            .iter()
            .any(|s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()=="Shuffle"))
    );
    frame(vec![Event::PointerMoved(pos), click(true)]);
    let dismissed = frame(vec![click(false)]);
    assert!(
        !dismissed
            .platform_output
            .commands
            .iter()
            .any(|c| matches!(c, egui::OutputCommand::CopyText(_)))
    );
    frame(vec![]);
    frame(vec![Event::PointerMoved(pos)]);
    let press = frame(vec![click(true)]);
    assert!(
        !press.viewport_output[&egui::ViewportId::ROOT]
            .commands
            .contains(&ViewportCommand::StartDrag)
    );
    let notices = |output: &egui::FullOutput| {
        output
            .shapes
            .iter()
            .filter(
                |s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == "Path copied"),
            )
            .count()
    };
    assert_eq!(notices(&dismissed), 0);
    assert_eq!(notices(&press), 0);
    let release = frame(vec![click(false)]);
    assert_eq!(notices(&frame(vec![])), 1);
    assert!(release.platform_output.commands.iter().any(
        |c| matches!(c,egui::OutputCommand::CopyText(text) if text == path.to_str().unwrap())
    ));
}

#[test]
fn short_window_keeps_error_filename_above_file_info() {
    for (directory, basename) in [
        ("november", "missing.png"),
        ("november/autumn-vacation-in-the-mountains", "missing.png"),
        (
            "november",
            "missing-photo-with-a-very-long-name-from-the-autumn-vacation-in-the-mountains.png",
        ),
    ] {
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx, None);
        v.session = Ok(Some(session::Session::single_file(
            format!("/tmp/holiday-photos/{directory}/{basename}").into(),
        )));
        v.show_file_info = true;
        let window = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(280., 150.));
        let frame = |v: &mut Viewer| {
            ctx.test_ui(
                egui::RawInput {
                    screen_rect: Some(window),
                    ..Default::default()
                },
                |ui| v.draw(ui, None),
            )
        };
        let deadline = Instant::now() + std::time::Duration::from_secs(3);
        let filename = |out: &egui::FullOutput| {
            out.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == basename => {
                    Some(t.visual_bounding_rect())
                }
                _ => None,
            })
        };
        while filename(&frame(&mut v)).is_none() {
            assert!(Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        frame(&mut v);
        let out = frame(&mut v);
        let panel = out
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Rect(r) if r.rect.left() > 0. && r.rect.bottom() > 130. => {
                    Some(r.rect)
                }
                _ => None,
            })
            .unwrap();
        if directory.contains('/') {
            assert!(panel.height() > 30., "expected a wrapped path: {panel:?}");
        }
        let name = filename(&out).unwrap();
        assert!(name.bottom() <= panel.top(), "{name:?} overlaps {panel:?}");
        for shape in &out.shapes {
            if let egui::Shape::LineSegment { .. } = shape.shape {
                assert!(
                    window.contains_rect(shape.shape.visual_bounding_rect()),
                    "error symbol clipped"
                );
            }
        }
        v.show_file_info = false;
        let hidden = frame(&mut v);
        let centered = filename(&hidden).unwrap();
        if basename != "missing.png" {
            let layout = |out: &egui::FullOutput| {
                out.shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        egui::Shape::Text(t) if t.galley.text() == basename => {
                            Some((t.galley.rows.len(), t.galley.elided))
                        }
                        _ => None,
                    })
                    .unwrap()
            };
            assert!(layout(&out).1);
            assert_eq!(layout(&hidden), (3, false));
        }
        assert!(centered.bottom() > panel.top());
    }
}

#[test]
fn sorting_the_current_image_leaves_cleared_history_empty() {
    let dir = tempfile::tempdir().unwrap();
    let store = pureviewer::preferences::Store::new(dir.path().join("preferences.toml"));
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(store.clone()));
    let file = PathBuf::from("tests/images/red.png");
    v.session = OpenPaths::new(file.clone(), vec!["a.png".into()], Depth::Shallow)
        .open(&Default::default())
        .map(Some);
    let deadline = Instant::now() + std::time::Duration::from_secs(5);
    while store.history().unwrap().paths.is_empty() {
        draw(&ctx, &mut v, &[]);
        assert!(Instant::now() < deadline);
    }
    v.recent.clear(&ctx);
    while v.recent.has_pending_writes() {
        draw(&ctx, &mut v, &[]);
        assert!(Instant::now() < deadline);
    }
    assert!(store.history().unwrap().paths.is_empty());
    for sort in [Sort::Name, Sort::Shuffle, Sort::Original] {
        v.session
            .as_mut()
            .unwrap()
            .as_mut()
            .unwrap()
            .request_sort(sort);
        loop {
            draw(&ctx, &mut v, &[]);
            let session = v.session.as_ref().unwrap().as_ref().unwrap();
            assert_eq!(session.current(), file);
            assert!(Instant::now() < deadline);
            if session.pending_since().is_none() && !v.recent.has_pending_writes() {
                break;
            }
        }
        assert!(store.history().unwrap().paths.is_empty());
    }
    draw(&ctx, &mut v, &[Key::ArrowRight, Key::ArrowLeft]);
    while store.history().unwrap().paths.is_empty() {
        draw(&ctx, &mut v, &[]);
        assert!(Instant::now() < deadline);
    }
}

#[test]
fn changing_and_replacing_directory_order_never_waits_for_the_preferences_lock() {
    let dir = tempfile::tempdir().unwrap();
    let store = pureviewer::preferences::Store::new(dir.path().join("preferences.toml"));
    std::fs::write(dir.path().join("1.png"), []).unwrap();
    std::fs::write(dir.path().join("2.png"), []).unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(store.clone()));
    v.session = Ok(None);
    v.startup = Some(OpenPaths::new(
        dir.path().to_owned(),
        vec![],
        Depth::Shallow,
    ));
    v.gallery.visible = true;
    let deadline = Instant::now() + std::time::Duration::from_secs(3);
    while matches!(v.session, Ok(None)) || v.opening.started_at().is_some() {
        draw(&ctx, &mut v, &[]);
        assert!(Instant::now() < deadline);
    }
    let lock = std::fs::File::create(dir.path().join(".preferences.lock")).unwrap();
    lock.lock().unwrap();
    let (done, wait) = std::sync::mpsc::channel();
    let release = std::thread::spawn(move || {
        let finished = wait.recv_timeout(std::time::Duration::from_secs(2)).is_ok();
        drop(lock);
        finished
    });
    for sort in [Sort::Name, Sort::Shuffle, Sort::Original, Sort::Newest] {
        gallery_sort(&ctx, &mut v, sort);
    }
    assert_eq!(
        v.session.as_ref().unwrap().as_ref().unwrap().sort(),
        Sort::Newest
    );
    v.session = Ok(None);
    let _ = done.send(());
    assert!(
        release.join().unwrap(),
        "menu or replacement waited for preferences"
    );
    drop(v);
    assert_eq!(store.read().unwrap().directory_sort, Sort::Newest);
}

#[test]
fn closing_a_directory_viewer_does_not_wait_indefinitely_for_preferences() {
    let dir = tempfile::tempdir().unwrap();
    let store = pureviewer::preferences::Store::new(dir.path().join("preferences.toml"));
    std::fs::write(dir.path().join("1.png"), []).unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(store));
    v.session = Ok(None);
    v.startup = Some(OpenPaths::new(
        dir.path().to_owned(),
        vec![],
        Depth::Shallow,
    ));
    v.gallery.visible = true;
    let deadline = Instant::now() + std::time::Duration::from_secs(3);
    while matches!(v.session, Ok(None)) || v.opening.started_at().is_some() {
        draw(&ctx, &mut v, &[]);
        assert!(Instant::now() < deadline);
    }
    let lock = std::fs::File::create(dir.path().join(".preferences.lock")).unwrap();
    lock.lock().unwrap();
    let (done, wait) = std::sync::mpsc::channel();
    let release = std::thread::spawn(move || {
        let finished = wait.recv_timeout(std::time::Duration::from_secs(2)).is_ok();
        drop(lock);
        finished
    });
    gallery_sort(&ctx, &mut v, Sort::Name);
    drop(v);
    let _ = done.send(());
    assert!(
        release.join().unwrap(),
        "window close waited for preferences"
    );
}

#[test]
fn gallery_drag_respects_scrolled_partial_rows_gaps_and_menu_dismissal() {
    for (spacing, gap_x, tile_x) in [(4, 267., 268.), (8, 269., 270.), (16, 271., 272.)] {
        check_scrolled_gallery_drag(spacing, gap_x, tile_x);
    }
}

fn check_scrolled_gallery_drag(spacing: u32, gap_x: f32, tile_x: f32) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    std::fs::write(&path, format!("thumbnail_spacing = {spacing}")).unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(pureviewer::preferences::Store::new(path)));
    draw(&ctx, &mut v, &[Key::G]);
    let frame = |v: &mut Viewer, events| {
        let out = ctx.test_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(800., 356.),
                )),
                events,
                ..Default::default()
            },
            |ui| v.draw(ui, None),
        );
        out.viewport_output[&egui::ViewportId::ROOT]
            .commands
            .contains(&ViewportCommand::StartDrag)
    };
    let primary = |pos, pressed| Event::PointerButton {
        pos,
        pressed,
        button: egui::PointerButton::Primary,
        modifiers: Default::default(),
    };
    frame(
        &mut v,
        vec![Event::MouseWheel {
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            unit: egui::MouseWheelUnit::Page,
            delta: egui::vec2(0., -1.),
            modifiers: Default::default(),
        }],
    );
    // Three equal columns span 800 points. At the bottom only the
    // first slot of the last row is occupied.
    let empty = egui::pos2(700., 200.);
    let gap = egui::pos2(gap_x, 50.);
    let tile = egui::pos2(tile_x, 50.);
    let page = |y| Event::MouseWheel {
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        unit: egui::MouseWheelUnit::Page,
        delta: egui::vec2(0., y),
        modifiers: Default::default(),
    };
    assert!(!frame(
        &mut v,
        vec![primary(empty, true), page(1.), primary(empty, false)]
    ));
    assert!(v.gallery.visible);
    frame(&mut v, vec![page(-1.)]);
    for (start, end) in [(empty, empty), (gap, tile)] {
        assert!(frame(&mut v, vec![primary(start, true)]));
        assert!(!frame(&mut v, vec![primary(end, false)]));
        assert!(v.gallery.visible);
    }
    // A short drag across the gutter can still count as a click in egui.
    assert!(!frame(
        &mut v,
        vec![primary(egui::pos2(gap_x - spacing as f32, 50.), true)]
    ));
    assert!(!frame(&mut v, vec![primary(tile, false)]));
    assert!(v.gallery.visible);
    for pos in [empty, tile] {
        frame(
            &mut v,
            vec![Event::PointerButton {
                pos: egui::pos2(40., 130.),
                pressed: true,
                button: egui::PointerButton::Secondary,
                modifiers: Default::default(),
            }],
        );
        assert!(v.menu.is_open());
        assert!(!frame(&mut v, vec![primary(pos, true)]));
        assert!(!frame(&mut v, vec![primary(pos, false)]));
        assert!(!v.menu.is_open());
        assert!(v.gallery.visible);
    }
    assert_eq!(v.session.as_ref().unwrap().as_ref().unwrap().index(), 0);
    let last = egui::pos2(100., 200.);
    assert!(v.gallery.drag.offered.is_empty());
    v.gallery.drag.accept = true;
    assert!(!frame(
        &mut v,
        vec![primary(last, true), Event::PointerMoved(tile)]
    ));
    assert_eq!(
        v.gallery.drag.offered,
        [std::path::absolute("one").unwrap()]
    );
    assert!(!ctx.input(|i| i.pointer.primary_down()));
    assert!(v.gallery.visible);
    // The compositor took the release. A new click at the same scrolled
    // position should still open the last occurrence.
    assert!(!frame(
        &mut v,
        vec![primary(last, true), primary(last, false)]
    ));
    assert!(!v.gallery.visible);
    assert_eq!(v.session.as_ref().unwrap().as_ref().unwrap().index(), 3);
}

#[test]
fn gallery_matches_each_release_to_its_press_before_processing_later_events() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    draw(&ctx, &mut v, &[Key::G]);
    let frame = |v: &mut Viewer, events| {
        let out = ctx.test_ui(
            egui::RawInput {
                events,
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(512., 256.),
                )),
                ..Default::default()
            },
            |ui| v.draw(ui, None),
        );
        out.viewport_output[&egui::ViewportId::ROOT]
            .commands
            .contains(&ViewportCommand::StartDrag)
    };
    let primary = |pos, pressed| Event::PointerButton {
        pos,
        pressed,
        button: egui::PointerButton::Primary,
        modifiers: Default::default(),
    };
    let gap = egui::pos2(256., 100.);
    let tile = egui::pos2(350., 100.);
    // A native move must belong to a press still held at dispatch.
    assert!(!frame(
        &mut v,
        vec![primary(gap, true), primary(gap, false), primary(tile, true)]
    ));
    assert!(frame(
        &mut v,
        vec![
            Event::PointerMoved(gap),
            primary(gap, false),
            primary(gap, true)
        ]
    ));
    assert!(!frame(&mut v, vec![primary(gap, false)]));
    assert!(!frame(
        &mut v,
        vec![primary(gap, true), primary(gap, false)]
    ));
    // A background click must not make a subsequent drag count as a click.
    frame(
        &mut v,
        vec![
            primary(gap, true),
            primary(gap, false),
            primary(tile, true),
            Event::PointerMoved(gap),
            Event::PointerMoved(tile),
            primary(tile, false),
        ],
    );
    assert!(v.gallery.visible);
    frame(&mut v, vec![primary(gap, true)]);
    frame(&mut v, vec![primary(gap, false), primary(tile, true)]);
    assert!(v.gallery.visible);
    assert_eq!(v.session.as_ref().unwrap().as_ref().unwrap().index(), 0);
    frame(&mut v, vec![primary(tile, false), Event::PointerMoved(gap)]);
    assert!(!v.gallery.visible);
    assert_eq!(v.session.as_ref().unwrap().as_ref().unwrap().index(), 1);
}

mod discovery;
mod frame;

#[test]
fn gallery_drag_shows_the_cached_pressed_picture_but_offers_the_original_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("02 Été #100%.png");
    image::RgbaImage::from_pixel(320, 160, image::Rgba([255, 0, 0, 128]))
        .save(&path)
        .unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.session = OpenPaths::new("other".into(), vec![path.clone()], Depth::Shallow)
        .open(&Default::default())
        .map(Some);
    let size = egui::vec2(512., 256.);
    let deadline = Instant::now() + std::time::Duration::from_secs(3);
    let mut keys = &[Key::G][..];
    loop {
        if draw_at(&ctx, &mut v, keys, size)
            .uploads()
            .any(|(_, delta)| delta.image.resolution() == [320, 160])
        {
            break;
        }
        keys = &[];
        assert!(Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }

    // A changed file cannot affect the picture already shown in the grid.
    std::fs::write(&path, b"changed").unwrap();
    v.gallery.drag.accept = true;
    ctx.test_ui(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
            events: vec![
                Event::PointerButton {
                    pos: egui::pos2(350., 100.),
                    pressed: true,
                    button: egui::PointerButton::Primary,
                    modifiers: Default::default(),
                },
                Event::PointerMoved(egui::pos2(50., 100.)),
            ],
            ..Default::default()
        },
        |ui| v.draw(ui, None),
    );
    assert_eq!(v.gallery.drag.offered, [path]);
    let preview = v.gallery.drag.preview.as_ref().expect("pressed picture");
    assert_eq!(preview.resolution(), [320, 160]);
    assert_eq!(preview[(0, 0)].to_array(), [128, 0, 0, 128]);
    // The second tile starts at (258, 0), flush with the top edge.
    // Motion crossed into another tile before the native handoff.
    let icon = v.gallery.drag.icon.as_ref().unwrap();
    assert_eq!(icon.edge, 254);
    assert_eq!(icon.offset, [-92, -100]);
    #[cfg(target_os = "macos")]
    {
        let tile = v.gallery.drag.native_tile.unwrap();
        assert_eq!([tile.x, tile.y, tile.edge], [-92., -100., 254.]);
        assert_eq!([tile.u, tile.v, tile.du, tile.dv], [0.25, 0., 0.5, 1.]);
    }
    assert!(v.gallery.visible);
    assert_eq!(v.session.as_ref().unwrap().as_ref().unwrap().index(), 0);
}

#[test]
fn gallery_drag_offers_the_pressed_file_once_and_leaves_the_next_click_available() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    let path = "a 雪 #50%.gif";
    v.session = OpenPaths::new("z".into(), vec![path.into()], Depth::Shallow)
        .open(&Default::default())
        .map(Some);
    draw(&ctx, &mut v, &[Key::G]);
    let frame = |v: &mut Viewer, events| {
        let out = ctx.test_ui(
            egui::RawInput {
                events,
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(512., 256.),
                )),
                ..Default::default()
            },
            |ui| v.draw(ui, None),
        );
        assert!(
            !out.viewport_output[&egui::ViewportId::ROOT]
                .commands
                .contains(&ViewportCommand::StartDrag)
        );
    };
    let pos = egui::pos2(350., 100.);
    let primary = |pressed| Event::PointerButton {
        pos,
        pressed,
        button: egui::PointerButton::Primary,
        modifiers: Default::default(),
    };
    let limit = ctx.options(|o| o.input_options.max_click_dist);
    let across = Event::PointerMoved(egui::pos2(50., 100.));
    frame(
        &mut v,
        vec![
            primary(true),
            Event::PointerMoved(pos + egui::vec2(limit, 0.)),
        ],
    );
    assert!(v.gallery.drag.offered.is_empty());
    // A pending sort must not swap the cells until the press and drag end.
    v.session
        .as_mut()
        .unwrap()
        .as_mut()
        .unwrap()
        .request_sort(Sort::Name);
    let deadline = Instant::now() + std::time::Duration::from_secs(3);
    for _ in 0..5 {
        draw(&ctx, &mut v, &[]);
        assert_eq!(v.session.as_ref().unwrap().as_ref().unwrap().index(), 0);
    }
    v.gallery.drag.accept = true;
    frame(&mut v, vec![across.clone(), Event::PointerMoved(pos)]);
    // The system can take mouse-up. A native drag remains active even
    // after egui has forgotten the held pointer.
    frame(&mut v, vec![across]);
    assert!(v.gallery.hold_order(&ctx));
    v.gallery.drag.accept = false;
    while v
        .session
        .as_ref()
        .unwrap()
        .as_ref()
        .unwrap()
        .pending_since()
        .is_some()
    {
        draw(&ctx, &mut v, &[]);
        assert!(Instant::now() < deadline);
    }
    assert_eq!(v.gallery.drag.offered, [std::path::absolute(path).unwrap()]);
    assert!(v.gallery.visible);
    assert_eq!(v.session.as_ref().unwrap().as_ref().unwrap().index(), 1);
    frame(&mut v, vec![primary(true), primary(false)]);
    assert!(!v.gallery.visible);
    assert_eq!(v.session.as_ref().unwrap().as_ref().unwrap().index(), 1);
}

#[test]
fn gallery_file_drag_requires_an_ordinary_press_still_held_at_frame_end() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    draw(&ctx, &mut v, &[Key::G]);
    let pos = egui::pos2(350., 100.);
    let primary = |pressed, modifiers| Event::PointerButton {
        pos,
        pressed,
        button: egui::PointerButton::Primary,
        modifiers,
    };
    let down = primary(true, Default::default());
    let motion = Event::PointerMoved(egui::pos2(320., 100.));
    for events in [
        vec![
            down.clone(),
            motion.clone(),
            primary(false, Default::default()),
        ],
        vec![down.clone(), motion.clone(), down.clone()],
        vec![down.clone(), motion.clone(), Event::PointerGone],
        vec![
            down.clone(),
            motion.clone(),
            Event::MouseWheel {
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Unknown,
                unit: egui::MouseWheelUnit::Line,
                delta: egui::vec2(0., -1.),
                modifiers: Default::default(),
            },
        ],
        vec![down, motion.clone(), Event::WindowFocused(false)],
        vec![
            Event::WindowFocused(true),
            primary(true, egui::Modifiers::SHIFT),
            motion,
        ],
    ] {
        ctx.test_ui(
            egui::RawInput {
                events,
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(512., 256.),
                )),
                ..Default::default()
            },
            |ui| v.draw(ui, None),
        );
        assert!(v.gallery.drag.offered.is_empty());
        assert!(v.gallery.visible);
    }
}

#[test]
fn gallery_drag_rejects_parent_segments_that_file_url_receivers_can_normalize() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.session = OpenPaths::new(
        "one".into(),
        vec!["symlink/../other.gif".into()],
        Depth::Shallow,
    )
    .open(&Default::default())
    .map(Some);
    draw(&ctx, &mut v, &[Key::G]);
    ctx.test_ui(
        egui::RawInput {
            events: vec![
                Event::PointerButton {
                    pos: egui::pos2(350., 100.),
                    pressed: true,
                    button: egui::PointerButton::Primary,
                    modifiers: Default::default(),
                },
                Event::PointerMoved(egui::pos2(380., 100.)),
            ],
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(512., 256.),
            )),
            ..Default::default()
        },
        |ui| v.draw(ui, None),
    );
    assert!(v.gallery.drag.offered.is_empty());
    assert!(v.gallery.visible);
}

#[test]
fn gallery_copy_uses_the_clicked_full_image_without_moving_the_highlight() {
    let _guard = clipboard::COPY_TEST.lock().unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.session = OpenPaths::new(
        "tests/images/red.png".into(),
        vec!["tests/images/corners-mirror.png".into()],
        Depth::Shallow,
    )
    .open(&Default::default())
    .map(Some);
    draw(&ctx, &mut v, &[Key::G]);
    wait_for_copy_thumbnail(&ctx, &mut v);
    copy_second_thumbnail(&ctx, &mut v);
    let deadline = Instant::now() + std::time::Duration::from_secs(3);
    while v.copy.copied.is_none() {
        assert!(Instant::now() < deadline);
        draw(&ctx, &mut v, &[]);
    }
    let pixels = image::load_from_memory(&v.copy.copied.unwrap().bytes)
        .unwrap()
        .into_rgba8();
    assert_eq!(pixels.dimensions(), (3, 2));
    assert_eq!(pixels.get_pixel(0, 0)[0], 30);
    assert_eq!(v.session.unwrap().unwrap().index(), 0);
    assert!(v.gallery.visible);
}

fn wait_for_copy_thumbnail(ctx: &egui::Context, v: &mut Viewer) {
    let deadline = Instant::now() + std::time::Duration::from_secs(3);
    while !draw_at(ctx, v, &[], egui::vec2(512., 256.))
        .uploads()
        .any(|(_, d)| d.image.resolution().into_iter().min() == Some(2))
    {
        assert!(Instant::now() < deadline);
    }
}
fn copy_second_thumbnail(ctx: &egui::Context, v: &mut Viewer) {
    let _ = ctx.test_ui(
        egui::RawInput {
            events: vec![Event::PointerButton {
                pos: egui::pos2(350., 100.),
                button: egui::PointerButton::Secondary,
                pressed: true,
                modifiers: Default::default(),
            }],
            ..Default::default()
        },
        |ui| v.draw(ui, None),
    );
    draw(ctx, v, &[Key::ArrowDown]);
    draw(ctx, v, &[Key::Enter]);
}
#[test]
fn replacing_a_displayed_thumbnail_source_prevents_copying_the_replacement() {
    let _guard = clipboard::COPY_TEST.lock().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("photo.png");
    std::fs::copy("tests/images/corners-mirror.png", &path).unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.session = OpenPaths::new(
        "tests/images/red.png".into(),
        vec![path.clone()],
        Depth::Shallow,
    )
    .open(&Default::default())
    .map(Some);
    draw(&ctx, &mut v, &[Key::G]);
    wait_for_copy_thumbnail(&ctx, &mut v);
    std::fs::copy("tests/images/red.png", &path).unwrap();
    copy_second_thumbnail(&ctx, &mut v);
    let deadline = Instant::now() + std::time::Duration::from_secs(3);
    loop {
        let out = draw_at(&ctx, &mut v, &[], egui::vec2(512., 256.));
        assert!(v.copy.copied.is_none());
        if out.shapes.iter().any(|s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()=="Image changed since loading")) {break;}
        assert!(Instant::now() < deadline);
    }
}

#[test]
fn gallery_ignores_copy_hit_when_the_window_resizes_on_press() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.session = OpenPaths::new(
        "tests/images/corners-mirror.png".into(),
        vec!["tests/images/red.png".into()],
        Depth::Shallow,
    )
    .open(&Default::default())
    .map(Some);
    draw(&ctx, &mut v, &[Key::G]);
    wait_for_copy_thumbnail(&ctx, &mut v);
    let _ = ctx.test_ui(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(440., 256.),
            )),
            events: vec![Event::PointerButton {
                pos: egui::pos2(300., 100.),
                button: egui::PointerButton::Secondary,
                pressed: true,
                modifiers: Default::default(),
            }],
            ..Default::default()
        },
        |ui| v.draw(ui, None),
    );
    assert!(
        !v.copy
            .has_target(v.session.as_ref().unwrap().as_ref().unwrap())
    );
}
mod search;

mod settings;

#[test]
fn spacious_gallery_keeps_a_visible_thumbnail_in_windows_narrower_than_the_gap() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    std::fs::write(&path, "thumbnail_spacing = 16").unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(pureviewer::preferences::Store::new(path)));
    draw(&ctx, &mut v, &[Key::G]);
    for width in [1., 3., 12., 16., 21.] {
        let out = draw_at(&ctx, &mut v, &[], egui::vec2(width, 120.));
        let rect = outline(&out);
        assert!(rect.is_positive() && ctx.content_rect().contains_rect(rect));
        assert!(
            out.shapes
                .iter()
                .any(|s| matches!(&s.shape, egui::Shape::Rect(r)
            if r.rect.intersect(s.clip_rect) == rect && r.stroke_kind == egui::StrokeKind::Inside
            && r.stroke.width == 2.0_f32.min(rect.width() / 2.)))
        );
    }
}

#[test]
fn narrow_gallery_drag_targets_match_the_painted_edge_at_fractional_scale() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    for spacing in [4, 8, 16] {
        std::fs::write(&path, format!("thumbnail_spacing = {spacing}")).unwrap();
        let ctx = egui::Context::default();
        ctx.set_pixels_per_point(1.25);
        let mut v = viewer(
            &ctx,
            Some(pureviewer::preferences::Store::new(path.clone())),
        );
        v.gallery.drag.accept = true;
        draw(&ctx, &mut v, &[Key::G]);
        let size = egui::vec2(127.2, 200.);
        let out = draw_at(&ctx, &mut v, &[], size);
        assert_eq!(out.pixels_per_point, 1.25);
        let edge = outline(&out).center_bottom();
        let half_pixel = egui::vec2(0., -0.4);
        let press = |pos, pressed| Event::PointerButton {
            pos,
            pressed,
            button: egui::PointerButton::Primary,
            modifiers: Default::default(),
        };
        let mut starts_window_drag = |events| {
            let frame = ctx.test_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                    events,
                    ..Default::default()
                },
                |ui| v.draw(ui, None),
            );
            frame.viewport_output[&egui::ViewportId::ROOT]
                .commands
                .contains(&ViewportCommand::StartDrag)
        };
        let gap = edge - half_pixel;
        assert!(starts_window_drag(vec![press(gap, true)]));
        starts_window_drag(vec![press(gap, false)]);
        assert!(!starts_window_drag(vec![
            press(edge + half_pixel, true),
            Event::PointerMoved(outline(&out).center())
        ]));
        assert_eq!(
            v.gallery.drag.offered,
            [std::path::absolute("one").unwrap()]
        );
    }
}

mod tabs;

#[cfg(target_os = "macos")]
mod downscaling;

#[cfg(target_os = "macos")]
#[test]
fn mac_window_drag_waits_for_movement_of_the_held_press() {
    use egui::{PointerButton, ViewportId};
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    let ctx = egui::Context::default();
    let starts = Arc::new(AtomicUsize::new(0));
    let record = starts.clone();
    macos::window_drag::install(&ctx, move |_| {
        record.fetch_add(1, Ordering::Relaxed);
    });
    let mut v = viewer(&ctx, None);
    v.session = Ok(Some(session::Session::single_file(
        "tests/images/corners-rotate.png".into(),
    )));
    let deadline = Instant::now() + std::time::Duration::from_secs(2);
    while !v.loader.showing_image() {
        draw(&ctx, &mut v, &[]);
        assert!(Instant::now() < deadline);
    }
    let pos = egui::pos2(211., 175.);
    let button = |pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    let movement = Event::PointerMoved(egui::pos2(240., 175.));
    let mut frame = |focused, events| {
        let out = ctx.test_ui(
            egui::RawInput {
                focused,
                events,
                ..Default::default()
            },
            |ui| v.draw(ui, None),
        );
        let commands = &out.viewport_output[&ViewportId::ROOT].commands;
        assert!(
            !commands.iter().any(|c| matches!(
                c,
                ViewportCommand::StartDrag | ViewportCommand::OuterPosition(_)
            )),
            "{commands:?}"
        );
    };
    frame(false, vec![Event::WindowFocused(false)]);
    frame(
        true,
        vec![Event::WindowFocused(true), button(true), button(false)],
    );
    frame(false, vec![Event::WindowFocused(false)]);
    frame(true, vec![button(true), Event::WindowFocused(true)]);
    frame(true, vec![Event::PointerMoved(pos)]);
    // Finder windows share the egui context but have separate event streams.
    let mut other = egui::RawInput {
        viewport_id: ViewportId::from_hash_of("other"),
        events: vec![movement.clone(), Event::WindowFocused(false)],
        ..Default::default()
    };
    other.viewports.entry(other.viewport_id).or_default();
    ctx.test_ui(other, |_| {});
    assert_eq!(starts.load(Ordering::Relaxed), 0);
    frame(true, vec![movement.clone()]);
    // AppKit can take the mouse-up. A later hover must not remain a drag.
    frame(true, vec![movement.clone()]);
    assert!(!ctx.input(|i| i.pointer.primary_down()));
    assert_eq!(starts.load(Ordering::Relaxed), 1);

    // Even if motion and release arrive in the same frame, AppKit must
    // never receive a late request. A focus loss cancels a held press too.
    frame(true, vec![button(false)]);
    frame(true, vec![button(true), movement.clone(), button(false)]);
    frame(true, vec![button(true)]);
    frame(false, vec![Event::WindowFocused(false)]);
    frame(true, vec![Event::WindowFocused(true), movement.clone()]);
    assert_eq!(starts.load(Ordering::Relaxed), 1);
    frame(true, vec![button(true), movement.clone()]);
    assert_eq!(starts.load(Ordering::Relaxed), 2);

    // On an overflowing image, a Command-click and a new plain press
    // can arrive together. Only the second press is still down, to pan.
    frame(true, vec![Event::Zoom(2.)]);
    frame(
        true,
        vec![
            Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::COMMAND | egui::Modifiers::MAC_CMD,
            },
            button(false),
            button(true),
            movement.clone(),
        ],
    );
    assert_eq!(starts.load(Ordering::Relaxed), 2);
    assert!(ctx.input(|i| i.pointer.primary_down()));
    frame(true, vec![button(false)]);
    frame(true, vec![button(true), movement.clone()]);
    assert_eq!(starts.load(Ordering::Relaxed), 2);
    assert!(ctx.input(|i| i.pointer.primary_down()));
    frame(true, vec![button(false)]);

    // Handing off a Finder window's drag must reset only its own input.
    frame(true, vec![button(true)]);
    let id = ViewportId::from_hash_of("finder");
    let mut child = egui::RawInput {
        viewport_id: id,
        events: vec![button(true), movement],
        ..Default::default()
    };
    child.viewports.entry(id).or_default();
    ctx.test_ui(child, |ui| {
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag)
    });
    assert_eq!(starts.load(Ordering::Relaxed), 3);
    assert!(!ctx.input_for(id, |i| i.pointer.primary_down()));
    assert!(ctx.input_for(ViewportId::ROOT, |i| i.pointer.primary_down()));
}
mod gif_thumbnails;
mod idle_pointer;
#[cfg(any(target_os = "macos", feature = "video"))]
mod video_resolution;

#[cfg(any(target_os = "macos", feature = "video"))]
#[test]
fn unavailable_video_keeps_external_handoff_and_image_navigation() {
    if !crate::video::test_process(false) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("test.webm");
    std::fs::write(&path, b"\x1a\x45\xdf\xa3webm").unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.session = OpenPaths::new(path, vec!["tests/images/red.png".into()], Depth::Shallow)
        .open(&Default::default())
        .map(Some);
    let start = Instant::now();
    while !v.loader.showing_error() {
        draw(&ctx, &mut v, &[]);
        assert!(start.elapsed().as_secs() < 5);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let error = draw_at(&ctx, &mut v, &[], egui::vec2(512., 256.));
    assert!(error.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text().contains("Video unavailable. Check libmpv in Settings → Experimental and restart."))));
    let _ = ctx.test_ui(
        egui::RawInput {
            events: vec![Event::PointerButton {
                pos: egui::pos2(60., 60.),
                button: egui::PointerButton::Secondary,
                pressed: true,
                modifiers: Default::default(),
            }],
            ..Default::default()
        },
        |ui| v.draw(ui, None),
    );
    assert!(v.menu.is_open());
    let out = draw_at(&ctx, &mut v, &[], egui::vec2(740., 600.));
    assert!(
        out.shapes
            .iter()
            .any(|s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()=="Open Externally"))
    );
    draw(&ctx, &mut v, &[Key::Escape]);
    draw(&ctx, &mut v, &[Key::ArrowRight]);
    while !v.loader.showing_image() {
        draw(&ctx, &mut v, &[]);
        assert!(start.elapsed().as_secs() < 5);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

#[cfg(any(target_os = "macos", feature = "video"))]
#[test]
#[ignore = "requires PUREVIEWER_LIBMPV and synthetic PUREVIEWER_TEST_CLIPS"]
fn video_frames_change_and_sound_belongs_to_the_active_tab() {
    if !crate::video::test_process(true) {
        return;
    }
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    let dir = PathBuf::from(std::env::var_os("PUREVIEWER_TEST_CLIPS").unwrap());
    v.session = OpenPaths::new(
        dir.join("tone.mkv"),
        vec!["tests/images/red.png".into(), dir.join("bars.mov")],
        Depth::Shallow,
    )
    .open(&Default::default())
    .map(Some);
    let observe = |v: &mut Viewer| {
        let start = Instant::now();
        let mut first = None;
        while start.elapsed().as_secs() < 5 {
            let frame = draw_at(&ctx, v, &[], egui::vec2(512., 256.));
            assert!(!v.loader.showing_error(), "clip failed");
            for (_, upload) in frame.uploads() {
                let egui::ImageData::Color(image) = &upload.image;
                if image.resolution() == [160, 90]
                    && first.get_or_insert_with(|| image.clone()).pixels() != image.pixels()
                {
                    return;
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(8));
        }
        panic!("no motion");
    };
    draw(&ctx, &mut v, &[]);
    // An early seek and one beyond the end of the short sample must leave it playable.
    draw(&ctx, &mut v, &[Key::L]);
    observe(&mut v);
    draw(&ctx, &mut v, &[Key::L]);
    observe(&mut v);
    draw(&ctx, &mut v, &[Key::Space]);
    let pointer = |v: &mut Viewer, time, events| {
        ctx.test_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(512., 256.),
                )),
                time: Some(time),
                events,
                ..Default::default()
            },
            |ui| v.draw(ui, None),
        )
    };
    let clock = |out: &crate::test_ui::TestOutput| {
        out.shapes
            .iter()
            .any(|s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text().starts_with("0:")))
    };
    let active = pointer(
        &mut v,
        10.,
        vec![Event::PointerMoved(egui::pos2(200., 80.))],
    );
    assert!(clock(&active), "missing playback time");
    let idle = pointer(&mut v, 12., vec![]);
    assert_eq!(idle.platform_output.cursor_icon, egui::CursorIcon::None);
    assert!(!clock(&idle));
    for key in [Key::Period, Key::Comma] {
        let step = draw_at(&ctx, &mut v, &[key], egui::vec2(512., 256.));
        assert_eq!(step.platform_output.cursor_icon, egui::CursorIcon::None);
        assert!(!clock(&step));
    }
    let hidden = draw_at(&ctx, &mut v, &[Key::M], egui::vec2(512., 256.));
    assert_eq!(hidden.platform_output.cursor_icon, egui::CursorIcon::None);
    assert!(!clock(&hidden));
    assert!(
        !hidden
            .shapes
            .iter()
            .any(|s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()=="Sound on"))
    );
    draw(&ctx, &mut v, &[Key::M]);
    {
        let y = active
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text().starts_with("0:") => {
                    Some(t.visual_bounding_rect().center().y)
                }
                _ => None,
            })
            .unwrap();
        let press = |x, pressed| Event::PointerButton {
            pos: egui::pos2(x, y),
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        pointer(&mut v, 13., vec![Event::PointerMoved(egui::pos2(73., y))]);
        let hover = pointer(&mut v, 16., vec![]);
        assert_ne!(hover.platform_output.cursor_icon, egui::CursorIcon::None);
        pointer(&mut v, 17., vec![press(445., true)]);
        assert!(v.loader.sound);
        let drag = pointer(&mut v, 20., vec![Event::PointerMoved(egui::pos2(30., 80.))]);
        assert!(clock(&drag));
        assert_eq!(v.loader.volume, 0);
        pointer(&mut v, 21., vec![press(30., false)]);
        assert!(!v.loader.sound);
        pointer(
            &mut v,
            22.,
            vec![Event::PointerMoved(egui::pos2(200., 80.))],
        );
        pointer(&mut v, 24., vec![]);
        draw(&ctx, &mut v, &[Key::M]);
        assert!(v.loader.sound && v.loader.volume > 0);
        draw(&ctx, &mut v, &[Key::M]);
        pointer(&mut v, 25., vec![press(295., true), press(295., false)]);
        let start = Instant::now();
        loop {
            let frame = draw_at(&ctx, &mut v, &[], egui::vec2(512., 256.));
            // Check the decoder's position after it replaces the preview.
            if !v.loader.clip.as_ref().unwrap().seek_pending()
                && frame
                    .shapes
                    .iter()
                    .any(|s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text().starts_with("0:01 / ")))
            {
                break;
            }
            assert!(start.elapsed().as_secs() < 2, "paused seek did not settle");
            std::thread::sleep(std::time::Duration::from_millis(8));
        }
    }
    // Allow any frames in flight to drain, then the displayed clip should stay still.
    for i in 0..30 {
        std::thread::sleep(std::time::Duration::from_millis(12));
        let frame = draw_at(&ctx, &mut v, &[], egui::vec2(512., 256.));
        if i >= 15 {
            assert!(
                frame
                    .uploads()
                    .all(|(_, upload)| upload.image.resolution() != [160, 90]),
                "paused clip still moving"
            );
        }
    }
    draw(&ctx, &mut v, &[Key::Space]);
    observe(&mut v);
    assert!(!v.loader.sound);
    draw(&ctx, &mut v, &[Key::M]);
    assert!(v.loader.sound);
    draw(&ctx, &mut v, &[Key::ArrowRight]);
    assert_eq!(
        v.session.as_ref().unwrap().as_ref().unwrap().current(),
        std::path::Path::new("tests/images/red.png")
    );
    draw(&ctx, &mut v, &[Key::ArrowRight]);
    observe(&mut v);
    assert!(v.loader.sound);
    // The silent MOV cannot change the remembered preference for audible clips.
    draw(&ctx, &mut v, &[Key::M]);
    assert!(v.loader.sound);
    v.apply_tab_command(&ctx, crate::tabs::Command::New);
    assert!(!v.loader.sound);
    let start = Instant::now();
    while v.loader.draining() {
        assert!(
            start.elapsed().as_secs() < 5,
            "inactive video worker still running"
        );
        draw(&ctx, &mut v, &[]);
        std::thread::sleep(std::time::Duration::from_millis(8));
    }
    assert!(!v.loader.showing_image());
    v.apply_tab_command(&ctx, crate::tabs::Command::Previous);
    assert!(v.loader.sound);
    observe(&mut v);
    draw(&ctx, &mut v, &[Key::G]);
    assert!(!v.loader.showing_image());
    assert!(!viewer(&ctx, None).loader.sound);
}

#[cfg(any(target_os = "macos", feature = "video"))]
#[test]
fn video_mute_waits_for_an_audio_track() {
    if !crate::video::test_process(false) {
        return;
    }
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.session = Ok(Some(session::Session::single_file("loading.webm".into())));
    assert!(!v.loader.sound);
    draw(&ctx, &mut v, &[Key::M]);
    assert!(!v.loader.sound);
    v.apply_tab_command(&ctx, crate::tabs::Command::New);
    assert!(!v.loader.sound);
    v.apply_tab_command(&ctx, crate::tabs::Command::Previous);
    assert!(!v.loader.sound);
    assert!(!viewer(&ctx, None).loader.sound);
}

#[cfg(any(target_os = "macos", feature = "video"))]
#[test]
fn assigned_navigation_keys_take_priority_over_video_controls() {
    use pureviewer::shortcuts::{Action, Chord};
    if !crate::video::test_process(false) {
        return;
    }
    for key in [Key::M, Key::V, Key::J, Key::L] {
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx, None);
        v.session = OpenPaths::new(
            "loading.webm".into(),
            vec!["tests/images/red.png".into()],
            Depth::Shallow,
        )
        .open(&Default::default())
        .map(Some);
        v.shortcuts
            .edit(
                Action::NextImage,
                Some(0),
                Some(Chord::new(key, egui::Modifiers::NONE)),
            )
            .unwrap();
        draw(&ctx, &mut v, &[]);
        draw(&ctx, &mut v, &[key]);
        assert_eq!(gallery_session(&v).index(), 1);
        assert!(!v.loader.sound);
    }
}

#[test]
fn video_controls_require_an_unclaimed_press_and_release_on_mute() {
    let ctx = egui::Context::default();
    let bounds = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(512., 128.));
    let (mut sound, mut volume) = (false, 0);
    let mut clip = video::Clip::new("clip.webm".into(), "webm", sound, volume);
    let button = |x, pressed| Event::PointerButton {
        pos: egui::pos2(x, 96.),
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    let mute = 383.;
    let _ = ctx.test_ui(
        egui::RawInput {
            screen_rect: Some(bounds),
            events: vec![
                button(mute, true),
                button(mute, false),
                button(445., true),
                button(445., false),
            ],
            ..Default::default()
        },
        |_| {
            clip.overlay(&ctx, bounds, &mut sound, &mut volume, &Default::default());
        },
    );
    assert_eq!((sound, volume), (false, 0));
    clip.has_audio = true;
    let mut frame = |events, claimed: bool| {
        let _ = ctx.test_ui(
            egui::RawInput {
                screen_rect: Some(bounds),
                events,
                ..Default::default()
            },
            |_| {
                // A higher layer, such as the tab panel, takes its pointer events first.
                if claimed {
                    ctx.input_mut(|i| {
                        i.events
                            .retain(|e| !matches!(e, Event::PointerButton { .. }))
                    });
                }
                clip.overlay(&ctx, bounds, &mut sound, &mut volume, &Default::default());
            },
        );
        (sound, volume)
    };
    assert_eq!(
        frame(vec![button(4., true), button(mute, false)], false),
        (false, 0)
    );
    assert_eq!(
        frame(vec![button(445., true), button(445., false)], true),
        (false, 0)
    );
    frame(vec![button(402., true)], false);
    assert_eq!(
        frame(
            vec![
                button(402., false),
                Event::PointerMoved(egui::pos2(480., 96.))
            ],
            true
        ),
        (false, 0)
    );
    frame(vec![button(mute, true)], false);
    assert_eq!(frame(vec![button(mute, false)], true), (false, 0));
    assert_eq!(
        frame(vec![button(mute, true), button(mute, false)], false),
        (true, 65)
    );
    assert_eq!(
        frame(
            vec![
                button(mute, true),
                button(mute, false),
                button(mute, true),
                button(mute, false)
            ],
            false
        ),
        (true, 65)
    );
}

pub(crate) mod performance;

mod folders;
