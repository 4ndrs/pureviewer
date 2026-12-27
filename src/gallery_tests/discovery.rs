use super::*;

#[test]
fn single_folder_defaults_to_gallery_but_file_and_selection_still_open_directly() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().to_owned();
    let file = folder.join("red.png");
    std::fs::copy("tests/images/red.png", &file).unwrap();
    for (first, rest, depth, explicit, gallery) in [
        (folder.clone(), vec![], Depth::Shallow, false, true),
        (folder.clone(), vec![], Depth::Recursive, false, true),
        (folder.clone(), vec![], Depth::Limited(1), false, true),
        (
            folder.clone(),
            vec![file.clone()],
            Depth::Limited(0),
            false,
            false,
        ),
        (
            folder.clone(),
            vec![file.clone()],
            Depth::Limited(2),
            true,
            true,
        ),
        (file.clone(), vec![], Depth::Shallow, false, false),
        (file.clone(), vec![], Depth::Shallow, true, true),
        (folder, vec![file.clone()], Depth::Shallow, false, false),
    ] {
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx, None);
        v.session = Ok(None);
        v.gallery.visible = explicit;
        v.startup = Some(OpenPaths::new(first, rest, depth));
        let deadline = Instant::now() + std::time::Duration::from_secs(3);
        loop {
            draw(&ctx, &mut v, &[]);
            if v.opening.started_at().is_none() {
                break;
            }
            assert!(Instant::now() < deadline);
        }
        assert_eq!(v.gallery.visible, gallery);
        assert_eq!(v.session.unwrap().unwrap().current(), file);
    }
}

#[test]
fn folder_gallery_requests_its_logical_size_once() {
    use egui::vec2;
    let landscape = vec2(1920., 1080.);
    let portrait = window::StartupMonitor {
        size: vec2(1080., 1920.),
        rotated: true,
    };
    let small = window::StartupMonitor {
        size: vec2(800., 600.),
        rotated: false,
    };
    let saved = Some([1017, 805]);
    for (depth, layout, hint, monitor, preferred, expected) in [
        (
            Depth::Shallow,
            Layout::Unknown,
            portrait,
            landscape,
            saved,
            Some(vec2(1017., 805.)),
        ),
        (
            Depth::Recursive,
            Layout::Unknown,
            small,
            small.size,
            saved,
            Some(vec2(760., 570.)),
        ),
        (
            Depth::Shallow,
            Layout::Unknown,
            small,
            egui::Vec2::ZERO,
            None,
            Some(vec2(640., 480.)),
        ),
        (
            Depth::Shallow,
            Layout::Unknown,
            portrait,
            landscape,
            None,
            Some(vec2(864., 1536.)),
        ),
        (
            Depth::Recursive,
            Layout::Unknown,
            portrait,
            vec2(1200., 900.),
            None,
            Some(vec2(960., 720.)),
        ),
        (
            Depth::Shallow,
            Layout::Tiled,
            portrait,
            landscape,
            saved,
            None,
        ),
    ] {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let store = pureviewer::preferences::Store::new(dir.path().join("preferences.toml"));
        if let Some(size) = preferred {
            store.try_set_gallery_window_size(size).unwrap();
        }
        let mut v = viewer(&ctx, Some(store.clone()));
        v.session = Ok(None);
        v.startup_monitor = Some(hint);
        // The native window position can become available after the first frame.
        draw_at(&ctx, &mut v, &[], egui::vec2(480., 280.));
        v.startup = Some(OpenPaths::new("tests/images".into(), vec![], depth));
        let deadline = Instant::now() + std::time::Duration::from_secs(3);
        let mut sizes = vec![];
        loop {
            let mut input = egui::RawInput::default();
            let root = input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap();
            root.monitor_size = Some(monitor);
            root.outer_rect = Some(egui::Rect::from_min_size(
                egui::pos2(100., 80.),
                vec2(480., 280.),
            ));
            input.screen_rect = Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                vec2(480., 280.),
            ));
            root.native_pixels_per_point = Some(2.);
            let output = ctx.test_ui(input, |ui| v.draw_with_window(ui, None, layout, None));
            for command in &output.viewport_output[&egui::ViewportId::ROOT].commands {
                if let egui::ViewportCommand::InnerSize(size) = command {
                    sizes.push(*size);
                }
            }
            if v.opening.started_at().is_none() {
                break;
            }
            assert!(Instant::now() < deadline);
        }
        assert_eq!(sizes, expected.as_slice());
        drop(v);
        assert_eq!(store.read().unwrap().gallery_window_size, preferred);
    }
}

#[test]
fn late_folder_detection_respects_moved_resized_and_managed_windows() {
    for (left, width, maximized, fullscreen) in [
        (240., 480., false, false),
        (0., 720., false, false),
        (0., 480., true, false),
        (0., 480., false, true),
    ] {
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx, None);
        v.session = Ok(None);
        let mut initial = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(480., 280.),
            )),
            ..Default::default()
        };
        initial
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .unwrap()
            .outer_rect = initial.screen_rect;
        ctx.test_ui(initial, |ui| v.draw(ui, None));
        // Deliver the folder after the first frame, independent of disk speed.
        v.startup = Some(OpenPaths::new(
            "tests/images".into(),
            vec![],
            Depth::Shallow,
        ));
        let deadline = Instant::now() + std::time::Duration::from_secs(3);
        loop {
            let mut input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, 280.),
                )),
                ..Default::default()
            };
            let root = input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap();
            root.outer_rect = Some(egui::Rect::from_min_size(
                egui::pos2(left, 0.),
                egui::vec2(width, 280.),
            ));
            root.maximized = Some(maximized);
            root.fullscreen = Some(fullscreen);
            let output = ctx.test_ui(input, |ui| v.draw(ui, None));
            assert!(
                !output.viewport_output[&egui::ViewportId::ROOT]
                    .commands
                    .iter()
                    .any(|cmd| matches!(
                        cmd,
                        egui::ViewportCommand::InnerSize(_)
                            | egui::ViewportCommand::OuterPosition(_)
                    ))
            );
            if v.gallery.visible {
                break;
            }
            assert!(Instant::now() < deadline);
        }
    }
}

fn gallery_frame(ctx: &egui::Context, v: &mut Viewer) -> crate::test_ui::TestOutput {
    gallery_frame_at(ctx, v, None)
}

fn gallery_frame_at(
    ctx: &egui::Context,
    v: &mut Viewer,
    time: Option<f64>,
) -> crate::test_ui::TestOutput {
    let input = egui::RawInput {
        time,
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::Vec2::splat(256.),
        )),
        ..Default::default()
    };
    ctx.test_ui(input, |ui| v.draw(ui, None))
}

fn discovery_label(frame: &egui::FullOutput) -> Option<&str> {
    frame.shapes.iter().find_map(|s| match &s.shape {
        egui::Shape::Text(t)
            if t.galley.text().starts_with("Loading… ")
                || t.galley.text() == "Waiting for folder…" =>
        {
            Some(t.galley.text())
        }
        _ => None,
    })
}

#[test]
fn recursive_gallery_shows_zero_before_first_result_and_stops_on_empty_or_unreadable_directory() {
    for unreadable in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("folder");
        std::fs::create_dir(&folder).unwrap();
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx, None);
        let resume = v.opening.pause_after_folder();
        v.session = Ok(None);
        v.startup = Some(OpenPaths::new(folder.clone(), vec![], Depth::Recursive));
        let deadline = Instant::now() + std::time::Duration::from_secs(3);
        loop {
            let frame = gallery_frame_at(&ctx, &mut v, Some(1.));
            if v.gallery.visible {
                assert_eq!(discovery_label(&frame), Some("Loading… 0 images"));
                break;
            }
            assert!(
                Instant::now() < deadline,
                "gallery did not open (unreadable={unreadable})"
            );
        }
        let frame = gallery_frame_at(&ctx, &mut v, Some(1.49));
        assert_eq!(discovery_label(&frame), Some("Loading… 0 images"));
        let frame = gallery_frame_at(&ctx, &mut v, Some(1.5));
        assert_eq!(discovery_label(&frame), Some("Waiting for folder…"));
        let reason = if unreadable {
            std::fs::remove_dir(folder).unwrap();
            "Could not read directory"
        } else {
            "No supported images in directory"
        };
        resume.send(()).unwrap();
        loop {
            let frame = gallery_frame(&ctx, &mut v);
            if v.opening.started_at().is_none() {
                assert_eq!(discovery_label(&frame), None);
                assert!(frame.shapes.iter().any(
                    |s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == reason)
                ));
                break;
            }
            assert!(
                Instant::now() < deadline,
                "discovery did not finish (unreadable={unreadable})"
            );
        }
    }
}

#[cfg(any(target_os = "macos", feature = "video"))]
#[test]
fn video_discovery_prompts_for_files_and_counts_them() {
    if !crate::video::test_process(false) {
        return;
    }
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.session = Ok(None);
    let frame = draw_at(&ctx, &mut v, &[], egui::vec2(512., 300.));
    assert!(frame.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t)
        if t.galley.text() == "Drop files or folders" && s.clip_rect.contains_rect(t.visual_bounding_rect()))));
    for (count, expected) in [
        (0, "Loading… 0 files"),
        (1, "Loading… 1 file"),
        (2, "Loading… 2 files"),
    ] {
        let frame = ctx.test_pass(Default::default(), |ctx| {
            v.gallery.waiting(ctx, count, None)
        });
        assert_eq!(discovery_label(&frame), Some(expected));
    }
}

#[cfg(any(target_os = "macos", feature = "video"))]
#[test]
fn video_discovery_reports_empty_folders_and_input_as_files() {
    if !crate::video::test_process(false) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let result =
        OpenPaths::new(dir.path().into(), vec![], Depth::Recursive).open(&Default::default());
    assert!(matches!(result, Err(error) if error.reason == "No supported files in directory"));

    let ctx = egui::Context::default();
    let (mut v, producer) = piped_gallery(&ctx, Sort::Shuffle);
    drop(producer);
    let deadline = Instant::now() + std::time::Duration::from_secs(3);
    while v.stdin.is_some() {
        gallery_frame(&ctx, &mut v);
        assert!(Instant::now() < deadline);
    }
    assert!(matches!(v.session, Err(error) if error.reason == "No files in standard input"));
}

#[test]
fn buffered_images_replace_the_folder_wait_even_before_shuffle_releases_the_grid() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    for (count, expected) in [(0, "Waiting for folder…"), (1, "Loading… 1 image")] {
        let frame = ctx.test_pass(
            egui::RawInput {
                time: Some(2.),
                ..Default::default()
            },
            |ctx| v.gallery.waiting(ctx, count, Some(1.)),
        );
        assert_eq!(discovery_label(&frame), Some(expected));
    }
}

fn piped_gallery(ctx: &egui::Context, sort: Sort) -> (Viewer, std::os::unix::net::UnixStream) {
    let (reader, producer) = std::os::unix::net::UnixStream::pair().unwrap();
    let mut v = viewer(ctx, None);
    v.gallery.visible = true;
    v.session = Ok(None);
    v.stdin = Some(
        path_stream::PathStream::start(ctx, 0, move || std::io::BufReader::new(reader))
            .sorted(sort),
    );
    (v, producer)
}

fn wait_for_label(ctx: &egui::Context, v: &mut Viewer, expected: &str) {
    let deadline = Instant::now() + std::time::Duration::from_secs(3);
    loop {
        let frame = gallery_frame(ctx, v);
        if discovery_label(&frame) == Some(expected) {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "expected {expected}, saw {:?}",
            discovery_label(&frame)
        );
    }
}

