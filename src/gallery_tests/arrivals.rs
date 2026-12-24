use super::*;
use std::time::Duration;

fn wait_for(ctx: &egui::Context, v: &mut Viewer, count: usize) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        gallery_page(ctx, v, 0.);
        if matches!(&v.session, Ok(Some(s)) if s.len() == count) {
            break;
        }
        assert!(Instant::now() < deadline, "waiting for {count} cells");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn empty_folder_shows_new_screenshots_and_follows_the_top_until_browsing() {
    let root = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.session = Ok(None);
    v.startup = Some(
        OpenPaths::new(root.path().to_owned(), vec![], Depth::Shallow).sorted(Some(Sort::Name)),
    );
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let frame = gallery_page(&ctx, &mut v, 0.);
        if v.opening.started_at().is_none() {
            assert!(
                frame
                    .shapes
                    .iter()
                    .any(|s| matches!(&s.shape, egui::Shape::Text(t)
                if t.galley.text() == "No supported images in directory"))
            );
            break;
        }
        assert!(Instant::now() < deadline);
    }
    let save = |v: &mut Viewer, name: &str, count| {
        let path = root.path().join(name);
        let tmp = root.path().join(".tmp");
        std::fs::copy("tests/images/red.png", &tmp).unwrap();
        std::fs::rename(tmp, &path).unwrap();
        wait_for(&ctx, v, count);
        assert!(v.gallery.visible);
        v.session
            .as_ref()
            .unwrap()
            .as_ref()
            .unwrap()
            .current()
            .to_owned()
    };
    let ten = root.path().join("10.PNG");
    assert_eq!(save(&mut v, "10.PNG", 1), ten);
    assert_eq!(save(&mut v, "2.png", 2), root.path().join("2.png"));
    draw(&ctx, &mut v, &[Key::End]);
    assert_eq!(save(&mut v, "1.png", 3), ten);
    draw(&ctx, &mut v, &[Key::Home]);
    assert_eq!(save(&mut v, "0.png", 4), root.path().join("0.png"));
}

fn watched_gallery(
    ctx: &egui::Context,
    first: PathBuf,
) -> (Viewer, std::sync::mpsc::SyncSender<crate::watch::Change>) {
    let mut v = viewer(ctx, None);
    v.gallery.visible = true;
    v.session = Ok(Some(session::Session::first_arrival(first, Sort::Original)));
    let send = v.opening.synthetic_arrivals();
    (v, send)
}

#[test]
fn queued_arrivals_wait_for_mouse_up_and_keep_the_pressed_image_open() {
    let ctx = egui::Context::default();
    let first = PathBuf::from("tests/images/red.png");
    let (mut v, send) = watched_gallery(&ctx, first.clone());
    gallery_page(&ctx, &mut v, 0.);
    let pointer = |v: &mut Viewer, pressed| {
        let input = egui::RawInput {
            events: vec![Event::PointerButton {
                pos: egui::pos2(45., 45.),
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            }],
            ..Default::default()
        };
        ctx.test_ui(input, |ui| v.draw(ui, None));
    };
    send.send(first.clone().into()).unwrap();
    send.send("tests/images/corners-rotate.png".into()).unwrap();
    pointer(&mut v, true);
    draw_at(&ctx, &mut v, &[], egui::Vec2::splat(256.));
    assert_eq!(v.session.as_ref().unwrap().as_ref().unwrap().len(), 1);
    pointer(&mut v, false);
    assert!(!v.gallery.visible);
    wait_for(&ctx, &mut v, 2);
    assert_eq!(v.session.unwrap().unwrap().current(), first);
}

#[test]
fn a_paused_save_recovers_its_thumbnail_even_without_another_hint() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("partial.png");
    let complete = dir.path().join(".complete");
    image::RgbImage::new(72, 72)
        .save_with_format(&complete, image::ImageFormat::Png)
        .unwrap();
    std::fs::write(&file, &std::fs::read(&complete).unwrap()[..32]).unwrap();
    let ctx = egui::Context::default();
    let (mut v, send) = watched_gallery(&ctx, dir.path().join("earlier.png"));
    send.send(file.clone().into()).unwrap();
    draw_at(&ctx, &mut v, &[Key::End], egui::Vec2::splat(256.));
    wait_for(&ctx, &mut v, 2);
    draw_at(&ctx, &mut v, &[Key::End], egui::Vec2::splat(256.));
    let pause = Instant::now() + Duration::from_millis(420);
    while Instant::now() < pause {
        gallery_page(&ctx, &mut v, 0.);
        std::thread::sleep(Duration::from_millis(5));
    }
    std::fs::copy(complete, &file).unwrap();
    wait_for_gallery_texture(&ctx, &mut v, 72);
    assert_eq!(v.session.unwrap().unwrap().current(), file);
}

