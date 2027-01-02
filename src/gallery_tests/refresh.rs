use super::*;
use std::time::Duration;

fn context_menu(ctx: &egui::Context, v: &mut Viewer) -> crate::test_ui::TestOutput {
    let pos = egui::pos2(45., 45.);
    ctx.test_ui(
        egui::RawInput {
            events: [true, false]
                .into_iter()
                .map(|pressed| Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Secondary,
                    pressed,
                    modifiers: Default::default(),
                })
                .collect(),
            ..Default::default()
        },
        |ui| v.draw(ui, None),
    );
    draw_at(ctx, v, &[], egui::vec2(1024., 768.))
}

fn shows(frame: &crate::test_ui::TestOutput, label: &str) -> bool {
    frame
        .shapes
        .iter()
        .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == label))
}

#[test]
fn refresh_discovers_a_silent_save_in_an_empty_folder_and_f5_handles_deletion_in_image_view() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("photo.png");
    let ctx = egui::Context::default();
    let mut v = silent_gallery(&ctx, dir.path());
    let menu = context_menu(&ctx, &mut v);
    assert!(shows(&menu, "Refresh"));
    assert!(shows(&menu, "F5"));

    image::RgbImage::new(37, 37).save(&path).unwrap();
    draw(&ctx, &mut v, &[Key::ArrowDown, Key::Enter]);
    wait_for_gallery_texture(&ctx, &mut v, 37);
    draw(&ctx, &mut v, &[Key::Enter]);
    wait_for_image(&ctx, &mut v);
    let size = egui::vec2(640., 360.);
    assert!(shows(&draw_at(&ctx, &mut v, &[Key::I], size), "1 of 1"));
    std::fs::remove_file(path).unwrap();
    draw(&ctx, &mut v, &[Key::F5]);
    let deadline = Instant::now() + Duration::from_secs(3);
    while !shows(
        &gallery_page(&ctx, &mut v, 0.),
        "No supported images in directory",
    ) {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(!shows(&draw_at(&ctx, &mut v, &[], size), "1 of 1"));
    assert!(shows(&context_menu(&ctx, &mut v), "Refresh"));
}

#[test]
fn refresh_is_only_offered_for_watched_folders_in_gallery_and_image_view() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("photo.png");
    image::RgbImage::new(37, 37).save(&path).unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.gallery.visible = true;
    v.session = Ok(Some(session::Session::single_file(path)));
    let menu = context_menu(&ctx, &mut v);
    assert!(shows(&menu, "Sort by"));
    assert!(!shows(&menu, "Refresh"));
    draw(&ctx, &mut v, &[Key::Escape]);

    v.session = Ok(None);
    v.startup = Some(OpenPaths::new(
        dir.path().to_owned(),
        vec![],
        Depth::Shallow,
    ));
    wait_for_gallery_texture(&ctx, &mut v, 37);
    assert!(shows(&context_menu(&ctx, &mut v), "Refresh"));
    draw(&ctx, &mut v, &[Key::Escape]);
    draw(&ctx, &mut v, &[Key::Enter]);
    wait_for_image(&ctx, &mut v);
    assert!(shows(&context_menu(&ctx, &mut v), "Refresh"));
}