#[test]
fn a_click_queued_on_an_empty_gallery_cannot_open_an_image_at_completion() {
    use std::io::Write;
    let ctx = egui::Context::default();
    let (mut v, mut producer) = piped_gallery(&ctx, Sort::Shuffle);
    producer.write_all(b"one.png\0two.png\0").unwrap();
    wait_for_label(&ctx, &mut v, "Loading… 2 images");
    drop(producer);
    let deadline = Instant::now() + std::time::Duration::from_secs(3);
    while v.stdin.is_some() {
        let frame = click(&ctx, &mut v, 12.);
        if v.stdin.is_none() {
            assert!(
                !frame.viewport_output[&egui::ViewportId::ROOT]
                    .commands
                    .contains(&ViewportCommand::StartDrag)
            );
        }
        assert!(v.gallery.visible);
        assert!(Instant::now() < deadline);
    }
    click(&ctx, &mut v, 12.);
    assert!(!v.gallery.visible);
}

#[test]
fn discovery_preserves_the_full_selected_cell_and_keeps_progress_below_the_menu() {
    use std::io::Write;
    let ctx = egui::Context::default();
    let (mut v, mut producer) = piped_gallery(&ctx, Sort::Original);
    producer.write_all(b"one.png\0two.png\0").unwrap();
    wait_for_label(&ctx, &mut v, "Loading… 2 images");
    let before = outline(&gallery_frame(&ctx, &mut v));
    assert_eq!(before, ctx.content_rect());
    let _ = ctx.test_ui(
        egui::RawInput {
            events: vec![Event::PointerButton {
                pos: egui::pos2(45., 20.),
                button: egui::PointerButton::Secondary,
                pressed: true,
                modifiers: Default::default(),
            }],
            ..Default::default()
        },
        |ui| v.draw(ui, None),
    );
    let menu = gallery_frame(&ctx, &mut v);
    let order = |text| {
        menu.shapes
            .iter()
            .position(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == text))
            .unwrap()
    };
    assert!(order("Loading… 2 images") < order("Sort by"));
    drop(producer);
    let deadline = Instant::now() + std::time::Duration::from_secs(3);
    while v.stdin.is_some() {
        let frame = gallery_frame(&ctx, &mut v);
        assert_eq!(outline(&frame), before);
        assert!(Instant::now() < deadline);
    }
}

#[test]
fn progress_wraps_inside_a_narrow_empty_gallery() {
    let ctx = egui::Context::default();
    let (mut v, _producer) = piped_gallery(&ctx, Sort::Original);
    let window = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(96., 160.));
    let frame = ctx.test_ui(
        egui::RawInput {
            screen_rect: Some(window),
            ..Default::default()
        },
        |ui| v.draw(ui, None),
    );
    assert!(frame.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t)
        if t.galley.text() == "Loading… 0 images" && window.contains_rect(t.visual_bounding_rect()))));
}

#[test]
fn finishing_discovery_keeps_the_scrolled_row_under_the_pointer() {
    use std::io::Write;
    let ctx = egui::Context::default();
    let (mut v, mut producer) = piped_gallery(&ctx, Sort::Original);
    producer
        .write_all(b"one.png\0two.png\0three.png\0")
        .unwrap();
    wait_for_label(&ctx, &mut v, "Loading… 3 images");
    gallery_page(&ctx, &mut v, -1.);
    drop(producer);
    let deadline = Instant::now() + std::time::Duration::from_secs(3);
    while v.stdin.is_some() {
        gallery_frame(&ctx, &mut v);
        assert!(Instant::now() < deadline);
    }
    click(&ctx, &mut v, 100.);
    assert!(!v.gallery.visible);
    assert_eq!(
        v.session.unwrap().unwrap().current(),
        std::path::Path::new("two.png")
    );
}

#[test]
fn arriving_paths_preserve_gallery_scroll_and_the_open_image() {
    use std::io::Write;
    let ctx = egui::Context::default();
    let (mut v, mut producer) = piped_gallery(&ctx, Sort::Original);
    wait_for_label(&ctx, &mut v, "Loading… 0 images");
    let frame = gallery_frame_at(&ctx, &mut v, Some(10.));
    assert_eq!(discovery_label(&frame), Some("Loading… 0 images"));
    producer
        .write_all(b"one.png\0two.png\0three.png\0")
        .unwrap();
    wait_for_label(&ctx, &mut v, "Loading… 3 images");
    gallery_page(&ctx, &mut v, -1.);
    producer.write_all(b"four.png\0").unwrap();
    wait_for_label(&ctx, &mut v, "Loading… 4 images");
    click(&ctx, &mut v, 20.);
    assert!(!v.gallery.visible);
    assert_eq!(
        discovery_label(&gallery_frame(&ctx, &mut v)),
        Some("Loading… 4 images")
    );
    producer.write_all(b"five.png\0").unwrap();
    wait_for_label(&ctx, &mut v, "Loading… 5 images");
    drop(producer);
    let deadline = Instant::now() + std::time::Duration::from_secs(3);
    while v.stdin.is_some() {
        draw(&ctx, &mut v, &[]);
        assert!(Instant::now() < deadline);
    }
    assert!(!v.gallery.visible);
    assert_eq!(discovery_label(&gallery_frame(&ctx, &mut v)), None);
    let session = v.session.unwrap().unwrap();
    assert_eq!(session.len(), 5);
    assert_eq!(session.current(), std::path::Path::new("two.png"));
}

fn wait_for_cells(ctx: &egui::Context, v: &mut Viewer, count: usize) {
    let deadline = Instant::now() + std::time::Duration::from_secs(3);
    loop {
        gallery_frame(ctx, v);
        if matches!(&v.session, Ok(Some(s)) if s.len() == count) {
            break;
        }
        assert!(Instant::now() < deadline, "waiting for {count} cells");
        std::thread::yield_now();
    }
}

fn pause_sort_reads(v: &mut Viewer) -> std::sync::mpsc::Sender<()> {
    let (release, wait) = std::sync::mpsc::channel();
    let wait = std::sync::Mutex::new(wait);
    v.sort_workers = session::SortWorkers::new(move |path| {
        if path.ends_with("slow.png") {
            wait.lock()
                .unwrap()
                .recv_timeout(std::time::Duration::from_secs(8))
                .ok()?;
        }
        Some(std::time::UNIX_EPOCH)
    });
    release
}

fn live_date_gallery(
    ctx: &egui::Context,
) -> (
    Viewer,
    std::sync::mpsc::SyncSender<crate::watch::Change>,
    std::sync::mpsc::Sender<()>,
) {
    let mut v = viewer(ctx, None);
    v.gallery.visible = true;
    v.session = Ok(Some(session::Session::first_arrival(
        "first.png".into(),
        Sort::Newest,
    )));
    let send = v.opening.synthetic_arrivals();
    let release = pause_sort_reads(&mut v);
    gallery_frame_at(ctx, &mut v, Some(1.));
    (v, send, release)
}

#[test]
fn retry_warning_survives_another_folders_stalled_date_read_with_info_off() {
    for gallery in [false, true] {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let first = dir.path().join("first.png");
        std::fs::copy("tests/images/red.png", &first).unwrap();
        let roots: session::Roots = std::sync::Arc::new(
            [(0, dir.path().to_owned()), (1, dir.path().join("missing"))].into(),
        );
        let mut v = viewer(&ctx, None);
        v.gallery.visible = gallery;
        v.session = Ok(session::Session::from_empty(
            first,
            Sort::Newest,
            roots.clone(),
        ));
        let arrivals = v.opening.silent_folders(roots, None);
        let release = pause_sort_reads(&mut v);
        draw(&ctx, &mut v, &[Key::F5]);
        let deadline = Instant::now() + std::time::Duration::from_secs(3);
        while v.opening.refreshing() {
            draw(&ctx, &mut v, &[]);
            assert!(Instant::now() < deadline);
        }
        let warning = "Folder unavailable. Refresh to retry.";
        assert!(shows_position(&gallery_frame(&ctx, &mut v), warning));
        arrivals.send(dir.path().join("slow.png").into()).unwrap();
        gallery_frame_at(&ctx, &mut v, Some(2.));
        let frame = gallery_frame_at(&ctx, &mut v, Some(3.));
        let bounds = |label| {
            frame.shapes.iter().find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == label => Some(t.visual_bounding_rect()),
                _ => None,
            })
        };
        let retry = bounds(warning).expect("a stalled sort hid Refresh to retry");
        if gallery {
            assert!(!retry.intersects(bounds("Sorting… 1 / 2").unwrap()));
        }
        release.send(()).unwrap();
    }
}

#[test]
fn fast_arrivals_skip_sort_progress_and_leave_no_repaint_timer() {
    use std::time::Duration;
    let ctx = egui::Context::default();
    let (mut v, send, release) = live_date_gallery(&ctx);
    send.send("slow.png".into()).unwrap();
    let first = gallery_frame_at(&ctx, &mut v, Some(2.));
    assert!(!shows_position(&first, "Sorting… 1 / 2"));
    release.send(()).unwrap();
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let frame = gallery_frame_at(&ctx, &mut v, Some(2.050));
        assert!(!shows_position(&frame, "Sorting… 1 / 2"));
        if gallery_session(&v).len() == 2
            && frame.viewport_output[&egui::ViewportId::ROOT].repaint_delay == Duration::MAX
        {
            break;
        }
        assert!(Instant::now() < deadline, "gallery did not become idle");
        std::thread::yield_now();
    }
}

#[test]
fn opening_a_thumbnail_keeps_the_live_sort_delay() {
    let ctx = egui::Context::default();
    let (mut v, send, release) = live_date_gallery(&ctx);
    v.show_file_info = true;
    send.send("slow.png".into()).unwrap();
    gallery_frame_at(&ctx, &mut v, Some(2.));
    click(&ctx, &mut v, 100.);
    assert!(!v.gallery.visible);
    let frame = gallery_frame_at(&ctx, &mut v, Some(2.149));
    assert!(shows_position(&frame, "1 of 1"));
    assert!(!shows_position(&frame, "Sorting… 1 / 2"));
    let frame = gallery_frame_at(&ctx, &mut v, Some(2.150));
    assert!(shows_position(&frame, "Sorting… 1 / 2"));
    release.send(()).unwrap();
}

#[test]
fn live_arrivals_keep_the_position_until_the_first_wait_reaches_150_ms() {
    let ctx = egui::Context::default();
    let (mut v, send, release) = live_date_gallery(&ctx);
    v.show_file_info = true;
    send.send("slow.png".into()).unwrap();
    let frame = gallery_frame_at(&ctx, &mut v, Some(2.));
    assert!(shows_position(&frame, "1 of 1"));
    assert!(!shows_position(&frame, "Sorting… 1 / 2"));
    send.send("another.png".into()).unwrap();
    let frame = gallery_frame_at(&ctx, &mut v, Some(2.149));
    assert!(shows_position(&frame, "1 of 1"));
    assert!(!shows_position(&frame, "Sorting… 1 / 3"));
    let frame = gallery_frame_at(&ctx, &mut v, Some(2.150));
    assert!(shows_position(&frame, "Sorting… 1 / 3"));
    assert!(!shows_position(&frame, "1 of 1"));
    release.send(()).unwrap();
    wait_for_cells(&ctx, &mut v, 3);
    assert!(shows_position(&gallery_frame(&ctx, &mut v), "1 of 3"));
}

