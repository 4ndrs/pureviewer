use super::*;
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
    let mut input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(512., 256.),
        )),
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
    let _ = ctx.run(input, |ctx| viewer.draw(ctx, None));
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
    let mut v = viewer(&ctx, Some(store.clone()));
    draw(&ctx, &mut v, &[Key::G, Key::Plus]);
    drop(v);
    assert_eq!(store.read().unwrap().thumbnail_size, 320);
    let mut v = viewer(&ctx, Some(store.clone()));
    draw(&ctx, &mut v, &[Key::G, Key::Minus]);
    drop(v);
    assert_eq!(store.read().unwrap().thumbnail_size, 256);
    for (key, size) in [(Key::Minus, 128), (Key::Plus, 512)] {
        let mut v = viewer(&ctx, Some(store.clone()));
        draw(&ctx, &mut v, &[Key::G]);
        draw(&ctx, &mut v, &[key; 8]);
        drop(v);
        assert_eq!(store.read().unwrap().thumbnail_size, size);
    }
}

#[test]
fn gallery_only_uploads_visible_cells_and_releases_textures_on_exit() {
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
        let out = ctx.run(input, |ctx| v.draw(ctx, None));
        uploads.extend(
            out.textures_delta
                .set
                .into_iter()
                .filter(|(_, d)| d.image.size() == [2, 2])
                .map(|(id, _)| id),
        );
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert_eq!(uploads.len(), 1);
    let out = ctx.run(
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
        |ctx| v.draw(ctx, None),
    );
    assert!(out.textures_delta.free.contains(&uploads[0]));
}

fn gallery_sort(ctx: &egui::Context, v: &mut Viewer, row: usize) {
    let _ = ctx.run(
        egui::RawInput {
            events: vec![Event::PointerButton {
                pos: egui::pos2(100., 100.),
                button: egui::PointerButton::Secondary,
                pressed: true,
                modifiers: Default::default(),
            }],
            ..Default::default()
        },
        |ctx| v.draw(ctx, None),
    );
    assert!(v.menu.is_open());
    draw(ctx, v, &[Key::ArrowRight]);
    for _ in 0..row {
        draw(ctx, v, &[Key::ArrowDown]);
    }
    draw(ctx, v, &[Key::Enter]);
    assert!(!v.menu.is_open());
    assert!(v.gallery.visible);
    let deadline = Instant::now() + std::time::Duration::from_secs(3);
    while v
        .session
        .as_ref()
        .unwrap()
        .as_ref()
        .unwrap()
        .pending_since()
        .is_some()
    {
        assert!(Instant::now() < deadline);
        draw(ctx, v, &[]);
    }
}