pub(super) fn wait_for_image(ctx: &egui::Context, v: &mut Viewer) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !v.loader.showing_image() {
        draw(ctx, v, &[]);
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn include_hidden_survives_refresh_and_hard_refresh_after_missed_events() {
    for hard in [false, true] {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx, None);
        v.gallery.visible = true;
        v.session = session::Session::open(root.to_owned()).map(Some);
        let mut roots: session::RootSet = [(0, root.to_owned())].into();
        roots.options.include_hidden = true;
        v.opening.silent_folders(roots.into(), Some(Sort::Original));
        let path = root.join(".cache-entry");
        std::fs::copy("tests/images/red.png", &path).unwrap();
        if hard {
            hard_refresh(&ctx, &mut v);
        } else {
            draw(&ctx, &mut v, &[Key::F5]);
        }
        let deadline = Instant::now() + Duration::from_secs(5);
        while v.opening.refreshing() {
            gallery_page(&ctx, &mut v, 0.);
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(v.session.unwrap().unwrap().current(), path);
    }
}

fn silent_gallery(ctx: &egui::Context, root: &std::path::Path) -> Viewer {
    let roots: session::Roots = std::sync::Arc::new([(0, root.to_owned())].into());
    let mut v = viewer(ctx, None);
    v.gallery.visible = true;
    v.session = session::Session::open(root.to_owned()).map(|mut session| {
        session.enable_roots(roots.clone());
        Some(session)
    });
    let empty = v.session.is_err().then_some(Sort::Original);
    v.opening.silent_folders(roots, empty);
    v
}

fn set_local_mtime(path: &std::path::Path, time: &str) {
    // touch interprets the fixture time in the local zone, including DST.
    assert!(
        std::process::Command::new("touch")
            .args(["-t", time])
            .arg(path)
            .status()
            .unwrap()
            .success()
    );
}

#[test]
fn image_file_info_follows_local_modification_times_in_both_date_orders_and_on_refresh() {
    let dir = tempfile::tempdir().unwrap();
    let save = |name: &str, time: &str| {
        let path = dir.path().join(name);
        std::fs::copy(PathBuf::from("tests/images").join(name), &path).unwrap();
        set_local_mtime(&path, time);
    };
    let older = "Modified 2026-01-18 07:02:09";
    let newer = "Modified 2026-04-18 17:42:09";
    for (sort, first, second) in [(Sort::Newest, newer, older), (Sort::Oldest, older, newer)] {
        save("red.png", "202601180702.09");
        save("red.gif", "202604181742.09");
        let ctx = egui::Context::default();
        let mut v = silent_gallery(&ctx, dir.path());
        v.prefetch = [1, 1];
        gallery_sort(&ctx, &mut v, sort);
        draw(&ctx, &mut v, &[Key::Home]);
        draw(&ctx, &mut v, &[Key::Enter]);
        wait_for_image(&ctx, &mut v);
        draw(&ctx, &mut v, &[Key::I]);
        let check = |v: &mut Viewer, expected: &str| {
            let deadline = Instant::now() + Duration::from_secs(3);
            loop {
                let frame = draw_at(&ctx, v, &[], egui::vec2(320., 256.));
                if frame.shapes.iter().any(|s| {
                    matches!(&s.shape,
                    egui::Shape::Text(t) if t.galley.text().contains(expected))
                }) {
                    break;
                }
                assert!(
                    Instant::now() < deadline,
                    "missing {expected} for order {sort:?}"
                );
                std::thread::sleep(Duration::from_millis(2));
            }
        };
        check(&mut v, first);
        draw(&ctx, &mut v, &[Key::ArrowRight]);
        check(&mut v, second);
        save(
            if sort == Sort::Newest {
                "red.png"
            } else {
                "red.gif"
            },
            "202607010903.07",
        );
        draw(&ctx, &mut v, &[Key::F5]);
        check(&mut v, "Modified 2026-07-01 09:03:07");
        draw(&ctx, &mut v, &[Key::I]);
        let frame = draw_at(&ctx, &mut v, &[], egui::vec2(320., 256.));
        assert!(!frame.shapes.iter().any(|s| matches!(&s.shape,
            egui::Shape::Text(t) if t.galley.text().contains("Modified"))));
    }
}

#[cfg(any(target_os = "macos", feature = "video"))]
#[test]
#[ignore = "requires libmpv and synthetic PUREVIEWER_TEST_CLIPS/bars.webm"]
fn video_file_info_follows_the_open_clip_across_pause_navigation_and_refresh() {
    if !crate::video::test_process(true) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let clip = dir.path().join("bars.webm");
    let photo = dir.path().join("photo.png");
    let fixtures = PathBuf::from(std::env::var_os("PUREVIEWER_TEST_CLIPS").unwrap());
    std::fs::copy(fixtures.join("bars.webm"), &clip).unwrap();
    std::fs::copy("tests/images/red.png", &photo).unwrap();
    set_local_mtime(&photo, "202601180702.09");
    set_local_mtime(&clip, "202604181742.09");
    let video_date = "Modified 2026-04-18 17:42:09";
    let photo_date = "Modified 2026-01-18 07:02:09";
    let ctx = egui::Context::default();
    let check = |v: &mut Viewer, expected: &str| {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let frame = draw_at(&ctx, v, &[], egui::vec2(1024., 512.));
            assert!(!v.loader.showing_error());
            if frame.shapes.iter().any(|s| {
                matches!(&s.shape,
                    egui::Shape::Text(t) if t.galley.text().contains(expected)
                        && (expected == photo_date || t.galley.text().contains("160 × 90"))
                )
            }) {
                return;
            }
            assert!(Instant::now() < deadline, "missing {expected}");
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    let mut v = viewer(&ctx, None);
    v.session = Ok(Some(session::Session::single_file(clip.clone())));
    wait_for_image(&ctx, &mut v);
    draw(&ctx, &mut v, &[Key::I]);
    check(&mut v, video_date);
    draw(&ctx, &mut v, &[Key::Space]);
    check(&mut v, video_date);
    draw(&ctx, &mut v, &[Key::I]);
    let hidden = draw_at(&ctx, &mut v, &[], egui::vec2(1024., 512.));
    assert!(!hidden.shapes.iter().any(|s| matches!(&s.shape,
        egui::Shape::Text(t) if t.galley.text().contains("Modified"))));
    drop(v);

    for sort in menu::SORTS {
        let mut v = silent_gallery(&ctx, dir.path());
        gallery_sort(&ctx, &mut v, sort);
        draw(&ctx, &mut v, &[Key::Home]);
        draw(&ctx, &mut v, &[Key::Enter]);
        wait_for_image(&ctx, &mut v);
        draw(&ctx, &mut v, &[Key::I]);
        let video_first = match sort {
            Sort::Newest => true,
            Sort::Oldest => false,
            _ => gallery_session(&v).current() == clip,
        };
        check(&mut v, if video_first { video_date } else { photo_date });
        draw(&ctx, &mut v, &[Key::ArrowRight]);
        check(&mut v, if video_first { photo_date } else { video_date });
        if sort == Sort::Oldest {
            set_local_mtime(&clip, "202607010903.07");
            draw(&ctx, &mut v, &[Key::F5]);
            check(&mut v, "Modified 2026-07-01 09:03:07");
            set_local_mtime(&clip, "202604181742.09");
        }
    }
}

#[test]
fn f5_reloads_silently_replaced_gallery_pixels() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("photo.png");
    image::RgbImage::new(37, 37).save(&path).unwrap();
    let ctx = egui::Context::default();
    let mut v = silent_gallery(&ctx, dir.path());
    wait_for_gallery_texture(&ctx, &mut v, 37);
    image::RgbImage::new(79, 79).save(&path).unwrap();
    draw(&ctx, &mut v, &[Key::F5]);
    wait_for_gallery_texture(&ctx, &mut v, 79);
}

#[test]
fn unavailable_folder_keeps_the_gallery_and_a_refresh_retry_clears_the_warning() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("folder");
    let detached = dir.path().join("detached");
    std::fs::create_dir(&root).unwrap();
    image::RgbImage::new(37, 37)
        .save(root.join("photo.png"))
        .unwrap();
    let ctx = egui::Context::default();
    ctx.global_style_mut(|s| s.animation_time = 0.);
    let mut v = silent_gallery(&ctx, &root);
    v.show_file_info = true;
    wait_for_gallery_texture(&ctx, &mut v, 37);
    std::fs::rename(&root, &detached).unwrap();
    let window = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(128., 240.));
    let refresh = |v: &mut Viewer, count: &str, unavailable: bool| {
        // The combined retry message can come and go during the F5 frame.
        draw_at(&ctx, v, &[Key::F5], window.size());
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            let frame = draw_at(&ctx, v, &[], window.size());
            let visible = |label: &str| {
                frame.shapes.iter().any(|s| {
                    matches!(&s.shape, egui::Shape::Text(t)
                        if t.galley.text() == label
                            && (label != count || (t.pos.x < 24. && (40. ..64.).contains(&t.pos.y)))
                            && window.contains_rect(t.visual_bounding_rect()))
                })
            };
            let warning_matches = if unavailable {
                visible("Folder unavailable") && visible("Refresh")
            } else {
                !shows(&frame, "Folder unavailable")
            };
            if visible(count) && warning_matches {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "expected visible {count} with folder unavailable = {unavailable}"
            );
            std::thread::sleep(Duration::from_millis(2));
        }
    };
    refresh(&mut v, "1 of 1", true);
    std::fs::rename(&detached, &root).unwrap();
    image::RgbImage::new(79, 79)
        .save(root.join("new.png"))
        .unwrap();
    refresh(&mut v, "1 of 2", false);
}

#[test]
fn folder_order_inserts_a_missed_page_on_refresh_without_moving_the_highlight() {
    let dir = tempfile::tempdir().unwrap();
    let save = |name| {
        std::fs::copy("tests/images/red.png", dir.path().join(name)).unwrap();
    };
    save("page10.png");
    save("page1.png");
    let ctx = egui::Context::default();
    let mut v = silent_gallery(&ctx, dir.path());
    gallery_sort(&ctx, &mut v, Sort::Folder);
    draw(&ctx, &mut v, &[Key::End]);
    save("page2.png");
    draw(&ctx, &mut v, &[Key::F5]);
    let deadline = Instant::now() + Duration::from_secs(3);
    while gallery_session(&v).len() != 3 {
        draw(&ctx, &mut v, &[]);
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(2));
    }
    let session = v.session.unwrap().unwrap();
    assert_eq!(session.image(0), dir.path().join("page1.png"));
    assert_eq!(session.image(1), dir.path().join("page2.png"));
    assert_eq!(session.index(), 2);
    assert_eq!(session.current(), dir.path().join("page10.png"));
}