#[test]
fn after_eof_the_gallery_shows_applied_sort_progress_then_restores_the_position() {
    use std::io::Write;
    let ctx = egui::Context::default();
    let (mut v, mut producer) = piped_gallery(&ctx, Sort::Newest);
    let release = pause_sort_reads(&mut v);
    v.show_file_info = true;
    producer
        .write_all(b"first.png\0slow.png\0slow.png\0")
        .unwrap();
    wait_for_label(&ctx, &mut v, "Loading… 3 images");
    drop(producer);
    let deadline = Instant::now() + std::time::Duration::from_secs(3);
    while v.stdin.is_some() {
        gallery_frame(&ctx, &mut v);
        assert!(Instant::now() < deadline);
    }
    let frame = gallery_frame(&ctx, &mut v);
    assert_eq!(discovery_label(&frame), None);
    assert!(shows_position(&frame, "Sorting… 1 / 3"));
    assert!(!shows_position(&frame, "1 of 1"));
    click(&ctx, &mut v, 100.);
    assert!(!v.gallery.visible);
    let image = gallery_frame(&ctx, &mut v);
    assert!(shows_position(&image, "Sorting… 1 / 3"));
    assert!(!shows_position(&image, "1 of 1"));
    release.send(()).unwrap();
    wait_for_cells(&ctx, &mut v, 2);
    let frame = gallery_frame(&ctx, &mut v);
    assert!(shows_position(&frame, "Sorting… 2 / 3"));
    assert!(!shows_position(&frame, "1 of 2"));
    release.send(()).unwrap();
    wait_for_cells(&ctx, &mut v, 3);
    let frame = gallery_frame(&ctx, &mut v);
    assert!(shows_position(&frame, "1 of 3"));
    assert!(!frame.shapes.iter().any(
        |s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text().starts_with("Sorting…"))
    ));
}

#[test]
fn gallery_groups_thousands_in_both_stages_and_counts_repeated_paths() {
    use std::io::Write;
    let ctx = egui::Context::default();
    let (mut v, mut producer) = piped_gallery(&ctx, Sort::Oldest);
    let release = pause_sort_reads(&mut v);
    v.show_file_info = true;
    producer.write_all(&b"repeat.png\0".repeat(1024)).unwrap();
    wait_for_cells(&ctx, &mut v, 1024);
    let frame = gallery_frame(&ctx, &mut v);
    assert_eq!(discovery_label(&frame), Some("Loading… 1,024 images"));
    producer.write_all(b"slow.png\0").unwrap();
    producer.write_all(&b"repeat.png\0".repeat(1023)).unwrap();
    wait_for_label(&ctx, &mut v, "Loading… 2,048 images");
    drop(producer);
    let deadline = Instant::now() + std::time::Duration::from_secs(3);
    while v.stdin.is_some() {
        gallery_frame(&ctx, &mut v);
        assert!(Instant::now() < deadline);
    }
    assert!(shows_position(
        &gallery_frame(&ctx, &mut v),
        "Sorting… 1,024 / 2,048"
    ));
    release.send(()).unwrap();
    wait_for_cells(&ctx, &mut v, 2048);
    assert!(shows_position(&gallery_frame(&ctx, &mut v), "1 of 2,048"));
    let frame = draw_at(&ctx, &mut v, &[Key::End], egui::Vec2::splat(256.));
    assert!(shows_position(&frame, "2,048 of 2,048"));
}

#[test]
fn sorted_gallery_follows_the_first_tile_before_eof_until_navigation_and_resumes_on_home() {
    use std::io::Write;
    let ctx = egui::Context::default();
    let (mut v, mut producer) = piped_gallery(&ctx, Sort::Name);
    let mut send = |v: &mut Viewer, name: &str, count| {
        write!(producer, "{name}.png\0").unwrap();
        wait_for_cells(&ctx, v, count);
        assert!(v.gallery.visible);
    };
    send(&mut v, "z", 1);
    assert_eq!(gallery_session(&v).current(), std::path::Path::new("z.png"));
    send(&mut v, "y", 2);
    assert_eq!(gallery_session(&v).current(), std::path::Path::new("y.png"));
    draw_at(&ctx, &mut v, &[Key::End], egui::Vec2::splat(256.));
    send(&mut v, "x", 3);
    assert_eq!(gallery_session(&v).current(), std::path::Path::new("z.png"));
    draw_at(&ctx, &mut v, &[Key::Home], egui::Vec2::splat(256.));
    send(&mut v, "a", 4);
    assert_eq!(gallery_session(&v).current(), std::path::Path::new("a.png"));
}

#[test]
fn sorted_batches_keep_a_partially_scrolled_duplicate_and_the_open_image() {
    use std::io::Write;
    let ctx = egui::Context::default();
    let (mut v, mut producer) = piped_gallery(&ctx, Sort::Name);
    producer.write_all(b"z.png\0y.png\0y.png\0x.png\0").unwrap();
    wait_for_cells(&ctx, &mut v, 4);
    let selection = gallery_session(&v).current_occurrence();
    let second = gallery_session(&v).occurrence(2);
    gallery_page(&ctx, &mut v, -2.25);
    producer.write_all(b"a.png\0b.png\0").unwrap();
    wait_for_cells(&ctx, &mut v, 6);
    assert_eq!(gallery_session(&v).current_occurrence(), selection);
    // The top quarter of the second y.png should still be above the viewport.
    click(&ctx, &mut v, 180.);
    assert!(!v.gallery.visible);
    assert_eq!(gallery_session(&v).current_occurrence(), second);
    producer.write_all(b"c.png\0").unwrap();
    wait_for_cells(&ctx, &mut v, 7);
    assert_eq!(gallery_session(&v).current_occurrence(), second);
    draw_at(&ctx, &mut v, &[Key::G], egui::Vec2::splat(256.));
    producer.write_all(b"d.png\0").unwrap();
    wait_for_cells(&ctx, &mut v, 8);
    assert_eq!(gallery_session(&v).current_occurrence(), second);
}

#[test]
fn inserted_cells_keep_the_thumbnail_with_its_occurrence() {
    use std::io::Write;
    let ctx = egui::Context::default();
    let (mut v, mut producer) = piped_gallery(&ctx, Sort::Name);
    let dir = tempfile::tempdir().unwrap();
    let z = dir.path().join("z.png");
    image::RgbImage::new(64, 64).save(&z).unwrap();
    write!(producer, "{}\0", z.display()).unwrap();
    wait_for_cells(&ctx, &mut v, 1);
    let original = wait_for_gallery_texture(&ctx, &mut v, 64);
    let displays = |frame: &egui::FullOutput| {
        frame
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Mesh(mesh) if mesh.texture_id == original))
    };
    producer.write_all(b"a.png\0").unwrap();
    wait_for_cells(&ctx, &mut v, 2);
    assert!(!displays(&gallery_frame(&ctx, &mut v)));
    let frame = draw_at(&ctx, &mut v, &[Key::End], egui::Vec2::splat(256.));
    assert!(displays(&frame));
    producer.write_all(b"b.png\0").unwrap();
    wait_for_cells(&ctx, &mut v, 3);
    assert!(displays(&gallery_frame(&ctx, &mut v)));
}

#[test]
fn replacing_a_paused_gallery_with_a_file_clears_the_count() {
    use std::io::Write;
    let ctx = egui::Context::default();
    let (mut v, mut producer) = piped_gallery(&ctx, Sort::Original);
    v.show_file_info = true;
    producer.write_all(b"first.png\0").unwrap();
    wait_for_label(&ctx, &mut v, "Loading… 1 image");
    let file = PathBuf::from("tests/images/red.png");
    let frame = ctx.test_ui(
        egui::RawInput {
            dropped_files: vec![crate::session::dropped(file.clone())],
            ..Default::default()
        },
        |ui| v.draw(ui, None),
    );
    assert_eq!(discovery_label(&frame), None);
    let _ = producer.write_all(b"late.png\0");
    let deadline = Instant::now() + std::time::Duration::from_secs(3);
    while v.opening.started_at().is_some() {
        draw(&ctx, &mut v, &[]);
        assert!(Instant::now() < deadline);
    }
    assert!(!v.gallery.visible);
    draw(&ctx, &mut v, &[Key::G]);
    assert!(shows_position(&gallery_frame(&ctx, &mut v), "1 of 1"));
    let session = v.session.unwrap().unwrap();
    assert_eq!(session.current(), file);
    assert_eq!(session.len(), 1);
}

#[test]
fn the_gallery_keeps_the_pending_sort_cue_beside_the_discovery_count() {
    use std::io::Write;
    let ctx = egui::Context::default();
    let (mut v, mut producer) = piped_gallery(&ctx, Sort::Original);
    producer.write_all(b"a.png\0c.png\0b.png\0").unwrap();
    wait_for_label(&ctx, &mut v, "Loading… 3 images");
    gallery_page(&ctx, &mut v, -1.);
    for (sort, cue) in [(Sort::Name, "Sorting…"), (Sort::Shuffle, "Shuffling…")] {
        v.session
            .as_mut()
            .unwrap()
            .as_mut()
            .unwrap()
            .request_sort(sort);
        std::thread::sleep(std::time::Duration::from_millis(160));
        let frame = gallery_frame(&ctx, &mut v);
        assert!(
            frame
                .shapes
                .iter()
                .any(|s| matches!(&s.shape, egui::Shape::Text(t)
            if t.galley.text().contains(cue) && t.galley.text().contains("3 images")))
        );
    }
    v.session
        .as_mut()
        .unwrap()
        .as_mut()
        .unwrap()
        .request_sort(Sort::Original);
    wait_for_label(&ctx, &mut v, "Loading… 3 images");
    click(&ctx, &mut v, 100.);
    assert_eq!(
        v.session.unwrap().unwrap().current(),
        std::path::Path::new("c.png")
    );
}

fn gallery_events(ctx: &egui::Context, v: &mut Viewer, events: Vec<Event>) {
    ctx.test_ui(
        egui::RawInput {
            events,
            ..Default::default()
        },
        |ui| v.draw(ui, None),
    );
}

#[test]
fn home_after_a_menu_choice_follows_the_new_first_tile_and_later_arrivals() {
    use std::io::Write;
    for home in [true, false] {
        let ctx = egui::Context::default();
        let (mut v, mut producer) = piped_gallery(&ctx, Sort::Original);
        producer.write_all(b"z.png\0b.png\0").unwrap();
        wait_for_cells(&ctx, &mut v, 2);
        open_sort_submenu(&ctx, &mut v);
        draw(&ctx, &mut v, &[Key::ArrowDown]);
        draw(&ctx, &mut v, &[Key::Enter]);
        assert_eq!(gallery_session(&v).sort(), Sort::Name);
        assert!(gallery_session(&v).pending_since().is_some());
        if home {
            draw(&ctx, &mut v, &[Key::Home]);
        }
        let deadline = Instant::now() + std::time::Duration::from_secs(3);
        while gallery_session(&v).pending_since().is_some() {
            gallery_frame(&ctx, &mut v);
            assert!(Instant::now() < deadline);
        }
        assert_eq!(
            gallery_session(&v).current(),
            std::path::Path::new(if home { "b.png" } else { "z.png" })
        );
        producer.write_all(b"a.png\0").unwrap();
        wait_for_cells(&ctx, &mut v, 3);
        assert_eq!(
            gallery_session(&v).current(),
            std::path::Path::new(if home { "a.png" } else { "z.png" })
        );
    }
}