#[test]
fn replacing_a_loaded_thumbnail_retires_its_pixels_and_draws_the_new_size() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("photo.png");
    image::RgbImage::new(37, 37).save(&path).unwrap();
    let ctx = egui::Context::default();
    let (mut v, send) = watched_gallery(&ctx, path.clone());
    let old = wait_for_gallery_texture(&ctx, &mut v, 37);
    image::RgbImage::new(63, 63).save(&path).unwrap();
    send.send(path.into()).unwrap();
    let out = gallery_page(&ctx, &mut v, 0.);
    assert!(out.textures_delta.free.contains(&old));
    assert_ne!(wait_for_gallery_texture(&ctx, &mut v, 63), old);
}

#[test]
fn replacing_an_open_image_supersedes_even_a_pending_same_path_read() {
    let path = PathBuf::from("tests/images/red.png");
    let ctx = egui::Context::default();
    let (mut v, send) = watched_gallery(&ctx, path.clone());
    let (loader, requests) = loader::controlled();
    v.loader = loader;
    draw(&ctx, &mut v, &[Key::Enter]);
    draw(&ctx, &mut v, &[]);
    let (requested, stale) = requests.try_recv().unwrap();
    assert_eq!(requested, path);
    send.send(path.clone().into()).unwrap();
    stale
        .send(Err(loading::LoadError::new(&path, "Superseded")))
        .unwrap();
    draw(&ctx, &mut v, &[]);
    assert!(!v.loader.showing_error());
    assert_eq!(requests.try_recv().unwrap().0, path);
    assert!(!v.gallery.visible);
}

#[test]
fn deleting_the_open_image_chooses_a_neighbor_then_watches_an_empty_gallery() {
    use crate::watch::Change::Remove;
    let ctx = egui::Context::default();
    let (mut v, send) = watched_gallery(&ctx, "a.png".into());
    send.send("b.png".into()).unwrap();
    send.send("c.png".into()).unwrap();
    wait_for(&ctx, &mut v, 3);
    draw(&ctx, &mut v, &[Key::ArrowRight, Key::Enter]);
    assert!(!v.gallery.visible);
    let current = |v: &Viewer| {
        v.session
            .as_ref()
            .unwrap()
            .as_ref()
            .unwrap()
            .current()
            .to_owned()
    };
    assert_eq!(current(&v), PathBuf::from("b.png"));
    for (removed, next) in [("b.png", "c.png"), ("c.png", "a.png")] {
        send.send(Remove(removed.into())).unwrap();
        send.send(Remove(removed.into())).unwrap();
        draw(&ctx, &mut v, &[]);
        assert!(v.gallery.visible);
        assert_eq!(current(&v), PathBuf::from(next));
    }
    send.send(Remove("a.png".into())).unwrap();
    let empty = gallery_page(&ctx, &mut v, 0.);
    assert!(
        empty
            .shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Text(t)
        if t.galley.text() == "No supported images in directory"))
    );
    send.send("new.png".into()).unwrap();
    wait_for(&ctx, &mut v, 1);
    assert_eq!(current(&v), PathBuf::from("new.png"));
}

#[test]
fn paired_rename_keeps_the_open_occurrence_and_reorders_only_its_cell() {
    use crate::watch::Change;
    let ctx = egui::Context::default();
    let (mut v, send) = watched_gallery(&ctx, "b.png".into());
    send.send("c.png".into()).unwrap();
    wait_for(&ctx, &mut v, 2);
    v.session
        .as_mut()
        .unwrap()
        .as_mut()
        .unwrap()
        .request_sort(Sort::Name);
    draw(&ctx, &mut v, &[Key::Enter]);
    let session = |v: &Viewer| {
        let s = v.session.as_ref().unwrap().as_ref().unwrap();
        (
            s.current_occurrence(),
            s.current().to_owned(),
            s.index(),
            s.len(),
        )
    };
    let id = session(&v).0;
    for _ in 0..2 {
        send.send(Change::Rename {
            from: "b.png".into(),
            to: "z.png".into(),
        })
        .unwrap();
    }
    draw(&ctx, &mut v, &[]);
    assert_eq!(session(&v).1, PathBuf::from("z.png"));
    let deadline = Instant::now() + Duration::from_secs(3);
    while session(&v).2 == 0 {
        assert!(Instant::now() < deadline);
        draw(&ctx, &mut v, &[]);
    }
    assert_eq!(session(&v), (id, "z.png".into(), 1, 2));
    assert!(!v.gallery.visible);
}