#[test]
fn refresh_keeps_navigation_available_and_preserves_the_new_highlight_after_sorting() {
    let dir = tempfile::tempdir().unwrap();
    let save = |name| {
        std::fs::copy("tests/images/red.png", dir.path().join(name)).unwrap();
    };
    save("b.png");
    save("c.png");
    let ctx = egui::Context::default();
    let mut v = silent_gallery(&ctx, dir.path());
    v.show_file_info = true;
    gallery_page(&ctx, &mut v, 0.);
    gallery_sort(&ctx, &mut v, Sort::Name);
    save("a.png");
    let size = egui::vec2(1024., 768.);
    let first = draw_at(&ctx, &mut v, &[Key::F5, Key::End], size);
    assert!(shows(&first, "2 of 2"));
    assert!(!shows(&first, "Refreshing…"));
    let deadline = Instant::now() + Duration::from_secs(3);
    while !shows(&draw_at(&ctx, &mut v, &[], size), "3 of 3") {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(2));
    }
    draw(&ctx, &mut v, &[Key::Enter]);
    wait_for_image(&ctx, &mut v);
    assert!(shows(&draw_at(&ctx, &mut v, &[], size), "3 of 3"));
    save("aa.png");
    draw(&ctx, &mut v, &[Key::F5]);
    let deadline = Instant::now() + Duration::from_secs(3);
    while !shows(&draw_at(&ctx, &mut v, &[], size), "4 of 4") {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(!v.gallery.visible);
    let session = v.session.unwrap().unwrap();
    assert_eq!(session.current(), dir.path().join("c.png"));
    assert_eq!(session.image(0), dir.path().join("a.png"));
}

#[test]
fn switching_folders_discards_refresh_results_held_for_the_open_menu() {
    let dir = tempfile::tempdir().unwrap();
    let new_dir = tempfile::tempdir().unwrap();
    let replacement = new_dir.path().join("replacement.png");
    let original = dir.path().join("original.png");
    std::fs::copy("tests/images/red.png", &original).unwrap();
    image::RgbImage::new(37, 37).save(&replacement).unwrap();
    let ctx = egui::Context::default();
    let mut v = silent_gallery(&ctx, dir.path());
    v.show_file_info = true;
    gallery_page(&ctx, &mut v, 0.);
    std::fs::remove_file(original).unwrap();
    draw(&ctx, &mut v, &[Key::F5]);
    context_menu(&ctx, &mut v);
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let frame = draw_at(&ctx, &mut v, &[], egui::vec2(1024., 768.));
        if shows(&frame, "Refreshing…") {
            assert!(!shows(&frame, "1 of 1"));
            assert!(
                frame
                    .shapes
                    .iter()
                    .any(|s| matches!(&s.shape,egui::Shape::Text(t)
                if t.galley.text()=="Refreshing…" && t.pos.x<24. && t.pos.y<24.))
            );
            break;
        }
        assert!(shows(&frame, "1 of 1"));
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(2));
    }
    ctx.test_ui(
        egui::RawInput {
            dropped_files: vec![session::dropped(new_dir.path().to_owned())],
            ..Default::default()
        },
        |ui| v.draw(ui, None),
    );
    wait_for_gallery_texture(&ctx, &mut v, 37);
    let frame = draw_at(&ctx, &mut v, &[], egui::vec2(1024., 768.));
    assert!(!shows(&frame, "Refreshing…"));
    assert!(!shows(&frame, "Refresh"));
    assert_eq!(v.session.unwrap().unwrap().current(), replacement);
}

#[test]
fn overlapping_refreshes_keep_a_large_gallery_stable_under_the_menu_and_include_a_late_save() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source.png");
    std::fs::copy("tests/images/red.png", &source).unwrap();
    let save = |n| std::fs::hard_link(&source, dir.path().join(format!("{n}.png"))).unwrap();
    for n in 0..4096 {
        save(n);
    }
    let ctx = egui::Context::default();
    let mut v = silent_gallery(&ctx, dir.path());
    v.show_file_info = true;
    let size = egui::vec2(512., 256.);
    assert!(shows(&draw_at(&ctx, &mut v, &[], size), "1 of 4,097"));
    for n in 4096..4696 {
        save(n);
    }
    draw(&ctx, &mut v, &[Key::F5, Key::End]);
    context_menu(&ctx, &mut v);
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let frame = draw_at(&ctx, &mut v, &[], size);
        assert!(shows(&frame, "Refresh"));
        let session = v.session.as_ref().unwrap().as_ref().unwrap();
        assert_eq!((session.index(), session.len()), (4096, 4097));
        if shows(&frame, "Refreshing… 4,697 checks") {
            break;
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(2));
    }

    draw(&ctx, &mut v, &[Key::Escape]);
    while v.session.as_ref().unwrap().as_ref().unwrap().len() == 4097 {
        draw(&ctx, &mut v, &[]);
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(2));
    }
    // The first listing is complete, but more of its results are still queued.
    assert!(v.session.as_ref().unwrap().as_ref().unwrap().len() < 4697);
    save(4696);
    draw(&ctx, &mut v, &[Key::F5, Key::Home]);
    while !shows(&draw_at(&ctx, &mut v, &[], size), "1 of 4,698") {
        assert!(Instant::now() < deadline, "late save missing after refresh");
        std::thread::sleep(Duration::from_millis(2));
    }
    draw(&ctx, &mut v, &[Key::End]);
    assert_eq!(
        v.session.unwrap().unwrap().current(),
        dir.path().join("4696.png")
    );
}

pub(super) fn hard_refresh(ctx: &egui::Context, v: &mut Viewer) -> crate::test_ui::TestOutput {
    #[cfg(target_os = "macos")]
    let (key, modifiers) = (
        Key::R,
        egui::Modifiers::MAC_CMD | egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
    );
    #[cfg(not(target_os = "macos"))]
    let (key, modifiers) = (Key::F5, egui::Modifiers::CTRL | egui::Modifiers::COMMAND);
    ctx.test_ui(
        egui::RawInput {
            events: [true, false]
                .map(|pressed| Event::Key {
                    key,
                    pressed,
                    physical_key: None,
                    repeat: false,
                    modifiers,
                })
                .into(),
            ..Default::default()
        },
        |ui| v.draw(ui, None),
    )
}

#[test]
fn only_hard_refresh_reloads_the_visible_unchanged_thumbnail_in_a_large_gallery() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("photo.png");
    image::RgbImage::new(37, 37).save(&path).unwrap();
    for i in 0..1024 {
        std::fs::hard_link(&path, dir.path().join(format!("{i}.png"))).unwrap();
    }
    let ctx = egui::Context::default();
    let mut v = silent_gallery(&ctx, dir.path());
    let size = egui::Vec2::splat(256.);
    draw_at(&ctx, &mut v, &[Key::End], size);
    let original = wait_for_gallery_texture(&ctx, &mut v, 37);
    draw_at(&ctx, &mut v, &[Key::F5], size);
    let deadline = Instant::now() + Duration::from_secs(3);
    while v.opening.refreshing() {
        let frame = gallery_page(&ctx, &mut v, 0.);
        assert!(!frame.textures_delta.free.contains(&original));
        assert!(Instant::now() < deadline);
    }
    hard_refresh(&ctx, &mut v);
    let mut uploads = Vec::new();
    while uploads.is_empty() || v.opening.refreshing() {
        let frame = gallery_page(&ctx, &mut v, 0.);
        uploads.extend(
            frame
                .uploads()
                .filter(|(_, delta)| delta.image.resolution() == [37, 37])
                .map(|(id, _)| id),
        );
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(v.session.unwrap().unwrap().index(), 1024);
    assert!(!uploads.contains(&original));
    // The one visible cell may be retried if the watch catches up during a read.
    assert!(uploads.len() <= 2);
}