#[test]
fn gallery_menu_preserves_duplicate_occurrences_across_shuffle_and_reshuffle() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    draw(&ctx, &mut v, &[Key::G, Key::ArrowDown, Key::ArrowRight]);
    let index = |v: &Viewer| v.session.as_ref().unwrap().as_ref().unwrap().index();
    assert_eq!(index(&v), 3);
    gallery_sort(&ctx, &mut v, 4);
    assert_eq!(index(&v), 0);
    draw(&ctx, &mut v, &[Key::ArrowRight]);
    gallery_sort(&ctx, &mut v, 4);
    assert_eq!(index(&v), 1);
    draw(&ctx, &mut v, &[Key::ArrowLeft]);
    gallery_sort(&ctx, &mut v, 5);
    assert_eq!(index(&v), 0);
    gallery_sort(&ctx, &mut v, 0);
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
    gallery_sort(&ctx, &mut directory, 4);
    drop(directory);
    assert_eq!(store.read().unwrap().directory_sort, Sort::Shuffle);
    let mut selection = viewer(&ctx, Some(store.clone()));
    selection.gallery.visible = true;
    gallery_sort(&ctx, &mut selection, 1);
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
    gallery_sort(&ctx, &mut stream, 1);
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
    gallery_sort(&ctx, &mut next, 0);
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
    send.write_all(b"first\0second\0first\0fourth\0").unwrap();
    wait_for(&mut v, 4);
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
    let _ = ctx.run(
        egui::RawInput {
            events,
            ..Default::default()
        },
        |ctx| v.draw(ctx, None),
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
        let _ = ctx.run(input, |ctx| v.draw(ctx, None));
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
    let _ = ctx.run(
        egui::RawInput {
            events,
            ..Default::default()
        },
        |ctx| v.draw(ctx, None),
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
        let out = ctx.run(input, |ctx| v.draw(ctx, None));
        out.textures_delta
            .set
            .into_iter()
            .map(|(_, d)| d.image.size())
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
    let out = ctx.run(
        input(vec![Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0., -48.),
            modifiers: Default::default(),
        }]),
        |ctx| v.draw(ctx, None),
    );
    let selection_top = |out: egui::FullOutput| {
        out.shapes
            .into_iter()
            .find_map(|s| match s.shape {
                egui::Shape::Rect(rect) if rect.stroke.width > 0. => Some(rect.rect.top()),
                _ => None,
            })
            .unwrap()
    };
    let top = selection_top(out);
    assert!(top < 0.);
    let _ = ctx.run(
        input(vec![Event::Key {
            key: Key::Enter,
            pressed: true,
            repeat: false,
            physical_key: None,
            modifiers: Default::default(),
        }]),
        |ctx| v.draw(ctx, None),
    );
    let events = vec![Event::Key {
        key: Key::G,
        pressed: true,
        repeat: false,
        physical_key: None,
        modifiers: Default::default(),
    }];
    let out = ctx.run(input(events), |ctx| v.draw(ctx, None));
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
        unit: egui::MouseWheelUnit::Page,
        delta: egui::vec2(0., -1.),
        modifiers: Default::default(),
    }];
    let deadline = Instant::now() + std::time::Duration::from_secs(3);
    loop {
        let out = ctx.run(
            egui::RawInput {
                events: std::mem::take(&mut events),
                ..Default::default()
            },
            |ctx| v.draw(ctx, None),
        );
        assert!(
            !out.textures_delta
                .set
                .iter()
                .any(|(_, delta)| delta.image.size() == [2, 2])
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
        unit: egui::MouseWheelUnit::Line,
        delta: egui::vec2(0., -1.),
        modifiers: egui::Modifiers::COMMAND,
    }];
    let _ = ctx.run(
        egui::RawInput {
            events,
            ..Default::default()
        },
        |ctx| v.draw(ctx, None),
    );
    drop(v);
    assert_eq!(store.read().unwrap().thumbnail_size, 192);
}

#[test]
fn gallery_moves_window_only_on_platform_modified_press_and_never_opens_on_release() {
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
    let blank = egui::pos2(10., 120.);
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
        let out = ctx.run(input, |ctx| v.draw(ctx, None));
        out.viewport_output[&egui::ViewportId::ROOT]
            .commands
            .contains(&ViewportCommand::StartDrag)
    };
    for pos in [tile, blank] {
        assert!(frame(&mut v, vec![button(pos, true, modifier)]));
        assert!(!frame(&mut v, vec![button(pos, false, Modifiers::NONE)]));
        assert!(v.gallery.visible);
        let end = pos + egui::vec2(20., 0.);
        assert!(!frame(&mut v, vec![button(pos, true, Modifiers::NONE)]));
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
        let out = ctx.run(Default::default(), |ctx| v.draw(ctx, None));
        if out
            .textures_delta
            .set
            .iter()
            .any(|(_, delta)| delta.image.size() == [2, 2])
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

fn gallery_page(ctx: &egui::Context, v: &mut Viewer, pages: f32) -> egui::FullOutput {
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(256., 256.),
        )),
        events: vec![Event::MouseWheel {
            unit: egui::MouseWheelUnit::Page,
            delta: egui::vec2(0., pages),
            modifiers: Default::default(),
        }],
        ..Default::default()
    };
    ctx.run(input, |ctx| v.draw(ctx, None))
}

fn wait_for_gallery_texture(ctx: &egui::Context, v: &mut Viewer, edge: usize) -> egui::TextureId {
    let deadline = Instant::now() + std::time::Duration::from_secs(3);
    loop {
        let out = gallery_page(ctx, v, 0.);
        if let Some((id, _)) = out
            .textures_delta
            .set
            .into_iter()
            .find(|(_, d)| d.image.size() == [edge; 2])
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
    let out = ctx.run(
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
        |ctx| v.draw(ctx, None),
    );
    for id in [first, second] {
        assert!(out.textures_delta.free.contains(&id));
    }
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
        let out = ctx.run(input, |ctx| v.draw(ctx, None));
        if out
            .textures_delta
            .set
            .iter()
            .any(|(_, delta)| delta.image.size() == [2, 2])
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
        let out = ctx.run(Default::default(), |ctx| v.draw(ctx, None));
        let marks = out
            .shapes
            .iter()
            .filter(|s| matches!(s.shape, egui::Shape::LineSegment { .. }))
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