#[test]
fn sort_chosen_in_image_view_keeps_the_open_occurrence_when_returning_to_the_gallery() {
    use std::io::Write;
    let ctx = egui::Context::default();
    let (mut v, mut producer) = piped_gallery(&ctx, Sort::Original);
    v.gallery.visible = false;
    producer
        .write_all(b"tests/images/red.png\0b.png\0")
        .unwrap();
    let deadline = Instant::now() + std::time::Duration::from_secs(3);
    while !v.loader.showing_image() {
        draw(&ctx, &mut v, &[]);
        assert!(Instant::now() < deadline);
    }
    let current = gallery_session(&v).current_occurrence();
    gallery_events(
        &ctx,
        &mut v,
        vec![Event::PointerButton {
            pos: egui::pos2(45., 45.),
            button: egui::PointerButton::Secondary,
            pressed: true,
            modifiers: Default::default(),
        }],
    );
    // Image view has eight actions before Sort by.
    for key in
        [Key::ArrowDown; 8]
            .into_iter()
            .chain([Key::ArrowRight, Key::ArrowDown, Key::Enter, Key::G])
    {
        draw(&ctx, &mut v, &[key]);
    }
    assert_eq!(gallery_session(&v).sort(), Sort::Name);
    assert!(v.gallery.visible);
    producer.write_all(b"a.png\0").unwrap();
    wait_for_cells(&ctx, &mut v, 3);
    assert_eq!(gallery_session(&v).index(), 2);
    assert_eq!(gallery_session(&v).current_occurrence(), current);
}

fn pending_restore(ctx: &egui::Context) -> Viewer {
    use std::io::Write;
    let (mut v, mut producer) = piped_gallery(ctx, Sort::Name);
    producer.write_all(b"z.png\0b.png\0a.png\0").unwrap();
    wait_for_cells(ctx, &mut v, 3);
    open_sort_submenu(ctx, &mut v);
    draw_at(ctx, &mut v, &[Key::Enter], egui::Vec2::splat(256.));
    assert_eq!(gallery_session(&v).sort(), Sort::Original);
    assert!(gallery_session(&v).pending_since().is_some());
    v
}

#[test]
fn navigation_uses_the_displayed_order_when_a_resort_is_ready() {
    let ctx = egui::Context::default();
    let mut v = pending_restore(&ctx);
    draw_at(&ctx, &mut v, &[Key::ArrowDown], egui::Vec2::splat(256.));
    gallery_frame(&ctx, &mut v);
    let session = v.session.unwrap().unwrap();
    assert_eq!(session.current(), std::path::Path::new("b.png"));
    assert_eq!(session.image(0), std::path::Path::new("z.png"));
}

#[test]
fn pending_restore_waits_for_a_cell_press_scrollbar_drag_or_menu_to_end() {
    use egui::PointerButton::{Primary, Secondary};
    for (button, x) in [(Primary, 45.), (Primary, 254.), (Secondary, 45.)] {
        let ctx = egui::Context::default();
        let mut v = pending_restore(&ctx);
        let pointer = |v: &mut Viewer, pressed| {
            let input = egui::RawInput {
                events: vec![Event::PointerButton {
                    pos: egui::pos2(x, 45.),
                    button,
                    pressed,
                    modifiers: Default::default(),
                }],
                ..Default::default()
            };
            ctx.test_ui(input, |ui| v.draw(ui, None));
        };
        pointer(&mut v, true);
        gallery_frame(&ctx, &mut v);
        assert_eq!(gallery_session(&v).image(0), std::path::Path::new("a.png"));
        pointer(&mut v, false);
        if button == Secondary {
            assert!(v.menu.is_open());
            draw_at(&ctx, &mut v, &[Key::Escape], egui::Vec2::splat(256.));
        }
        gallery_frame(&ctx, &mut v);
        assert_eq!(gallery_session(&v).image(0), std::path::Path::new("z.png"));
        assert_eq!(v.gallery.visible, button == Secondary || x > 250.);
        assert_eq!(
            v.session.unwrap().unwrap().current(),
            std::path::Path::new("a.png")
        );
    }
}

#[test]
fn moved_press_without_a_native_drag_holds_order_until_release_or_cancellation() {
    let pos = egui::pos2(45., 45.);
    for modifiers in [egui::Modifiers::NONE, egui::Modifiers::SHIFT] {
        let pointer = |pressed| Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers,
        };
        for end in [
            pointer(false),
            Event::PointerGone,
            Event::WindowFocused(false),
        ] {
            let ctx = egui::Context::default();
            let mut v = pending_restore(&ctx);
            gallery_events(
                &ctx,
                &mut v,
                vec![pointer(true), Event::PointerMoved(egui::pos2(100., 45.))],
            );
            gallery_frame(&ctx, &mut v);
            assert_eq!(gallery_session(&v).image(0), std::path::Path::new("a.png"));
            gallery_events(&ctx, &mut v, vec![end]);
            gallery_frame(&ctx, &mut v);
            assert!(v.gallery.visible);
            assert_eq!(gallery_session(&v).image(0), std::path::Path::new("z.png"));
            assert_eq!(
                v.gallery.drag.offered.len(),
                usize::from(modifiers.is_none())
            );
        }
    }
}

#[test]
fn wheel_cancels_the_click_but_holds_the_order_until_mouse_up() {
    for same_frame in [true, false] {
        let ctx = egui::Context::default();
        let mut v = pending_restore(&ctx);
        let button = |pressed| Event::PointerButton {
            pos: egui::pos2(45., 45.),
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        let wheel = Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            source: egui::MouseWheelSource::Unknown,
            phase: egui::TouchPhase::Move,
            delta: egui::vec2(0., -10.),
            modifiers: Default::default(),
        };
        if same_frame {
            gallery_events(&ctx, &mut v, vec![button(true), wheel]);
        } else {
            gallery_events(&ctx, &mut v, vec![button(true)]);
            gallery_events(&ctx, &mut v, vec![wheel]);
        }
        gallery_frame(&ctx, &mut v);
        assert_eq!(gallery_session(&v).image(0), std::path::Path::new("a.png"));
        gallery_events(&ctx, &mut v, vec![button(false)]);
        gallery_frame(&ctx, &mut v);
        assert!(v.gallery.visible);
        assert!(v.gallery.drag.offered.is_empty());
        assert_eq!(gallery_session(&v).image(0), std::path::Path::new("z.png"));
    }
}

#[test]
fn restoring_original_keeps_the_scrolled_occurrence_at_its_new_rank() {
    use std::io::Write;
    let ctx = egui::Context::default();
    let (mut v, mut producer) = piped_gallery(&ctx, Sort::Name);
    producer.write_all(b"a.png\0c.png\0b.png\0").unwrap();
    drop(producer);
    let deadline = Instant::now() + std::time::Duration::from_secs(3);
    while v.stdin.is_some() {
        gallery_frame(&ctx, &mut v);
        assert!(Instant::now() < deadline);
    }
    wait_for_cells(&ctx, &mut v, 3);
    gallery_page(&ctx, &mut v, -1.);
    v.session
        .as_mut()
        .unwrap()
        .as_mut()
        .unwrap()
        .request_sort(Sort::Original);
    let _ = ctx.test_ui(Default::default(), |ui| v.draw(ui, None));
    click(&ctx, &mut v, 100.);
    assert_eq!(
        v.session.unwrap().unwrap().current(),
        std::path::Path::new("b.png")
    );
}

fn shows_position(frame: &egui::FullOutput, expected: &str) -> bool {
    frame
        .shapes
        .iter()
        .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == expected))
}

#[test]
fn gallery_position_groups_both_counts_and_fits_a_narrow_window() {
    let ctx = egui::Context::default();
    let window = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(96., 160.));
    let mut gallery = viewer(&ctx, None).gallery;
    for (index, total, expected) in [
        (998, 999, "999 of 999"),
        (999, 1_000, "1,000 of 1,000"),
        (1_233, 1_000_000, "1,234 of 1,000,000"),
        (999_999, 1_000_000, "1,000,000 of 1,000,000"),
    ] {
        let frame = ctx.test_ui(
            egui::RawInput {
                screen_rect: Some(window),
                ..Default::default()
            },
            |ui| gallery.position(ui.ctx(), index, total),
        );
        assert!(
            frame
                .shapes
                .iter()
                .any(|s| matches!(&s.shape, egui::Shape::Text(t)
            if t.galley.text() == expected && window.contains_rect(t.visual_bounding_rect()))),
            "expected visible {expected}"
        );
    }
}

#[test]
fn gallery_position_tracks_the_highlighted_occurrence() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    let frame = draw_at(&ctx, &mut v, &[Key::G], egui::vec2(512., 256.));
    assert!(!shows_position(&frame, "1 of 4"));
    let frame = draw_at(&ctx, &mut v, &[Key::I], egui::vec2(512., 256.));
    assert!(shows_position(&frame, "1 of 4"));
    let frame = draw_at(
        &ctx,
        &mut v,
        &[Key::ArrowDown, Key::ArrowRight],
        egui::vec2(512., 256.),
    );
    assert!(shows_position(&frame, "4 of 4"));
    gallery_sort(&ctx, &mut v, Sort::Shuffle); // Shuffle puts the highlighted occurrence first.
    assert!(shows_position(&gallery_frame(&ctx, &mut v), "1 of 4"));
    let frame = draw_at(&ctx, &mut v, &[Key::I], egui::vec2(512., 256.));
    assert!(!shows_position(&frame, "1 of 4"));
}

#[test]
fn gallery_position_ignores_shortcuts_during_discovery_and_allows_clicks_through() {
    use std::io::Write;
    let ctx = egui::Context::default();
    let (mut v, mut producer) = piped_gallery(&ctx, Sort::Original);
    v.show_file_info = true;
    producer.write_all(b"one.png\0two.png\0").unwrap();
    wait_for_label(&ctx, &mut v, "Loading… 2 images");
    let mut frame = draw_at(&ctx, &mut v, &[Key::I], egui::Vec2::splat(256.));
    assert_eq!(discovery_label(&frame), Some("Loading… 2 images"));
    assert!(!shows_position(&frame, "1 of 2"));
    drop(producer);
    let deadline = Instant::now() + std::time::Duration::from_secs(3);
    while v.stdin.is_some() {
        frame = draw_at(&ctx, &mut v, &[Key::I], egui::Vec2::splat(256.));
        assert!(Instant::now() < deadline);
    }
    assert_eq!(discovery_label(&frame), None);
    assert!(shows_position(&frame, "1 of 2"));
    click(&ctx, &mut v, 20.);
    assert!(!v.gallery.visible);
}

#[test]
fn gallery_and_image_view_share_saved_file_info() {
    let dir = tempfile::tempdir().unwrap();
    let store = pureviewer::preferences::Store::new(dir.path().join("preferences.toml"));
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(store.clone()));
    v.session = Ok(Some(session::Session::single_file(
        "tests/images/red.png".into(),
    )));
    draw(&ctx, &mut v, &[Key::G]);
    assert!(!shows_position(&gallery_frame(&ctx, &mut v), "1 of 1"));
    draw(&ctx, &mut v, &[Key::I]);
    assert!(store.read().unwrap().show_file_info);

    let open_with_info =
        |v: &mut Viewer| {
            draw(&ctx, v, &[Key::Enter]);
            let deadline = Instant::now() + std::time::Duration::from_secs(3);
            loop {
                let frame = draw_at(&ctx, v, &[], egui::vec2(2048., 768.));
                if frame.shapes.iter().any(
                    |s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text().contains('×')),
                ) {
                    return;
                }
                assert!(Instant::now() < deadline, "missing File Info dimensions");
            }
        };
    open_with_info(&mut v);
    draw(&ctx, &mut v, &[Key::Escape]);
    assert!(shows_position(&gallery_frame(&ctx, &mut v), "1 of 1"));

    open_with_info(&mut v);
    draw(&ctx, &mut v, &[Key::I]);
    draw(&ctx, &mut v, &[Key::G]);
    assert!(!shows_position(&gallery_frame(&ctx, &mut v), "1 of 1"));
    assert!(!store.read().unwrap().show_file_info);
    draw(&ctx, &mut v, &[Key::I]);
    assert!(shows_position(&gallery_frame(&ctx, &mut v), "1 of 1"));
    open_sort_submenu(&ctx, &mut v);
    draw(&ctx, &mut v, &[Key::I]);
    assert!(store.read().unwrap().show_file_info);
    let ctx = egui::Context::default();
    let mut reopened = viewer(&ctx, Some(store.clone()));
    draw(&ctx, &mut reopened, &[Key::G]);
    assert!(shows_position(
        &gallery_frame(&ctx, &mut reopened),
        "1 of 4"
    ));
    draw(&ctx, &mut reopened, &[Key::I]);
    assert!(!store.read().unwrap().show_file_info);
}