#[test]
fn hard_refresh_renews_a_silent_watch_even_when_the_folder_is_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let mut v = silent_gallery(&ctx, dir.path());
    hard_refresh(&ctx, &mut v);
    let deadline = Instant::now() + Duration::from_secs(5);
    while v.opening.refreshing() {
        draw(&ctx, &mut v, &[]);
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(2));
    }
    image::RgbImage::new(54, 54)
        .save(dir.path().join("later.png"))
        .unwrap();
    wait_for_gallery_texture(&ctx, &mut v, 54);
}

#[test]
fn hard_refresh_reloads_the_open_explicit_file_in_a_mixed_selection_without_rotating() {
    check_explicit_reload("outside.png");
}

#[test]
fn hard_refresh_reloads_a_hidden_explicit_file_without_adding_it_to_the_folder() {
    check_explicit_reload("watched/.private.png");
}

fn check_explicit_reload(relative: &str) {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("watched");
    std::fs::create_dir(&folder).unwrap();
    image::RgbImage::new(31, 31)
        .save(folder.join("visible.png"))
        .unwrap();
    let explicit = dir.path().join(relative);
    image::RgbImage::new(37, 19).save(&explicit).unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.session = Ok(None);
    v.startup = Some(OpenPaths::new(
        explicit.clone(),
        vec![folder],
        Depth::Shallow,
    ));
    wait_for_image(&ctx, &mut v);
    let deadline = Instant::now() + Duration::from_secs(5);
    while v.opening.started_at().is_some() {
        draw(&ctx, &mut v, &[]);
        assert!(Instant::now() < deadline);
    }
    // A fast decode can upload the replacement on the shortcut frame itself.
    let mut frame = hard_refresh(&ctx, &mut v);
    while !frame
        .uploads()
        .any(|(_, d)| d.image.resolution() == [37, 19])
    {
        assert!(Instant::now() < deadline, "no replacement texture");
        std::thread::sleep(Duration::from_millis(2));
        frame = draw_at(&ctx, &mut v, &[], egui::vec2(512., 256.));
    }
    let session = v.session.unwrap().unwrap();
    assert_eq!(session.len(), 2);
    assert_eq!(session.current(), explicit);
    assert_eq!(session.rotation(), Default::default());
}

#[test]
fn hard_refresh_ignores_a_stale_decode_ready_on_the_shortcut_frame() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("photo.png");
    image::RgbImage::new(37, 37).save(&path).unwrap();
    let ctx = egui::Context::default();
    let mut v = silent_gallery(&ctx, dir.path());
    let (loader, requests) = loader::controlled();
    v.loader = loader;
    wait_for_gallery_texture(&ctx, &mut v, 37);
    draw(&ctx, &mut v, &[Key::Enter]);
    draw(&ctx, &mut v, &[]);
    let (_, stale) = requests.try_recv().unwrap();
    stale
        .send(Err(loading::LoadError::new(&path, "Superseded")))
        .unwrap();
    hard_refresh(&ctx, &mut v);
    assert!(!v.loader.showing_error());
    let deadline = Instant::now() + Duration::from_secs(5);
    while v.opening.refreshing() {
        draw(&ctx, &mut v, &[]);
        assert!(!v.loader.showing_error());
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(requests.try_recv().unwrap().0, path);
}

#[test]
fn hard_refresh_renews_all_cached_roots_even_when_registration_finishes_mid_scan() {
    let dir = tempfile::tempdir().unwrap();
    let mut roots = Vec::new();
    for edge in 40..52 {
        let root = dir.path().join(edge.to_string());
        std::fs::create_dir(&root).unwrap();
        image::RgbImage::new(edge, edge)
            .save(root.join("photo.png"))
            .unwrap();
        roots.push(root);
    }
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.session = Ok(None);
    v.gallery.visible = true;
    v.startup = Some(OpenPaths::new(roots.remove(0), roots, Depth::Shallow));
    for refresh in [false, true] {
        if refresh {
            hard_refresh(&ctx, &mut v);
        }
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut missing: std::collections::BTreeSet<_> = (40..52).collect();
        while !missing.is_empty() || v.opening.started_at().is_some() {
            let frame = draw_at(&ctx, &mut v, &[], egui::vec2(1280., 1024.));
            for (_, delta) in frame.uploads() {
                missing.remove(&delta.image.resolution()[0]);
            }
            assert!(Instant::now() < deadline, "missing {missing:?}");
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

#[test]
fn hard_refresh_shows_replaced_image_pixels_with_an_unchanged_file_version() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("photo.png");
    image::RgbImage::new(37, 19).save(&path).unwrap();
    let ctx = egui::Context::default();
    let mut v = silent_gallery(&ctx, dir.path());
    let (loader, requests) = loader::controlled();
    v.loader = loader;
    wait_for_gallery_texture(&ctx, &mut v, 19);
    draw(&ctx, &mut v, &[Key::Enter]);
    draw(&ctx, &mut v, &[]);
    // Model a mount that has new bytes but still reports the cached version.
    let version = loading::SourceVersion::read(&path).unwrap();
    let publish = |width| {
        let (file, finish) = requests.try_recv().unwrap();
        assert_eq!(file, path);
        finish
            .send(Ok((
                egui::ColorImage::filled([width, 19], Color32::RED),
                memory::Budget::new(1 << 20).reserve(1 << 20).unwrap(),
                loading::ImageMetadata {
                    version: Some(version),
                    ..Default::default()
                },
            )))
            .unwrap();
    };
    publish(23);
    wait_for_image(&ctx, &mut v);
    hard_refresh(&ctx, &mut v);
    let deadline = Instant::now() + Duration::from_secs(5);
    while v.loader.showing_image() {
        draw(&ctx, &mut v, &[]);
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(2));
    }
    publish(37);
    let frame = draw_at(&ctx, &mut v, &[], egui::vec2(512., 256.));
    assert!(
        frame
            .uploads()
            .any(|(_, delta)| delta.image.resolution() == [37, 19])
    );
    assert_eq!(v.session.unwrap().unwrap().rotation(), Default::default());
}

#[test]
fn recursive_snapshot_keeps_position_and_refresh_in_place_during_f5() {
    fn labels(frame: &crate::test_ui::TestOutput) -> Vec<(&str, egui::Pos2)> {
        frame
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some((t.galley.text(), t.pos)),
                _ => None,
            })
            .collect()
    }

    let dir = tempfile::tempdir().unwrap();
    image::RgbImage::new(37, 37)
        .save(dir.path().join("photo.png"))
        .unwrap();
    let ctx = egui::Context::default();
    ctx.global_style_mut(|s| s.animation_time = 0.);
    let mut v = viewer(&ctx, None);
    v.opening.set_watch_budget(0);
    v.session = Ok(None);
    v.show_file_info = true;
    v.gallery.visible = true;
    v.startup = Some(OpenPaths::new(
        dir.path().to_owned(),
        vec![],
        Depth::Recursive,
    ));
    wait_for_gallery_texture(&ctx, &mut v, 37);
    let size = egui::vec2(320., 200.);
    // The thumbnail can arrive while discovery still shows “Loading… 1 image”.
    let deadline = Instant::now() + Duration::from_secs(5);
    let before = loop {
        let frame = draw_at(&ctx, &mut v, &[], size);
        if ["1 of 1", "Snapshot", "Refresh"]
            .iter()
            .all(|label| shows(&frame, label))
        {
            break frame;
        }
        assert!(
            Instant::now() < deadline,
            "gallery did not settle before F5: {:?}",
            labels(&frame)
        );
        std::thread::yield_now();
    };
    let after = draw_at(&ctx, &mut v, &[Key::F5], size);
    let before = labels(&before);
    let after = labels(&after);
    let location = |labels: &[(&str, egui::Pos2)], label: &str| {
        labels
            .iter()
            .find_map(|&(text, pos)| (text == label).then_some(pos))
            .unwrap_or_else(|| panic!("missing {label}; before F5: {before:?}, F5: {after:?}"))
    };
    for label in ["1 of 1", "Snapshot"] {
        assert_eq!(location(&before, label), location(&after, label), "{label}");
    }
    assert_eq!(location(&before, "Refresh"), location(&after, "Checking…"));
}

