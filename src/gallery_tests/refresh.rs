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
    draw(&ctx, &mut v, &[Key::Enter]);
    wait_for_gallery_texture(&ctx, &mut v, 37);
    draw(&ctx, &mut v, &[Key::Enter]);
    wait_for_image(&ctx, &mut v);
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

fn wait_for_image(ctx: &egui::Context, v: &mut Viewer) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !v.loader.showing_image() {
        draw(ctx, v, &[]);
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(2));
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
    let mut v = silent_gallery(&ctx, &root);
    v.show_file_info = true;
    wait_for_gallery_texture(&ctx, &mut v, 37);
    std::fs::rename(&root, &detached).unwrap();
    draw(&ctx, &mut v, &[Key::F5]);
    let window = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(128., 240.));
    let wait = |v: &mut Viewer, expected: &str| {
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            let frame = draw_at(&ctx, v, &[], window.size());
            if frame.shapes.iter().any(|s| {
                matches!(&s.shape, egui::Shape::Text(t)
                if t.galley.text()==expected && t.pos.x < 24. && t.pos.y < 24. &&
                    window.contains_rect(t.visual_bounding_rect()))
            }) {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "missing visible status {expected}"
            );
            std::thread::sleep(Duration::from_millis(2));
        }
    };
    wait(&mut v, "1 of 1\nFolder unavailable. Refresh to retry.");
    std::fs::rename(&detached, &root).unwrap();
    image::RgbImage::new(79, 79)
        .save(root.join("new.png"))
        .unwrap();
    draw(&ctx, &mut v, &[Key::F5]);
    wait(&mut v, "1 of 2");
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
    gallery_sort(&ctx, &mut v, 1);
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
        if shows(&frame, "Refreshing…") {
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