#[test]
fn populated_gallery_sort_cues_replace_position_until_cancelled() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.show_file_info = true;
    v.session = Ok(Some(session::Session::synthetic_paths(
        (0..2048).map(|i| PathBuf::from(format!("photo{i}.png"))),
    )));
    let size = egui::vec2(128., 160.);
    let initial = draw_at(&ctx, &mut v, &[Key::G], size);
    let origin = initial
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == "1 of 2,048" => Some(t.pos),
            _ => None,
        })
        .unwrap();
    for (sort, cue) in [
        (Sort::Name, "Sorting names… 0 / 2,048"),
        (Sort::Folder, "Sorting names… 0 / 2,048"),
        (Sort::Shuffle, "Shuffling… 2,048 images"),
    ] {
        v.session
            .as_mut()
            .unwrap()
            .as_mut()
            .unwrap()
            .request_sort(sort);
        std::thread::sleep(std::time::Duration::from_millis(160));
        // Render while the request is queued so a fast worker cannot race
        // the first sample.
        let frame = ctx.test_ui(Default::default(), |ui| {
            v.gallery.status(
                ui.ctx(),
                v.session.as_mut().unwrap().as_mut().unwrap(),
                true,
                &v.opening,
            );
        });
        let labels: Vec<_> = frame
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some((t.galley.text(), t.pos)),
                _ => None,
            })
            .collect();
        assert_eq!(labels, [(cue, origin)]);
    }
    v.session
        .as_mut()
        .unwrap()
        .as_mut()
        .unwrap()
        .request_sort(Sort::Original);
    assert!(shows_position(
        &draw_at(&ctx, &mut v, &[], size),
        "1 of 2,048"
    ));
}

#[test]
fn gallery_resize_is_remembered_in_points_and_image_resizes_leave_it_alone() {
    let dir = tempfile::tempdir().unwrap();
    let store = pureviewer::preferences::Store::new(dir.path().join("preferences.toml"));
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(store.clone()));
    draw(&ctx, &mut v, &[Key::G]);
    for (time, width) in [(0.1, 960.), (1., 960.), (2., 880.), (2.1, 917.), (3., 917.)] {
        let input = window_input(time, width);
        ctx.test_ui(input, |ui| {
            v.draw_with_window(ui, None, Layout::Unknown, None)
        });
    }
    draw_at(&ctx, &mut v, &[Key::G], egui::vec2(917., 570.));
    for (time, width) in [(4., 917.), (5., 480.), (6., 480.)] {
        ctx.test_ui(window_input(time, width), |ui| {
            v.draw_with_window(ui, None, Layout::Unknown, None)
        });
    }
    drop(v);
    assert_eq!(store.read().unwrap().gallery_window_size, Some([917, 570]));
}

fn window_input(time: f64, width: f32) -> egui::RawInput {
    let mut input = egui::RawInput {
        time: Some(time),
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(width, 570.),
        )),
        ..Default::default()
    };
    let viewport = input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap();
    viewport.native_pixels_per_point = Some(2.);
    viewport.monitor_size = Some(egui::vec2(1280., 800.));
    viewport.focused = Some(true);
    input
}

#[test]
fn startup_display_changes_and_managed_resizes_keep_the_preferred_size() {
    let dir = tempfile::tempdir().unwrap();
    let store = pureviewer::preferences::Store::new(dir.path().join("preferences.toml"));
    store.try_set_gallery_window_size([1400, 980]).unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(store.clone()));
    v.gallery.visible = true;
    v.requested_size = true;
    for (time, width) in [
        (0., 480.),
        // The first compositor response can arrive late on a busy system.
        (0.5, 1216.),
        (0.6, 1200.),
        (1., 1200.),
        (2., 750.),
        (3., 800.),
        (4., 1280.),
        (5., 1000.),
        (6., 1270.),
        (7., 1100.),
        (8., 680.),
        (9., 710.),
        (10., 710.),
    ] {
        let mut input = window_input(time, width);
        let info = input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap();
        info.fullscreen = Some(time == 4.);
        info.maximized = Some(time == 6.);
        if time >= 8. {
            info.monitor_size = Some(egui::vec2(800., 600.));
        }
        if time >= 9. {
            info.native_pixels_per_point = Some(1.);
        }
        let layout = if time == 2. {
            Layout::Tiled
        } else {
            Layout::Unknown
        };
        let output = ctx.test_ui(input, |ui| v.draw_with_window(ui, None, layout, None));
        assert!(
            !output.viewport_output[&egui::ViewportId::ROOT]
                .commands
                .iter()
                .any(|cmd| matches!(cmd, ViewportCommand::InnerSize(_)))
        );
    }
    drop(v);
    assert_eq!(store.read().unwrap().gallery_window_size, Some([1400, 980]));
}

#[test]
fn only_a_completed_native_gallery_resize_affects_other_windows() {
    let dir = tempfile::tempdir().unwrap();
    let store = pureviewer::preferences::Store::new(dir.path().join("preferences.toml"));
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(store.clone()));
    draw(&ctx, &mut v, &[Key::G]);
    for (time, width, resized) in [(1., 870., false), (1.1, 960., true), (2., 720., false)] {
        ctx.test_ui(window_input(time, width), |ui| {
            v.draw_with_window(ui, None, Layout::Unknown, Some(resized))
        });
    }
    draw_at(&ctx, &mut v, &[Key::G], egui::vec2(720., 570.));
    ctx.test_ui(window_input(3., 600.), |ui| {
        v.draw_with_window(ui, None, Layout::Unknown, Some(true))
    });
    drop(v);

    let ctx = egui::Context::default();
    let mut next = viewer(&ctx, Some(store));
    next.session = Ok(None);
    next.startup = Some(OpenPaths::new(
        "tests/images".into(),
        vec![],
        Depth::Shallow,
    ));
    let deadline = Instant::now() + std::time::Duration::from_secs(3);
    loop {
        let out = ctx.test_ui(window_input(4., 480.), |ui| next.draw(ui, None));
        if let Some(size) = out.viewport_output[&egui::ViewportId::ROOT]
            .commands
            .iter()
            .find_map(|command| {
                if let ViewportCommand::InnerSize(size) = command {
                    Some(*size)
                } else {
                    None
                }
            })
        {
            assert_eq!(size, egui::vec2(960., 570.));
            break;
        }
        assert!(Instant::now() < deadline);
    }
}

fn floating_frame(ctx: &egui::Context, v: &mut Viewer, time: f64, size: [f32; 2], focused: bool) {
    let mut input = egui::RawInput {
        time: Some(time),
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size.into())),
        focused,
        ..Default::default()
    };
    let info = input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap();
    info.native_pixels_per_point = Some(1.);
    info.monitor_size = Some(egui::vec2(2560., 1440.));
    info.focused = Some(focused);
    info.maximized = Some(false);
    info.fullscreen = Some(false);
    ctx.test_ui(input, |ui| {
        v.draw_with_window(ui, None, Layout::Unknown, None)
    });
}

#[test]
fn first_floating_folder_resize_after_refocus_is_saved_before_close() {
    check_floating_resize(true);
}

#[test]
fn floating_resize_that_begins_before_refocus_saves_the_last_focused_size() {
    check_floating_resize(false);
}

fn check_floating_resize(focused_at_start: bool) {
    let dir = tempfile::tempdir().unwrap();
    let store = pureviewer::preferences::Store::new(dir.path().join("preferences.toml"));
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(store.clone()));
    v.session = Ok(None);
    v.startup = Some(OpenPaths::new(
        "tests/images".into(),
        vec![],
        Depth::Shallow,
    ));
    let deadline = Instant::now() + std::time::Duration::from_secs(3);
    while !v.gallery.visible {
        floating_frame(&ctx, &mut v, 0., LOADING_SIZE, true);
        assert!(Instant::now() < deadline);
    }
    floating_frame(&ctx, &mut v, 0.1, LOADING_SIZE, true);
    floating_frame(&ctx, &mut v, 1., LOADING_SIZE, true);
    floating_frame(&ctx, &mut v, 3., LOADING_SIZE, false);
    floating_frame(&ctx, &mut v, 5., LOADING_SIZE, focused_at_start);
    floating_frame(&ctx, &mut v, 5.05, [595., 310.], focused_at_start);
    for (time, size) in [
        (5.1, [940., 450.]),
        (5.2, [1088., 528.]),
        (8., [1088., 528.]),
    ] {
        floating_frame(&ctx, &mut v, time, size, true);
    }
    let deadline = Instant::now() + std::time::Duration::from_secs(1);
    while store.read().unwrap().gallery_window_size != Some([1088, 528]) {
        assert!(
            Instant::now() < deadline,
            "gallery size still {:?}",
            store.read().unwrap().gallery_window_size
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

#[test]
fn background_window_changes_do_not_replace_the_preferred_size() {
    let dir = tempfile::tempdir().unwrap();
    let store = pureviewer::preferences::Store::new(dir.path().join("preferences.toml"));
    store.try_set_gallery_window_size([950, 560]).unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(store.clone()));
    draw(&ctx, &mut v, &[Key::G]);
    floating_frame(&ctx, &mut v, 0.1, [950., 560.], true);
    floating_frame(&ctx, &mut v, 1., [950., 560.], true);
    floating_frame(&ctx, &mut v, 2., [700., 550.], false);
    floating_frame(&ctx, &mut v, 3., [700., 550.], false);
    floating_frame(&ctx, &mut v, 4., [700., 550.], true);
    drop(v);
    assert_eq!(store.read().unwrap().gallery_window_size, Some([950, 560]));
}

#[test]
fn only_verified_floating_galleries_override_the_wayland_maximized_flag() {
    for (layout, maximized, fullscreen, expected) in [
        (Layout::Floating, true, false, Some([1039, 643])),
        (Layout::Unknown, true, false, None),
        (Layout::Tiled, false, false, None),
        (Layout::Floating, true, true, None),
        (Layout::MaximizedOrFullscreen, false, false, None),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let store = pureviewer::preferences::Store::new(dir.path().join("preferences.toml"));
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx, Some(store.clone()));
        v.gallery.visible = true;
        v.requested_size = true;
        for (time, size) in [
            (0.02, [2048., 1152.]),
            (1., [2048., 1152.]),
            (8., [1290., 810.]),
            (8.1, [1039., 643.]),
            (9., [1039., 643.]),
        ] {
            let mut input = window_input(time, size[0]);
            input.screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size.into()));
            let info = input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap();
            info.native_pixels_per_point = Some(1.);
            info.monitor_size = Some(egui::vec2(2560., 1440.));
            info.maximized = Some(maximized);
            info.fullscreen = Some(fullscreen);
            ctx.test_ui(input, |ui| v.draw_with_window(ui, None, layout, None));
        }
        drop(v);
        assert_eq!(store.read().unwrap().gallery_window_size, expected);
    }
}