#[test]
fn keyboard_discloses_scoped_snapshot_reasons_and_clears_after_recovery() {
    use opening::Coverage;
    let ctx = egui::Context::default();
    ctx.global_style_mut(|s| s.animation_time = 0.);
    let mut v = viewer(&ctx, None);
    v.show_file_info = true;
    v.gallery.visible = true;
    let roots: session::Roots = std::sync::Arc::new(
        [
            (0, "private".into()),
            (1, "direct".into()),
            (3, "backup".into()),
        ]
        .into(),
    );
    v.opening.silent_folders(roots, None);
    v.opening
        .set_coverage(0, Coverage::Snapshot("Folder limit reached"));
    v.opening.set_coverage(3, Coverage::Unavailable);
    let size = egui::vec2(400., 320.);
    let before = draw_at(&ctx, &mut v, &[], size);
    assert!(shows(&before, "2 folders need refresh"));
    draw_at(&ctx, &mut v, &[Key::Tab], size);
    let details = draw_at(&ctx, &mut v, &[Key::Enter], size);
    assert!(v.gallery.visible);
    for line in [
        "Input 1 · Snapshot · Folder limit reached",
        "Input 2 · Watching direct images",
        "Input 4 · Folder unavailable",
        "F5 · Refresh all folders",
    ] {
        assert!(shows(&details, line), "missing {line}");
    }
    v.opening
        .set_coverage(3, Coverage::Watching(Depth::Recursive));
    let partial = draw_at(&ctx, &mut v, &[], size);
    assert!(shows(&partial, "1 folder needs refresh"));
    assert!(shows(&partial, "Input 4 · Watching subfolders"));
    v.opening
        .set_coverage(0, Coverage::Watching(Depth::Recursive));
    let clear = draw_at(&ctx, &mut v, &[], size);
    assert!(!shows(&clear, "Refresh"));
    assert!(!shows(&clear, "1 folder needs refresh"));
}

pub(super) fn panel_rect(out: &crate::test_ui::TestOutput) -> egui::Rect {
    let overlay = crate::appearance::overlay(&egui::Visuals::dark());
    out.shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Rect(r)
                if r.corner_radius == overlay.corner_radius
                    && r.fill == overlay.fill
                    && r.stroke.color == overlay.stroke.color =>
            {
                Some(r.rect)
            }
            _ => None,
        })
        .expect("shared status panel")
}

#[test]
fn narrow_gallery_refresh_click_stays_below_search_and_does_not_open_a_cell() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    ctx.set_pixels_per_point(2.);
    let mut v = viewer(&ctx, None);
    v.gallery.visible = true;
    v.show_file_info = true;
    let mut roots: session::Roots = std::sync::Arc::new([(0, dir.path().to_owned())].into());
    std::sync::Arc::get_mut(&mut roots).unwrap().options.depth = Depth::Limited(1);
    v.opening.silent_folders(roots, None);
    let size = egui::vec2(210., 220.);
    draw_at(&ctx, &mut v, &[Key::Slash], size);
    for _ in 0..15 {
        draw_at(&ctx, &mut v, &[], size);
    }
    let before = draw_at(&ctx, &mut v, &[], size);
    let text = |label: &str| {
        before
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == label => Some(t.visual_bounding_rect()),
                _ => None,
            })
            .unwrap_or_else(|| panic!("missing {label}"))
    };
    let panel = panel_rect(&before);
    assert!(ctx.content_rect().contains_rect(panel));
    assert!(panel.top() > text("Search filenames").bottom());
    for label in ["1 of 4", "Snapshot", "Refresh"] {
        assert!(panel.contains_rect(text(label)));
    }
    let pos = text("Refresh").center();
    let mut events = vec![Event::PointerMoved(pos)];
    events.extend([true, false].map(|pressed| Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    }));
    let after = ctx.test_ui(
        egui::RawInput {
            events,
            ..Default::default()
        },
        |ui| v.draw(ui, None),
    );
    assert!(shows(&after, "Checking…"));
    assert_eq!(panel_rect(&after), panel);
    assert!(v.gallery.visible);
    assert!(v.opening.refreshing());
}

#[test]
fn checking_keeps_the_shared_panel_in_place_when_loading_finishes() {
    let ctx = egui::Context::default();
    ctx.global_style_mut(|s| s.animation_time = 0.);
    let mut v = viewer(&ctx, None);
    v.gallery.visible = true;
    v.gallery.snapshot = true;
    let roots: session::Roots = std::sync::Arc::new([(0, "input".into())].into());
    v.opening.silent_folders(roots, None);
    v.opening
        .set_coverage(0, opening::Coverage::Snapshot("Folder updates interrupted"));
    let mut frame = |loading: bool, checking: bool| {
        ctx.test_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(180., 160.),
                )),
                ..Default::default()
            },
            |ui| {
                v.gallery.begin_frame(ui.ctx());
                if loading {
                    v.gallery.waiting(ui.ctx(), 178, None);
                }
                v.gallery.snapshot_panel(
                    ui,
                    v.opening.folder_status().unwrap(),
                    checking,
                    &v.shortcuts,
                );
            },
        )
    };
    let before = frame(true, false);
    let after = frame(false, true);
    assert!(shows(&before, "Loading… 178 images"));
    assert!(shows(&after, "Checking…"));
    assert_eq!(panel_rect(&before), panel_rect(&after));
}

