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
) -> (Viewer, std::sync::mpsc::SyncSender<PathBuf>) {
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
    send.send(first.clone()).unwrap();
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
    send.send(file.clone()).unwrap();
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