#[test]
fn loaded_gallery_samples_date_progress_only_for_the_current_request() {
    use std::{sync::mpsc, time::Duration};
    for live in [false, true] {
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx, None);
        v.gallery.visible = true;
        v.show_file_info = true;
        if live {
            v.session = Ok(Some(session::Session::first_arrival(
                "z.png".into(),
                Sort::Original,
            )));
            let send = v.opening.synthetic_arrivals();
            send.send("a.png".into()).unwrap();
            wait_for_cells(&ctx, &mut v, 2);
        } else {
            v.session = Ok(Some(session::Session::synthetic_paths(
                ["z.png", "a.png"].map(PathBuf::from).into_iter(),
            )));
        }
        let (entered, reads) = mpsc::channel();
        let (release, wait) = mpsc::channel();
        let wait = std::sync::Mutex::new(wait);
        v.sort_workers = session::SortWorkers::new(move |_| {
            entered.send(()).ok()?;
            wait.lock()
                .unwrap()
                .recv_timeout(Duration::from_secs(3))
                .ok()?;
            None
        });
        let request = |v: &mut Viewer, sort| {
            v.session
                .as_mut()
                .unwrap()
                .as_mut()
                .unwrap()
                .request_sort(sort);
            std::thread::sleep(Duration::from_millis(160));
        };
        request(&mut v, Sort::Newest);
        let frame = gallery_frame_at(&ctx, &mut v, Some(1.));
        assert!(shows_position(&frame, "Reading dates… 0 / 2"));
        reads.recv_timeout(Duration::from_secs(2)).unwrap();
        release.send(()).unwrap();
        reads.recv_timeout(Duration::from_secs(2)).unwrap();
        assert!(shows_position(
            &gallery_frame_at(&ctx, &mut v, Some(1.05)),
            "Reading dates… 0 / 2"
        ));
        assert!(shows_position(
            &gallery_frame_at(&ctx, &mut v, Some(1.11)),
            "Reading dates… 1 / 2"
        ));
        request(&mut v, Sort::Oldest);
        assert!(shows_position(
            &gallery_frame_at(&ctx, &mut v, Some(1.12)),
            "Reading dates… 0 / 2"
        ));
        request(&mut v, Sort::Original);
        v.show_file_info = true;
        assert!(shows_position(&gallery_frame(&ctx, &mut v), "1 of 2"));
    }
}

#[test]
fn resort_keeps_the_duplicate_scrolled_into_view_while_dates_are_pending() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.gallery.visible = true;
    v.session = Ok(Some(session::Session::synthetic_paths(
        ["z.png", "y.png", "y.png", "x.png", "w.png", "v.png"]
            .map(PathBuf::from)
            .into_iter(),
    )));
    let selected = gallery_session(&v).current_occurrence();
    let second = gallery_session(&v).occurrence(2);
    let (release, wait) = std::sync::mpsc::channel();
    let wait = std::sync::Mutex::new(wait);
    v.sort_workers = session::SortWorkers::new(move |path| {
        if path == std::path::Path::new("z.png") {
            wait.lock()
                .unwrap()
                .recv_timeout(std::time::Duration::from_secs(3))
                .ok()?;
        }
        let seconds = path.to_str()?.bytes().next()? as u64;
        Some(std::time::UNIX_EPOCH + std::time::Duration::from_secs(seconds))
    });
    gallery_frame(&ctx, &mut v);
    v.session
        .as_mut()
        .unwrap()
        .as_mut()
        .unwrap()
        .request_sort(Sort::Oldest);
    gallery_frame(&ctx, &mut v);
    gallery_page(&ctx, &mut v, -2.25);
    release.send(()).unwrap();
    let deadline = Instant::now() + std::time::Duration::from_secs(3);
    while gallery_session(&v).pending_since().is_some() {
        gallery_frame(&ctx, &mut v);
        assert!(Instant::now() < deadline);
    }
    assert_eq!(gallery_session(&v).current_occurrence(), selected);
    // After the second y moves from row 2 to row 4, its bottom is still
    // at 200. The highlighted z follows the four-point gap.
    assert_eq!(outline(&gallery_frame(&ctx, &mut v)).top(), 204.);
    click(&ctx, &mut v, 180.);
    assert!(!v.gallery.visible);
    assert_eq!(gallery_session(&v).current_occurrence(), second);
}

#[test]
fn resort_after_home_does_not_restore_the_previous_scroll() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.gallery.visible = true;
    v.session = Ok(Some(session::Session::synthetic_paths(
        ["z", "b", "a", "c", "d", "e"]
            .map(PathBuf::from)
            .into_iter(),
    )));
    gallery_frame(&ctx, &mut v);
    gallery_page(&ctx, &mut v, -2.);
    draw(&ctx, &mut v, &[Key::Home]);
    gallery_sort(&ctx, &mut v, Sort::Name);
    assert_eq!(gallery_session(&v).index(), 5);
    let frame = draw_at(&ctx, &mut v, &[], egui::vec2(512., 256.));
    assert!(ctx.content_rect().intersects(outline(&frame)));
}

#[test]
fn live_arrival_keeps_the_loaded_gallery_date_cue() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.gallery.visible = true;
    v.show_file_info = true;
    v.session = Ok(Some(session::Session::first_arrival(
        "slow.png".into(),
        Sort::Original,
    )));
    let send = v.opening.synthetic_arrivals();
    let release = pause_sort_reads(&mut v);
    gallery_frame(&ctx, &mut v);
    v.session
        .as_mut()
        .unwrap()
        .as_mut()
        .unwrap()
        .request_sort(Sort::Newest);
    std::thread::sleep(std::time::Duration::from_millis(160));
    assert!(shows_position(
        &gallery_frame(&ctx, &mut v),
        "Reading dates… 0 / 1"
    ));
    send.send("later.png".into()).unwrap();
    let frame = gallery_frame(&ctx, &mut v);
    assert!(shows_position(&frame, "Reading dates… 0 / 2"));
    assert_eq!(discovery_label(&frame), None);
    release.send(()).unwrap();
    wait_for_cells(&ctx, &mut v, 2);
}

#[test]
fn returning_to_the_displayed_date_order_shows_the_new_request_until_publication() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.gallery.visible = true;
    v.show_file_info = true;
    v.session = Ok(Some(session::Session::synthetic_paths(
        ["slow.png", "next.png"].map(PathBuf::from).into_iter(),
    )));
    gallery_sort(&ctx, &mut v, Sort::Newest);
    assert_eq!(gallery_session(&v).sort(), Sort::Newest);
    let release = pause_sort_reads(&mut v);
    for sort in [Sort::Oldest, Sort::Newest] {
        v.session
            .as_mut()
            .unwrap()
            .as_mut()
            .unwrap()
            .request_sort(sort);
        std::thread::sleep(std::time::Duration::from_millis(160));
        assert!(shows_position(
            &gallery_frame(&ctx, &mut v),
            "Reading dates… 0 / 2"
        ));
    }
    release.send(()).unwrap();
    release.send(()).unwrap();
    let deadline = Instant::now() + std::time::Duration::from_secs(3);
    while !shows_position(&gallery_frame(&ctx, &mut v), "1 of 2") {
        assert!(Instant::now() < deadline);
    }
}

#[test]
fn home_follows_fresh_dates_and_pixels_when_returning_to_the_displayed_order() {
    use std::time::{Duration, UNIX_EPOCH};
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    let dir = tempfile::tempdir().unwrap();
    let first = dir.path().join("first.png");
    let second = dir.path().join("second.png");
    let save = |path: &std::path::Path, edge, seconds| {
        image::RgbImage::new(edge, edge).save(path).unwrap();
        std::fs::File::open(path)
            .unwrap()
            .set_modified(UNIX_EPOCH + Duration::from_secs(seconds))
            .unwrap();
    };
    save(&first, 32, 200);
    save(&second, 48, 100);
    v.gallery.visible = true;
    v.session = Ok(Some(session::Session::synthetic_paths(
        [first.clone(), second.clone()].into_iter(),
    )));
    gallery_sort(&ctx, &mut v, Sort::Newest);
    assert_eq!(gallery_session(&v).current(), first);
    let deadline = Instant::now() + Duration::from_secs(3);
    let draw_grid = |v: &mut Viewer, keys: &[Key]| {
        assert!(Instant::now() < deadline);
        draw_at(&ctx, v, keys, egui::vec2(512., 256.))
    };
    while draw_grid(&mut v, &[])
        .shapes
        .iter()
        .filter(|s| matches!(s.shape, egui::Shape::Mesh(_)))
        .count()
        < 2
    {
        std::thread::yield_now();
    }
    save(&second, 64, 300);
    let session = v.session.as_mut().unwrap().as_mut().unwrap();
    session.request_sort(Sort::Oldest);
    session.request_sort(Sort::Newest);
    draw_grid(&mut v, &[Key::Home]);
    loop {
        let frame = draw_grid(&mut v, &[]);
        if gallery_session(&v).pending_since().is_none() {
            assert_eq!(gallery_session(&v).current(), second);
            assert_eq!(outline(&frame).left(), 0.);
            if frame
                .uploads()
                .any(|(_, d)| d.image.resolution() == [64, 64])
            {
                break;
            }
        }
        std::thread::yield_now();
    }
}

#[test]
fn narrow_image_sort_stays_inside_status_and_scrolling_details_keeps_zoom() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.show_file_info = true;
    v.session = Ok(Some(session::Session::synthetic_paths(
        ["tests/images/red.png", "slow.png"]
            .map(PathBuf::from)
            .into_iter(),
    )));
    let roots: session::Roots =
        std::sync::Arc::new(std::array::from_fn::<_, 20, _>(|i| (i, "input".into())).into());
    v.opening.silent_folders(roots, None);
    v.opening
        .set_coverage(0, opening::Coverage::Snapshot("Folder limit reached"));
    let size = egui::vec2(210., 220.);
    let deadline = Instant::now() + std::time::Duration::from_secs(3);
    while !v.loader.showing_image() {
        draw_at(&ctx, &mut v, &[], size);
        assert!(Instant::now() < deadline);
    }
    let _hold = pause_sort_reads(&mut v);
    v.session
        .as_mut()
        .unwrap()
        .as_mut()
        .unwrap()
        .request_sort(Sort::Newest);
    draw_at(&ctx, &mut v, &[Key::Tab], size);
    draw_at(&ctx, &mut v, &[Key::Enter], size);
    // Sorting is delayed by wall time, while egui advances its test clock
    // per frame. Finish both entrance animations even on a slow runner.
    let settled = ctx.input(|i| i.time) + 0.25;
    ctx.test_ui(
        egui::RawInput {
            time: Some(settled),
            ..Default::default()
        },
        |ui| v.draw(ui, None),
    );
    let frame = loop {
        let out = draw_at(&ctx, &mut v, &[], size);
        if shows_position(&out, "Reading dates… 1 / 2") {
            break out;
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(5));
    };
    assert!(shows_position(
        &frame,
        "Input 1 · Snapshot · Folder limit reached"
    ));
    let panel = super::refresh::panel_rect(&frame);
    assert!(frame.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()=="Reading dates… 1 / 2" && panel.contains_rect(t.visual_bounding_rect()))));
    let after = ctx.test_ui(
        egui::RawInput {
            events: vec![
                Event::PointerMoved(panel.center()),
                Event::MouseWheel {
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Unknown,
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(0., -50.),
                    modifiers: Default::default(),
                },
            ],
            ..Default::default()
        },
        |ui| v.draw(ui, None),
    );
    let mesh = |f: &egui::FullOutput| super::preview::displayed_mesh(f).unwrap().calc_bounds();
    assert_eq!(mesh(&frame), mesh(&after));
}