#[test]
fn keyboard_retry_in_image_view_returns_to_snapshot_after_a_folder_reconnects() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("tree");
    let detached = dir.path().join("detached");
    std::fs::create_dir(&root).unwrap();
    image::RgbImage::new(37, 37)
        .save(root.join("photo.png"))
        .unwrap();
    let ctx = egui::Context::default();
    ctx.global_style_mut(|s| s.animation_time = 0.);
    let mut v = viewer(&ctx, None);
    v.opening.set_watch_budget(0);
    v.show_file_info = true;
    v.session = Ok(None);
    v.startup = Some(OpenPaths::new(root.clone(), vec![], Depth::Limited(2)));
    wait_for_gallery_texture(&ctx, &mut v, 37);
    draw(&ctx, &mut v, &[Key::Enter]);
    wait_for_image(&ctx, &mut v);
    let size = egui::vec2(320., 200.);
    let before = draw_at(&ctx, &mut v, &[], size);
    assert!(shows(&before, "Snapshot"));
    std::fs::rename(&root, &detached).unwrap();
    draw_at(&ctx, &mut v, &[Key::F5], size);
    let finish = |v: &mut Viewer| {
        let deadline = Instant::now() + Duration::from_secs(3);
        while v.opening.refreshing() {
            draw_at(&ctx, v, &[], size);
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(2));
        }
        draw_at(&ctx, v, &[], size)
    };
    let failed = finish(&mut v);
    assert!(shows(&failed, "Folder unavailable"));
    assert!(failed.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()=="Folder unavailable" && t.galley.rows.len()==2)));
    assert_eq!(panel_rect(&failed).width(), panel_rect(&before).width());
    std::fs::rename(&detached, &root).unwrap();
    for _ in 0..2 {
        draw_at(&ctx, &mut v, &[Key::Tab], size);
    }
    let retry = draw_at(&ctx, &mut v, &[Key::Enter], size);
    assert!(shows(&retry, "Checking…"));
    assert_eq!(panel_rect(&failed), panel_rect(&retry));
    let after = finish(&mut v);
    assert!(shows(&after, "Snapshot"));
    assert!(!v.gallery.visible);
    assert_eq!(panel_rect(&before), panel_rect(&after));
}

#[test]
fn focused_status_keeps_hard_refresh_available() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let mut v = silent_gallery(&ctx, dir.path());
    v.show_file_info = true;
    v.opening
        .set_coverage(0, opening::Coverage::Snapshot("Notifications unavailable"));
    draw(&ctx, &mut v, &[]);
    draw(&ctx, &mut v, &[Key::Tab]);
    hard_refresh(&ctx, &mut v);
    assert!(v.opening.refreshing());
}

#[test]
fn wheel_over_status_details_does_not_scroll_the_gallery() {
    let ctx = egui::Context::default();
    ctx.global_style_mut(|s| s.animation_time = 0.);
    let mut v = viewer(&ctx, None);
    v.show_file_info = true;
    v.gallery.visible = true;
    let roots: session::Roots =
        std::sync::Arc::new(std::array::from_fn::<_, 20, _>(|i| (i, "input".into())).into());
    v.opening.silent_folders(roots, None);
    v.opening
        .set_coverage(0, opening::Coverage::Snapshot("Folder limit reached"));
    let size = egui::vec2(320., 200.);
    draw_at(&ctx, &mut v, &[], size);
    draw_at(&ctx, &mut v, &[Key::Tab], size);
    let before = draw_at(&ctx, &mut v, &[Key::Enter], size);
    let pos = panel_rect(&before).center();
    let after = ctx.test_ui(
        egui::RawInput {
            events: vec![
                Event::PointerMoved(pos),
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
    assert_eq!(outline(&after), outline(&before));
}

#[test]
fn checking_ignores_focused_refresh_presses_and_key_repeats() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.show_file_info = true;
    v.gallery.visible = true;
    let roots: session::Roots = std::sync::Arc::new([(0, "input".into())].into());
    v.opening.silent_folders(roots, None);
    v.opening
        .set_coverage(0, opening::Coverage::Snapshot("System watch limit reached"));
    for keys in [&[][..], &[Key::Tab], &[Key::Tab]] {
        draw(&ctx, &mut v, keys);
    }
    for (checking, repeat) in [(true, false), (false, true), (false, false)] {
        let mut requested = false;
        let input = egui::RawInput {
            events: [true, false]
                .into_iter()
                .take(if checking { 1 } else { 2 })
                .map(|pressed| Event::Key {
                    key: Key::Enter,
                    physical_key: None,
                    pressed,
                    repeat: repeat && pressed,
                    modifiers: Default::default(),
                })
                .collect(),
            ..Default::default()
        };
        ctx.test_ui(input, |ui| {
            requested |= v.gallery.panel_input(ui.ctx(), checking);
            v.gallery.begin_frame(ui.ctx());
            requested |= v.gallery.snapshot_panel(
                ui,
                v.opening.folder_status().unwrap(),
                checking,
                &v.shortcuts,
            );
        });
        assert_eq!(requested, !checking && !repeat);
    }
}

#[test]
fn short_gallery_keeps_refresh_reachable_below_search() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.gallery.visible = true;
    v.show_file_info = true;
    let roots: session::Roots = std::sync::Arc::new([(0, "input".into())].into());
    v.opening.silent_folders(roots, None);
    v.opening
        .set_coverage(0, opening::Coverage::Snapshot("Notifications unavailable"));
    let size = egui::vec2(180., 120.);
    draw_at(&ctx, &mut v, &[Key::Slash], size);
    for _ in 0..15 {
        draw_at(&ctx, &mut v, &[], size);
    }
    let before = draw_at(&ctx, &mut v, &[], size);
    let panel = panel_rect(&before);
    assert!(ctx.content_rect().contains_rect(panel), "{panel:?}");
    assert!(shows(&before, "Refresh"));
    v.opening.set_coverage(0, opening::Coverage::Unavailable);
    assert_eq!(panel_rect(&draw_at(&ctx, &mut v, &[], size)), panel);
    // Leave room for Refresh alone below the single-line search bar.
    let wide = egui::vec2(260., 106.);
    let unavailable = draw_at(&ctx, &mut v, &[], wide);
    v.opening
        .set_coverage(0, opening::Coverage::Snapshot("Notifications unavailable"));
    assert_eq!(
        panel_rect(&draw_at(&ctx, &mut v, &[], wide)),
        panel_rect(&unavailable)
    );
    let tiny = egui::vec2(180., 85.);
    draw_at(&ctx, &mut v, &[], tiny);
    // Keep the gallery's search bounds but isolate the panel from thumbnail wakeups.
    let panel_ctx = egui::Context::default();
    let mut hidden = || {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, tiny)),
            ..Default::default()
        };
        panel_ctx.test_ui(input, |ui| {
            v.gallery.panel_input(ui.ctx(), false);
            v.gallery.begin_frame(ui.ctx());
            v.gallery
                .snapshot_panel(ui, v.opening.folder_status().unwrap(), false, &v.shortcuts);
        })
    };
    for _ in 0..4 {
        hidden();
    }
    assert_eq!(
        hidden().viewport_output[&egui::ViewportId::ROOT].repaint_delay,
        Duration::MAX
    );
}