#[test]
fn one_date_counter_follows_file_info_between_image_and_gallery() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.show_file_info = true;
    v.tab_dots = pureviewer::preferences::TabDots::Always;
    v.session = Ok(Some(session::Session::synthetic_paths(
        ["tests/images/red.png", "slow.png"]
            .map(PathBuf::from)
            .into_iter(),
    )));
    super::refresh::wait_for_image(&ctx, &mut v);
    let release = pause_sort_reads(&mut v);
    v.session
        .as_mut()
        .unwrap()
        .as_mut()
        .unwrap()
        .request_sort(Sort::Newest);
    let size = egui::vec2(640., 400.);
    let first = draw_at(&ctx, &mut v, &[], size);
    assert!(shows_position(&first, "1 of 2"));
    let marker = super::tabs::dots(&first)[0].center;
    std::thread::sleep(std::time::Duration::from_millis(170));
    let check = |frame: &crate::test_ui::TestOutput, visible| {
        assert_eq!(super::tabs::dots(frame)[0].center, marker);
        let cues: Vec<_> = frame
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t)
                    if t.galley.text().contains("Reading dates")
                        || t.galley.text().contains("Sorting") =>
                {
                    Some((t.galley.text(), t.pos))
                }
                _ => None,
            })
            .collect();
        if visible {
            assert!(
                matches!(cues.as_slice(), [("Reading dates… 1 / 2", pos)] if pos.x < 24. && pos.y < 24.),
                "{cues:?}"
            );
        } else {
            assert!(cues.is_empty(), "{cues:?}");
        }
    };
    let frame = draw_at(&ctx, &mut v, &[], size);
    check(&frame, true);
    assert!(frame.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text().contains("red.png") && t.pos.y > 200.)));
    check(&draw_at(&ctx, &mut v, &[Key::I], size), false);
    draw_at(&ctx, &mut v, &[Key::G], size);
    check(&draw_at(&ctx, &mut v, &[], size), false);
    check(&draw_at(&ctx, &mut v, &[Key::I], size), true);
    let empty = super::tabs::shortcut(&ctx, &mut v, super::tabs::command(), Key::T);
    assert!(!shows_position(&empty, "Reading dates… 1 / 2"));
    super::tabs::shortcut(&ctx, &mut v, egui::Modifiers::CTRL, Key::Tab);
    assert!(shows_position(
        &draw_at(&ctx, &mut v, &[], size),
        "Reading dates… 1 / 2"
    ));
    release.send(()).unwrap();
}

#[test]
fn remembered_gallery_checks_files_before_navigation_and_reconciles_while_paused() {
    use pureviewer::preferences::{FolderId, Store};
    let root = tempfile::tempdir().unwrap();
    let folder = root.path();
    let profile = tempfile::tempdir().unwrap();
    let store = Store::new(profile.path().join("preferences.toml"));
    for name in ["a.png", "b.png", "new.png"] {
        std::fs::copy("tests/images/red.png", folder.join(name)).unwrap();
    }
    let original = store.read().unwrap().settings();
    let mut draft = original;
    draft
        .directory_cache
        .allow(FolderId::identify(folder).unwrap(), true);
    store.save_settings(original, draft).unwrap();
    let record = store
        .directory_listing(folder, Default::default(), Sort::Original)
        .unwrap();
    record
        .replace(b"gone.png\0b.png\0b.png\0a.png\0", &Default::default())
        .unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(store));
    v.opening.updates_paused = true;
    v.show_file_info = true;
    v.session = Ok(None);
    v.startup = Some(OpenPaths::new(folder.to_owned(), vec![], Depth::Shallow));
    let deadline = Instant::now() + std::time::Duration::from_secs(5);
    let mut early = false;
    loop {
        let frame = draw_at(&ctx, &mut v, &[], egui::vec2(880., 460.));
        let checking=frame.shapes.iter().any(|s| {
            matches!(&s.shape,egui::Shape::Text(t) if t.galley.text().contains("Checking saved listing"))
        });
        if checking && v.opening.started_at().is_none() {
            assert_eq!(gallery_session(&v).current(), folder.join("b.png"));
            assert_eq!(gallery_session(&v).len(), 2);
            early = true;
            draw(&ctx, &mut v, &[Key::ArrowRight]);
            break;
        }
        if v.opening.started_at().is_none() && !v.opening.refreshing() {
            break;
        }
        assert!(Instant::now() < deadline);
    }
    assert!(early);
    loop {
        draw(&ctx, &mut v, &[]);
        if v.opening.started_at().is_none()
            && !v.opening.refreshing()
            && record
                .read()
                .is_some_and(|p| p.len() == 3 && p.contains(&"new.png".into()))
        {
            break;
        }
        assert!(Instant::now() < deadline);
    }
    let s = gallery_session(&v);
    assert_eq!(s.current(), folder.join("a.png"));
    assert_eq!(s.len(), 3);
    assert!(v.opening.updates_paused);
}

// Run explicitly on a disposable directory. A supplied parent may be on
// another filesystem. Preferences and saved listings always stay local.
#[test]
#[ignore = "synthetic repeat gallery open benchmark"]
fn measure_directory_listing() {
    use pureviewer::preferences::{FolderId, Store};
    use std::{fs, time::Duration};
    let parent = std::env::var_os("PUREVIEWER_DIRECTORY_BENCH_PARENT")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let temp = tempfile::Builder::new()
        .prefix("pv-listing-bench-")
        .tempdir_in(parent)
        .unwrap();
    struct Fixtures(PathBuf, usize);
    impl Drop for Fixtures {
        fn drop(&mut self) {
            for index in 0..self.1 {
                let _ = fs::remove_file(self.0.join(format!("frame-{index}.png")));
                if self.1 > 96 {
                    let _ = fs::remove_file(self.0.join(format!("probe-{index}")));
                    let _ = fs::remove_file(self.0.join(format!("candidate-{index}")));
                }
            }
            let _ = fs::remove_dir(&self.0);
        }
    }
    let large = std::env::var_os("PUREVIEWER_BENCH_LARGE").is_some();
    let count = if large { 4096 } else { 96 };
    let fixtures = Fixtures(temp.keep(), count);
    let folder = fixtures.0.as_path();
    let profile = tempfile::tempdir().unwrap();
    let store = Store::new(profile.path().join("preferences.toml"));
    let bytes = fs::read("tests/images/red.png").unwrap();
    if large {
        // Include unrecognized files before the first image using the
        // actual traversal order. Populate by overwriting without renaming.
        for index in 0..count {
            fs::write(folder.join(format!("probe-{index}")), b"plain text").unwrap();
            fs::write(folder.join(format!("candidate-{index}")), b"plain text").unwrap();
        }
        let paths: Vec<_> = fs::read_dir(folder)
            .unwrap()
            .map(|f| f.unwrap().path())
            .collect();
        for path in paths.into_iter().skip(count) {
            fs::write(path, &bytes).unwrap();
        }
    } else {
        for index in (0..count).rev() {
            fs::write(folder.join(format!("frame-{index}.png")), &bytes).unwrap();
        }
    }
    let before = store.read().unwrap().settings();
    let mut draft = before;
    draft
        .directory_cache
        .allow(FolderId::identify(folder).unwrap(), true);
    for mode in ["ordinary", "populate", "repeat"] {
        if mode == "populate" {
            store.save_settings(before, draft).unwrap();
        }
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx, Some(store.clone()));
        v.opening.updates_paused = true;
        v.session = Ok(None);
        v.startup = Some(
            OpenPaths::new(folder.to_owned(), vec![], Depth::Shallow).sorted(Some(Sort::Name)),
        );
        let mut first = None;
        let mut screen = None;
        let mut complete = None;
        let mut frames = vec![];
        let mut textures = std::collections::HashSet::new();
        let mut hit = false;
        let start = Instant::now();
        loop {
            let frame_start = Instant::now();
            let out = draw_at(&ctx, &mut v, &[], egui::vec2(768., 500.));
            frames.push(frame_start.elapsed());
            hit |= v.opening.checking_listing();
            textures.extend(
                out.uploads()
                    .filter(|(_, d)| d.image.resolution() == [4, 4])
                    .map(|(id, _)| id),
            );
            let visible=out.shapes.iter().filter(|s|{
                matches!(&s.shape,egui::Shape::Mesh(mesh) if textures.contains(&mesh.texture_id))
            }).count();
            if visible >= 1 {
                first.get_or_insert(start.elapsed());
            }
            if visible >= 6 {
                screen.get_or_insert(start.elapsed());
            }
            if v.opening.started_at().is_none()
                && !v.opening.refreshing()
                && matches!(&v.session,Ok(Some(s)) if s.len()==count && s.all_entries_published() && s.pending_since().is_none())
            {
                complete.get_or_insert(start.elapsed());
            }
            if complete.is_some() && screen.is_some() {
                break;
            }
            assert!(
                start.elapsed() < Duration::from_secs(30),
                "visible {visible} textures {} complete {complete:?}",
                textures.len()
            );
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(hit, mode == "repeat");
        if mode == "populate" {
            while store
                .directory_listing(folder, Default::default(), Sort::Name)
                .and_then(|r| r.read())
                .is_none()
            {
                draw(&ctx, &mut v, &[]);
                assert!(start.elapsed() < Duration::from_secs(30));
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        let disk = fs::read_dir(profile.path().join("directory-cache-v1"))
            .into_iter()
            .flatten()
            .map(|e| e.unwrap().metadata().unwrap().len())
            .sum::<u64>();
        frames.sort();
        let mut usage = std::mem::MaybeUninit::uninit();
        // SAFETY: getrusage writes a complete structure on success.
        let rss = unsafe {
            assert_eq!(libc::getrusage(libc::RUSAGE_SELF, usage.as_mut_ptr()), 0);
            usage.assume_init().ru_maxrss
        };
        eprintln!(
            "{mode} first {:?} six {:?} reconciliation {:?} max frame {:?} process peak ru_maxrss {rss} bytes on disk {disk}",
            first.unwrap(),
            screen.unwrap(),
            complete.unwrap(),
            frames.last().unwrap()
        );
    }
    let cleanup = folder.to_owned();
    drop(fixtures);
    assert!(!cleanup.try_exists().unwrap());
}

#[test]
fn remembered_name_sort_retains_original_source_sequence_in_recursive_gallery() {
    use pureviewer::preferences::{FolderId, Store};
    let folder = tempfile::tempdir().unwrap();
    let nested = folder.path().join("child");
    std::fs::create_dir(&nested).unwrap();
    std::fs::copy("tests/images/red.png", nested.join("z.png")).unwrap();
    std::fs::copy("tests/images/red.png", folder.path().join("a.png")).unwrap();
    let paths = OpenPaths::new(folder.path().to_owned(), vec![], Depth::Recursive);
    let initial = paths.clone().open(&Default::default()).unwrap();
    let sort = if initial.image(0).ends_with("z.png") {
        Sort::Name
    } else {
        Sort::Oldest
    };
    if sort == Sort::Oldest {
        std::fs::File::open(nested.join("z.png"))
            .unwrap()
            .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(5))
            .unwrap();
    }
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("preferences.toml"));
    let before = store.read().unwrap().settings();
    let mut draft = before;
    draft
        .directory_cache
        .allow(FolderId::identify(folder.path()).unwrap(), true);
    store.save_settings(before, draft).unwrap();
    let ctx = egui::Context::default();
    let deadline = Instant::now() + std::time::Duration::from_secs(5);
    for repeat in [false, true] {
        let mut v = viewer(&ctx, Some(store.clone()));
        v.opening.updates_paused = true;
        v.replace_collection(&ctx, paths.clone().sorted(Some(sort)));
        let mut hit = false;
        loop {
            draw(&ctx, &mut v, &[]);
            hit |= v.opening.checking_listing();
            if v.opening.started_at().is_none()
                && !v.opening.refreshing()
                && gallery_session(&v).pending_since().is_none()
                && store
                    .directory_listing(folder.path(), Depth::Recursive.into(), sort)
                    .and_then(|r| r.read())
                    .is_some()
            {
                break;
            }
            assert!(Instant::now() < deadline);
        }
        assert_eq!(hit, repeat);
        assert_eq!(gallery_session(&v).image(0), initial.image(1));
        gallery_sort(&ctx, &mut v, Sort::Original);
        assert_eq!(gallery_session(&v).image(0), initial.image(0));
    }
}