#[test]
fn expanded_status_keeps_height_when_one_input_becomes_unavailable_mid_check() {
    let ctx = egui::Context::default();
    ctx.global_style_mut(|s| s.animation_time = 0.);
    let mut v = viewer(&ctx, None);
    v.show_file_info = true;
    v.gallery.visible = true;
    let roots: session::Roots =
        std::sync::Arc::new([(0, "input".into()), (1, "backup".into())].into());
    v.opening.silent_folders(roots, None);
    for input in 0..2 {
        v.opening.set_coverage(
            input,
            opening::Coverage::Snapshot("Notifications unavailable"),
        );
    }
    let size = egui::vec2(260., 480.);
    draw_at(&ctx, &mut v, &[], size);
    draw_at(&ctx, &mut v, &[Key::Tab], size);
    let before = draw_at(&ctx, &mut v, &[Key::Enter], size);
    assert!(shows(
        &before,
        "Input 1 · Snapshot · Notifications unavailable"
    ));
    v.opening.set_coverage(0, opening::Coverage::Unavailable);
    let after = ctx.test_ui(egui::RawInput::default(), |ui| {
        v.gallery.begin_frame(ui.ctx());
        v.gallery
            .snapshot_panel(ui, v.opening.folder_status().unwrap(), true, &v.shortcuts);
    });
    assert!(shows(&after, "Input 1 · Folder unavailable"));
    assert_eq!(panel_rect(&before), panel_rect(&after));
}

#[test]
fn sort_beginning_during_a_check_uses_the_action_slot_without_shifting_the_panel() {
    let ctx = egui::Context::default();
    ctx.global_style_mut(|s| s.animation_time = 0.);
    let mut v = viewer(&ctx, None);
    v.gallery.visible = true;
    v.gallery.snapshot = true;
    let roots: session::Roots = std::sync::Arc::new([(0, "input".into())].into());
    v.opening.silent_folders(roots, None);
    v.opening
        .set_coverage(0, opening::Coverage::Snapshot("Notifications unavailable"));
    let mut frame = |checking| {
        ctx.test_ui(egui::RawInput::default(), |ui| {
            v.gallery.begin_frame(ui.ctx());
            if checking {
                v.gallery.overlay(ui.ctx(), "Sorting… 1 / 20".into());
            }
            v.gallery.snapshot_panel(
                ui,
                v.opening.folder_status().unwrap(),
                checking,
                &v.shortcuts,
            );
        })
    };
    let before = frame(false);
    let after = frame(true);
    assert!(shows(&after, "Sorting…"));
    assert_eq!(panel_rect(&before), panel_rect(&after));
}

#[test]
fn compact_snapshot_only_grows_downward_through_details_and_checking() {
    let ctx = egui::Context::default();
    ctx.global_style_mut(|s| s.animation_time = 0.);
    let mut v = viewer(&ctx, None);
    v.show_file_info = true;
    v.gallery.visible = true;
    let roots: session::Roots = std::sync::Arc::new([(0, "input".into())].into());
    v.opening.silent_folders(roots, None);
    v.opening
        .set_coverage(0, opening::Coverage::Snapshot("Notifications unavailable"));
    let size = egui::vec2(460., 280.);
    let first = draw_at(&ctx, &mut v, &[], size);
    let bounds = panel_rect(&first);
    assert!((165.0..=180.0).contains(&bounds.width()), "{bounds:?}");
    let x = |text: &str| {
        first
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == text => Some(t.visual_bounding_rect()),
                _ => None,
            })
            .unwrap()
    };
    assert!(x("·").left() - x("Snapshot").right() < 27.);
    draw_at(&ctx, &mut v, &[Key::Tab], size);
    let expanded = draw_at(&ctx, &mut v, &[Key::Enter], size);
    assert!(panel_rect(&expanded).height() > bounds.height());
    let checking = draw_at(&ctx, &mut v, &[Key::F5], size);
    v.opening
        .set_coverage(0, opening::Coverage::Snapshot("Folder limit reached"));
    let shorter = draw_at(&ctx, &mut v, &[], size);
    for frame in [&expanded, &checking, &shorter] {
        assert_eq!(panel_rect(frame).width(), bounds.width());
    }
}

#[test]
fn status_slides_and_fades_then_stops_repainting_and_respects_reduced_motion() {
    for reduced in [false, true] {
        let ctx = egui::Context::default();
        if reduced {
            ctx.global_style_mut(|s| s.animation_time = 0.);
        }
        let mut v = viewer(&ctx, None);
        v.gallery.visible = true;
        let roots: session::Roots = std::sync::Arc::new([(0, "input".into())].into());
        v.opening.silent_folders(roots, None);
        v.opening
            .set_coverage(0, opening::Coverage::Snapshot("Folder limit reached"));
        let mut frame = |time, key: Option<Key>| {
            ctx.test_ui(
                egui::RawInput {
                    time: Some(time),
                    events: key
                        .into_iter()
                        .flat_map(|key| {
                            [true, false].map(move |pressed| Event::Key {
                                key,
                                pressed,
                                physical_key: None,
                                repeat: false,
                                modifiers: Default::default(),
                            })
                        })
                        .collect(),
                    ..Default::default()
                },
                |ui| {
                    v.gallery.panel_input(ui.ctx(), false);
                    v.gallery.begin_frame(ui.ctx());
                    v.gallery.snapshot_panel(
                        ui,
                        v.opening.folder_status().unwrap(),
                        false,
                        &v.shortcuts,
                    );
                },
            )
        };
        frame(0., None);
        let half = frame(0.08, None);
        let settled = frame(0.3, None);
        let background = |f: &crate::test_ui::TestOutput| {
            f.shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Rect(r) if r.fill.a() > 0 => Some((r.rect, r.fill.a())),
                    _ => None,
                })
                .unwrap()
        };
        let (mid, alpha) = background(&half);
        let (end, opaque) = background(&settled);
        assert_eq!(mid.width(), end.width());
        assert_eq!(mid.top() < end.top() && alpha < opaque, !reduced);
        frame(0.4, Some(Key::Tab));
        frame(0.5, Some(Key::Enter));
        let opening = frame(0.56, None);
        let open = frame(0.8, None);
        let hint = |f: &crate::test_ui::TestOutput| {
            f.shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == "F5 · Refresh" => {
                        Some((t.pos.y, t.fallback_color.a()))
                    }
                    _ => None,
                })
                .unwrap()
        };
        let (y, a) = hint(&opening);
        let (final_y, final_a) = hint(&open);
        assert_eq!(y < final_y && a < final_a, !reduced);
        let arrow = |f: &crate::test_ui::TestOutput| {
            f.shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Path(p) if p.points.len() == 3 => Some(p.points[2] - p.points[0]),
                    _ => None,
                })
                .unwrap()
        };
        assert_eq!(arrow(&opening).y.abs() > 1., !reduced);
        assert!(arrow(&open).x < 0.);
        assert!(
            opening.shapes.iter().any(
                |s| matches!(&s.shape,egui::Shape::LineSegment{stroke,..} if stroke.width==1.)
            )
        );
        assert_eq!(panel_rect(&open).width(), end.width());
        assert_eq!(
            frame(1., None).viewport_output[&egui::ViewportId::ROOT].repaint_delay,
            Duration::MAX
        );
    }
}

#[test]
fn snapshot_follows_saved_file_info_in_both_views_and_releases_focus_when_hidden() {
    let dir = tempfile::tempdir().unwrap();
    let store = pureviewer::preferences::Store::new(dir.path().join("preferences.toml"));
    let ctx = egui::Context::default();
    ctx.global_style_mut(|s| s.animation_time = 0.);
    let mut v = viewer(&ctx, Some(store.clone()));
    v.gallery.visible = true;
    v.session = Ok(Some(session::Session::single_file(
        "tests/images/red.png".into(),
    )));
    let roots: session::Roots = std::sync::Arc::new([(0, dir.path().to_owned())].into());
    v.opening.silent_folders(roots, None);
    v.opening
        .set_coverage(0, opening::Coverage::Snapshot("Notifications unavailable"));
    let size = egui::vec2(640., 360.);
    let check = |out: &crate::test_ui::TestOutput, visible: bool, gallery: bool| {
        assert_eq!(shows(out, "Snapshot"), visible);
        assert_eq!(shows(out, "Refresh"), visible);
        assert_eq!(shows(out, "1 of 1"), visible);
        if !gallery {
            assert_eq!(
                out.shapes.iter().any(
                    |s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text().contains('×'))
                ),
                visible
            );
        }
    };
    check(&draw_at(&ctx, &mut v, &[], size), false, true);
    check(&draw_at(&ctx, &mut v, &[Key::I], size), true, true);
    assert!(store.read().unwrap().show_file_info);
    draw_at(&ctx, &mut v, &[Key::Tab], size);
    assert!(ctx.egui_wants_keyboard_input());
    check(&draw_at(&ctx, &mut v, &[Key::I], size), false, true);
    assert!(!ctx.egui_wants_keyboard_input());
    click(&ctx, &mut v, 30.);
    assert!(!v.gallery.visible);
    wait_for_image(&ctx, &mut v);
    let enabled = draw_at(&ctx, &mut v, &[Key::I], size);
    assert!(shows(&enabled, "Snapshot"));
    // The image HUD measures its area on first use.
    check(&draw_at(&ctx, &mut v, &[], size), true, false);
    check(&draw_at(&ctx, &mut v, &[Key::I], size), false, false);
    assert!(!store.read().unwrap().show_file_info);
    check(&draw_at(&ctx, &mut v, &[Key::G], size), false, true);
    draw(&ctx, &mut v, &[Key::Slash]);
    check(&draw_at(&ctx, &mut v, &[Key::I], size), false, true);
    assert!(!store.read().unwrap().show_file_info);
}

#[test]
fn delayed_folder_checks_follow_file_info_in_both_views() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.show_file_info = true;
    v.session = Ok(Some(session::Session::single_file(
        "tests/images/red.png".into(),
    )));
    wait_for_image(&ctx, &mut v);
    // More roots than the workers can start during the view switches.
    let roots: session::Roots = std::sync::Arc::new(
        std::array::from_fn::<_, 32, _>(|i| {
            let path = dir.path().join(i.to_string());
            std::fs::create_dir(&path).unwrap();
            std::fs::write(path.join("note.txt"), b"plain text").unwrap();
            (i, path)
        })
        .into(),
    );
    v.opening.silent_folders(roots, None);
    let size = egui::vec2(640., 400.);
    let check = |frame: &crate::test_ui::TestOutput, visible| {
        let labels: Vec<_> = frame
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text().starts_with("Refreshing…") => Some(t),
                _ => None,
            })
            .collect();
        if visible {
            assert_eq!(labels.len(), 1);
            let t = labels[0];
            assert!(t.galley.text().contains("check") && t.pos.x < 24. && t.pos.y < 24.);
        } else {
            assert!(labels.is_empty());
        }
    };
    check(&draw_at(&ctx, &mut v, &[Key::F5], size), false);
    std::thread::sleep(Duration::from_millis(170));
    check(&draw_at(&ctx, &mut v, &[], size), true);
    check(&draw_at(&ctx, &mut v, &[Key::I], size), false);
    draw_at(&ctx, &mut v, &[Key::G], size);
    check(&draw_at(&ctx, &mut v, &[], size), false);
    check(&draw_at(&ctx, &mut v, &[Key::I], size), true);
    assert!(v.opening.refreshing());
}

#[test]
fn empty_recursive_folder_can_toggle_snapshot_before_and_after_removing_the_last_image() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    ctx.global_style_mut(|s| s.animation_time = 0.);
    let mut v = viewer(&ctx, None);
    v.opening.set_watch_budget(0);
    v.session = Ok(None);
    v.startup = Some(OpenPaths::new(
        dir.path().to_owned(),
        vec![],
        Depth::Recursive,
    ));
    let size = egui::vec2(512., 256.);
    let empty = |v: &mut Viewer| {
        let deadline = Instant::now() + Duration::from_secs(3);
        while !shows(
            &draw_at(&ctx, v, &[], size),
            "No supported images in directory",
        ) || v.opening.refreshing()
        {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(2));
        }
    };
    empty(&mut v);
    assert!(shows(&draw_at(&ctx, &mut v, &[Key::I], size), "Snapshot"));
    let path = dir.path().join("photo.png");
    image::RgbImage::new(37, 37).save(&path).unwrap();
    draw(&ctx, &mut v, &[Key::F5]);
    wait_for_gallery_texture(&ctx, &mut v, 37);
    std::fs::remove_file(path).unwrap();
    draw(&ctx, &mut v, &[Key::F5]);
    empty(&mut v);
    assert!(shows(&draw_at(&ctx, &mut v, &[], size), "Snapshot"));
    assert!(!shows(&draw_at(&ctx, &mut v, &[Key::I], size), "Snapshot"));
}

#[test]
fn failed_image_keeps_its_position_until_info_is_hidden() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.session = Ok(Some(session::Session::single_file(
        "tests/images/corrupt.png".into(),
    )));
    let deadline = Instant::now() + Duration::from_secs(3);
    while !v.loader.showing_error() {
        draw(&ctx, &mut v, &[]);
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(2));
    }
    for visible in [true, false] {
        let out = draw_at(&ctx, &mut v, &[Key::I], egui::vec2(640., 360.));
        assert!(shows(&out, "corrupt.png"));
        assert_eq!(shows(&out, "1 of 1"), visible);
    }
}

#[test]
fn customized_thumbnail_activation_bypasses_the_focused_snapshot_control() {
    for tabs in [2, 1] {
        let dir = tempfile::tempdir().unwrap();
        std::fs::copy("tests/images/red.png", dir.path().join("photo.png")).unwrap();
        let ctx = egui::Context::default();
        let mut v = silent_gallery(&ctx, dir.path());
        v.show_file_info = true;
        v.opening
            .set_coverage(0, opening::Coverage::Snapshot("Notifications unavailable"));
        let path = dir.path().join("preferences.toml");
        std::fs::write(&path, "[shortcuts]\nopen_thumbnail = ['N']").unwrap();
        v.shortcuts = pureviewer::preferences::Store::new(path)
            .read()
            .unwrap()
            .shortcuts;
        draw(&ctx, &mut v, &[]);
        for _ in 0..tabs {
            draw(&ctx, &mut v, &[Key::Tab]);
        }
        assert!(gallery::status_focused(&ctx));
        let out = draw_at(&ctx, &mut v, &[Key::N], egui::vec2(512., 256.));
        assert!(!shows(&out, "Notifications unavailable"));
        assert!(!shows(&out, "Checking…"));
        assert!(!v.gallery.visible);
        assert!(!v.opening.refreshing());
    }
}