fn remembered_fixture(
    root: &std::path::Path,
    store: &pureviewer::preferences::Store,
    sort: Sort,
    depth: Depth,
    bytes: &[u8],
) {
    let before = store.read().unwrap().settings();
    let mut draft = before;
    draft.directory_cache.allow(
        pureviewer::preferences::FolderId::identify(root).unwrap(),
        true,
    );
    store.save_settings(before, draft).unwrap();
    store
        .directory_listing(root, depth.into(), sort)
        .unwrap()
        .replace(bytes, &Default::default())
        .unwrap();
}

#[test]
fn remembered_preview_does_not_expose_files_inside_a_search_only_directory() {
    use std::os::unix::fs::PermissionsExt;
    let profile = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    let child = root.path().join("child");
    std::fs::create_dir(&child).unwrap();
    std::fs::copy("tests/images/red.png", child.join("secret.png")).unwrap();
    let store = pureviewer::preferences::Store::new(profile.path().join("preferences.toml"));
    remembered_fixture(
        root.path(),
        &store,
        Sort::Original,
        Depth::Recursive,
        b"child/secret.png\0",
    );
    std::fs::set_permissions(&child, std::fs::Permissions::from_mode(0o111)).unwrap();
    if std::fs::read_dir(&child).is_ok() {
        return;
    }
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(store));
    v.opening.updates_paused = true;
    v.replace_collection(
        &ctx,
        OpenPaths::new(root.path().to_owned(), vec![], Depth::Recursive),
    );
    let deadline = Instant::now() + std::time::Duration::from_secs(5);
    while v.opening.started_at().is_some() {
        draw(&ctx, &mut v, &[]);
        assert!(!matches!(v.session, Ok(Some(_))));
        assert!(Instant::now() < deadline);
    }
    std::fs::set_permissions(&child, std::fs::Permissions::from_mode(0o700)).unwrap();
}

#[test]
fn remembered_large_name_sort_restores_full_original_order_and_late_saved_selection() {
    let profile = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    let store = pureviewer::preferences::Store::new(profile.path().join("preferences.toml"));
    let mut names = vec![];
    for i in 0..400 {
        let name = format!("page-{i}.png");
        std::fs::write(root.path().join(&name), b"").unwrap();
        names.extend(name.bytes());
        names.push(0);
    }
    remembered_fixture(root.path(), &store, Sort::Name, Depth::Shallow, &names);
    let paths = OpenPaths::new(root.path().to_owned(), vec![], Depth::Shallow);
    let actual = paths.clone().open(&Default::default()).unwrap();
    let target = root.path().join("page-300.png");
    for restore in [true, false] {
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx, Some(store.clone()));
        v.opening.updates_paused = true;
        let paths = paths.clone().sorted(Some(Sort::Name)).for_gallery(true);
        if restore {
            v.session = Ok(None);
            v.gallery.visible = true;
            v.opening.reopen(paths, 4, Some((300, target.clone())));
        } else {
            v.replace_collection(&ctx, paths);
        }
        let deadline = Instant::now() + std::time::Duration::from_secs(5);
        let mut hit = false;
        loop {
            draw(&ctx, &mut v, &[]);
            hit |= v.opening.checking_listing();
            if v.opening.started_at().is_none()
                && !v.opening.refreshing()
                && matches!(&v.session,Ok(Some(s)) if s.len()==400 && s.pending_since().is_none())
            {
                break;
            }
            assert!(Instant::now() < deadline);
        }
        if restore {
            assert_eq!(gallery_session(&v).current(), target);
        } else {
            assert!(hit);
            gallery_sort(&ctx, &mut v, Sort::Original);
            for i in 0..400 {
                assert_eq!(gallery_session(&v).image(i), actual.image(i));
            }
        }
    }
}

#[test]
fn remembered_preview_holds_file_actions_while_a_removed_row_is_waiting_for_refresh() {
    let profile = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    let store = pureviewer::preferences::Store::new(profile.path().join("preferences.toml"));
    let mut names = vec![];
    for i in 0..64 {
        let name = format!("page-{i}.png");
        std::fs::copy("tests/images/red.png", root.path().join(&name)).unwrap();
        names.extend(name.bytes());
        names.push(0);
    }
    remembered_fixture(root.path(), &store, Sort::Original, Depth::Shallow, &names);
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(store));
    v.opening.updates_paused = true;
    let _hold = v.opening.pause_after_prefix();
    v.replace_collection(
        &ctx,
        OpenPaths::new(root.path().to_owned(), vec![], Depth::Shallow),
    );
    let deadline = Instant::now() + std::time::Duration::from_secs(4);
    while !matches!(v.session, Ok(Some(_))) {
        draw(&ctx, &mut v, &[]);
        assert!(Instant::now() < deadline);
    }
    assert!(!v.show_file_info);
    std::thread::sleep(std::time::Duration::from_millis(160));
    let frame = gallery_frame(&ctx, &mut v);
    let notices = frame.shapes.iter().filter(|s| {
        matches!(&s.shape, egui::Shape::Text(t) if t.galley.text().contains("Checking saved listing…"))
    });
    assert_eq!(notices.count(), 1);
    std::fs::remove_file(root.path().join("page-0.png")).unwrap();
    draw(&ctx, &mut v, &[]);
    assert!(!v.gallery.can_activate(gallery_session(&v)));
}

#[test]
fn remembered_partial_reconciliation_retries_once_and_releases_accessible_files() {
    use std::{fs, os::unix::fs::PermissionsExt};
    let profile = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    let child = root.path().join("child");
    fs::create_dir(&child).unwrap();
    fs::copy("tests/images/red.png", root.path().join("good.png")).unwrap();
    fs::copy("tests/images/red.png", child.join("secret.png")).unwrap();
    let store = pureviewer::preferences::Store::new(profile.path().join("preferences.toml"));
    remembered_fixture(
        root.path(),
        &store,
        Sort::Original,
        Depth::Recursive,
        b"good.png\0child/secret.png\0",
    );
    fs::set_permissions(&child, fs::Permissions::from_mode(0o111)).unwrap();
    if fs::read_dir(&child).is_ok() {
        return;
    }
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(store.clone()));
    v.opening.updates_paused = true;
    v.replace_collection(
        &ctx,
        OpenPaths::new(root.path().to_owned(), vec![], Depth::Recursive),
    );
    let deadline = Instant::now() + std::time::Duration::from_secs(5);
    let mut preview = false;
    loop {
        draw(&ctx, &mut v, &[]);
        preview |= v.opening.checking_listing();
        if v.opening.started_at().is_none() && !v.opening.refreshing() {
            break;
        }
        assert!(Instant::now() < deadline);
    }
    fs::set_permissions(&child, fs::Permissions::from_mode(0o700)).unwrap();
    assert!(preview);
    assert_eq!(gallery_session(&v).len(), 1);
    assert!(v.gallery.can_activate(gallery_session(&v)));
    assert!(v.opening.updates_paused);
    assert_eq!(
        store
            .directory_listing(root.path(), Depth::Recursive.into(), Sort::Original)
            .unwrap()
            .read()
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn remembered_preview_stops_publishing_when_root_access_or_identity_changes() {
    use std::{fs, os::unix::fs::PermissionsExt};
    for swap in [false, true] {
        let profile = tempfile::tempdir().unwrap();
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().join("gallery");
        let replacement = folder.path().join("replacement");
        fs::create_dir(&root).unwrap();
        fs::create_dir(&replacement).unwrap();
        let store = pureviewer::preferences::Store::new(profile.path().join("preferences.toml"));
        let mut names = vec![];
        for i in 0..64 {
            let name = format!("page-{i}.png");
            fs::copy("tests/images/red.png", root.join(&name)).unwrap();
            fs::copy("tests/images/red.png", replacement.join(&name)).unwrap();
            names.extend(name.bytes());
            names.push(0);
        }
        remembered_fixture(&root, &store, Sort::Original, Depth::Shallow, &names);
        let ctx = egui::Context::default();
        let mut opening = crate::opening::Opening::new(Some(store));
        opening.updates_paused = true;
        // Pause before the minimum eight candidates so the time budget
        // alone cannot stop publication after the root changes.
        let resume = opening.pause_after_batches(1);
        opening.submit(OpenPaths::new(root.clone(), vec![], Depth::Shallow), &ctx);
        let mut session = Ok(None);
        let deadline = Instant::now() + std::time::Duration::from_secs(5);
        loop {
            opening.update(&ctx, &mut session);
            if matches!(&session, Ok(Some(s)) if s.len() > 0) {
                break;
            }
            assert!(Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert_eq!(session.as_ref().unwrap().as_ref().unwrap().len(), 1);
        assert!(opening.checking_listing());
        if swap {
            fs::rename(&root, folder.path().join("old")).unwrap();
            fs::rename(replacement, &root).unwrap();
        } else {
            fs::set_permissions(&root, fs::Permissions::from_mode(0o111)).unwrap();
            if fs::read_dir(&root).is_ok() {
                fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
                continue;
            }
        }
        resume.send(()).unwrap();
        while opening.started_at().is_some() {
            opening.update(&ctx, &mut session);
            assert!(Instant::now() < deadline);
        }
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(session.unwrap().unwrap().len(), 1);
        assert!(opening.refreshing());
    }
}

#[test]
fn remembered_listing_is_rebuilt_by_the_scan_that_expires_it() {
    use std::{fs, time::Duration};
    let profile = tempfile::tempdir().unwrap();
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path();
    let store = pureviewer::preferences::Store::new(profile.path().join("preferences.toml"));
    fs::copy("tests/images/red.png", root.join("current.png")).unwrap();
    remembered_fixture(
        root,
        &store,
        Sort::Original,
        Depth::Shallow,
        b"expired.png\0",
    );
    let file = fs::read_dir(profile.path().join("directory-cache-v1"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    fs::File::open(&file)
        .unwrap()
        .set_modified(std::time::UNIX_EPOCH + Duration::from_secs(5))
        .unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, Some(store.clone()));
    v.opening.updates_paused = true;
    v.replace_collection(
        &ctx,
        OpenPaths::new(root.to_owned(), vec![], Depth::Shallow),
    );
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        draw(&ctx, &mut v, &[]);
        assert!(!v.opening.checking_listing());
        if v.opening.started_at().is_none() {
            let listing = store
                .directory_listing(root, Default::default(), Sort::Original)
                .unwrap();
            if let Some(names) = listing.read() {
                assert_eq!(names, [std::path::PathBuf::from("current.png")]);
                break;
            }
        }
        assert!(
            Instant::now() < deadline,
            "completed discovery left no replacement listing"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
}
