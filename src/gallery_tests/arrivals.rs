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
fn a_held_rename_retires_the_explicit_copy_target_and_its_thumbnail_across_spellings() {
    let dir = tempfile::tempdir_in(".").unwrap();
    let explicit = dir.path().join("photo.png");
    image::RgbImage::new(37, 37).save(&explicit).unwrap();
    let root = dir
        .path()
        .strip_prefix(std::env::current_dir().unwrap())
        .unwrap()
        .to_owned();
    let mut session = OpenPaths::new(root.clone(), vec![explicit.clone()], Depth::Shallow)
        .open(&Default::default())
        .unwrap();
    session.enable_roots(std::sync::Arc::new([(0, root.clone())].into()));
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.gallery.visible = true;
    v.session = Ok(Some(session));
    let send = v.opening.synthetic_arrivals();
    draw_at(&ctx, &mut v, &[Key::End], egui::Vec2::splat(256.));
    let old = wait_for_gallery_texture(&ctx, &mut v, 37);
    let s = v.session.as_ref().unwrap().as_ref().unwrap();
    assert_eq!(s.current(), explicit);
    v.copy.target(
        s,
        Some((1, loading::SourceVersion::read(&explicit).unwrap())),
        true,
    );
    assert!(v.copy.has_target(s));
    let renamed = root.join("renamed.png");
    std::fs::rename(&explicit, &renamed).unwrap();
    send.send(crate::watch::Change::Rename {
        from: root.join("photo.png"),
        to: renamed.clone(),
    })
    .unwrap();
    let pointer = |v: &mut Viewer, pressed| {
        ctx.test_ui(
            egui::RawInput {
                events: vec![Event::PointerButton {
                    pos: egui::pos2(45., 45.),
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                }],
                ..Default::default()
            },
            |ui| v.draw(ui, None),
        );
    };
    pointer(&mut v, true);
    assert!(
        !v.copy
            .has_target(v.session.as_ref().unwrap().as_ref().unwrap())
    );
    pointer(&mut v, false);
    assert!(v.gallery.visible);
    let frame = gallery_page(&ctx, &mut v, 0.);
    assert!(frame.textures_delta.free.contains(&old));
    let s = v.session.unwrap().unwrap();
    assert_eq!(s.current(), explicit);
    assert_eq!(s.image(0), renamed);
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
    send.send(Remove("directory-link".into())).unwrap();
    draw(&ctx, &mut v, &[]);
    assert!(!v.gallery.visible);
    assert_eq!(current(&v), PathBuf::from("b.png"));
    for (removed, next) in [("b.png", "c.png"), ("c.png", "a.png")] {
        send.send(Remove(removed.into())).unwrap();
        send.send(Remove(removed.into())).unwrap();
        // A switch queued for image view must never open the neighbor.
        let keys = if removed == "b.png" {
            &[Key::G][..]
        } else {
            &[]
        };
        draw(&ctx, &mut v, keys);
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

#[test]
fn delayed_removal_behind_an_arrival_cannot_offer_a_reused_name_to_a_drag() {
    for count in [1, 256] {
        let path = PathBuf::from("tests/images/red.png");
        let ctx = egui::Context::default();
        let (mut v, send) = watched_gallery(&ctx, path.clone());
        v.gallery.drag.accept = true;
        gallery_page(&ctx, &mut v, 0.);
        let pointer = |v: &mut Viewer, event| {
            ctx.test_ui(
                egui::RawInput {
                    events: vec![event],
                    ..Default::default()
                },
                |ui| v.draw(ui, None),
            );
        };
        pointer(
            &mut v,
            Event::PointerButton {
                pos: egui::pos2(45., 45.),
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: Default::default(),
            },
        );
        for i in 0..count {
            send.send(PathBuf::from(format!("other{i}.png")).into())
                .unwrap();
        }
        draw(&ctx, &mut v, &[]);
        send.send(crate::watch::Change::Remove(path)).unwrap();
        pointer(&mut v, Event::PointerMoved(egui::pos2(95., 45.)));
        assert!(v.gallery.drag.offered.is_empty());
        assert!(v.gallery.visible);
    }
}

#[test]
fn an_open_image_recovers_after_a_paused_rewrite_without_a_final_hint() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("photo.png");
    image::RgbImage::new(37, 37).save(&path).unwrap();
    let ctx = egui::Context::default();
    let (mut v, send) = watched_gallery(&ctx, path.clone());
    draw(&ctx, &mut v, &[Key::Enter]);
    let wait = |v: &mut Viewer, ready: fn(&Viewer) -> bool| {
        let deadline = Instant::now() + Duration::from_secs(3);
        while !ready(v) {
            draw(&ctx, v, &[]);
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    wait(&mut v, |v| v.loader.showing_image());
    std::fs::write(&path, b"incomplete").unwrap();
    send.send(path.clone().into()).unwrap();
    wait(&mut v, |v| v.loader.showing_error());
    image::RgbImage::new(73, 73).save(&path).unwrap();
    wait(&mut v, |v| {
        v.loader
            .file_info()
            .is_some_and(|info| info.dimensions == [73, 73])
    });
    assert!(!v.gallery.visible);
}

#[test]
fn replacing_an_image_while_navigating_cannot_return_old_pixels_from_prefetch() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("a.png");
    let b = dir.path().join("b.png");
    image::RgbImage::new(37, 37).save(&a).unwrap();
    image::RgbImage::new(61, 61).save(&b).unwrap();
    let ctx = egui::Context::default();
    let (mut v, send) = watched_gallery(&ctx, a.clone());
    v.prefetch = [1, 1];
    send.send(b.into()).unwrap();
    wait_for(&ctx, &mut v, 2);
    let show = |v: &mut Viewer, key, size| {
        draw(&ctx, v, &[key]);
        let deadline = Instant::now() + Duration::from_secs(3);
        while v.loader.file_info().is_none() {
            draw(&ctx, v, &[]);
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(v.loader.file_info().unwrap().dimensions, [size, size]);
    };
    show(&mut v, Key::Enter, 37);
    draw(&ctx, &mut v, &[]);
    image::RgbImage::new(73, 73).save(&a).unwrap();
    send.send(a.into()).unwrap();
    show(&mut v, Key::ArrowRight, 61);
    show(&mut v, Key::ArrowLeft, 73);
}

#[test]
fn finishing_a_paused_save_reorders_the_grid_without_retargeting_the_highlight() {
    for sort in [Sort::Newest, Sort::Oldest] {
        let root = tempfile::tempdir().unwrap();
        let a = root.path().join("a.png");
        let b = root.path().join("b.png");
        let save = |path: &std::path::Path, seconds| {
            std::fs::copy("tests/images/red.png", path).unwrap();
            std::fs::File::open(path)
                .unwrap()
                .set_modified(std::time::UNIX_EPOCH + Duration::from_secs(seconds))
                .unwrap();
        };
        save(&a, 1000);
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx, None);
        v.gallery.visible = true;
        v.session = Ok(Some(session::Session::first_arrival(a.clone(), sort)));
        let send = v.opening.synthetic_arrivals();
        gallery_page(&ctx, &mut v, 0.);
        save(&b, 2000);
        send.send(b.into()).unwrap();
        wait_for(&ctx, &mut v, 2);
        let selected = v
            .session
            .as_ref()
            .unwrap()
            .as_ref()
            .unwrap()
            .current_occurrence();
        save(&a, 3000);
        send.send(a.clone().into()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            gallery_page(&ctx, &mut v, 0.);
            let s = v.session.as_ref().unwrap().as_ref().unwrap();
            assert_eq!(s.len(), 2);
            assert_eq!(s.current_occurrence(), selected);
            if s.image(usize::from(sort == Sort::Oldest)) == a {
                break;
            }
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

#[test]
fn replacing_a_folder_discards_deferred_menu_targets_and_queued_renames() {
    use crate::watch::Change;
    let ctx = egui::Context::default();
    let path = PathBuf::from("tests/images/corners-mirror.png");
    let (mut v, send) = watched_gallery(&ctx, path.clone());
    wait_for_copy_thumbnail(&ctx, &mut v);
    ctx.test_ui(
        egui::RawInput {
            events: vec![Event::PointerButton {
                pos: egui::pos2(45., 45.),
                button: egui::PointerButton::Secondary,
                pressed: true,
                modifiers: Default::default(),
            }],
            ..Default::default()
        },
        |ui| v.draw(ui, None),
    );
    assert!(v.menu.is_open());
    assert!(
        v.copy
            .has_target(v.session.as_ref().unwrap().as_ref().unwrap())
    );
    send.send(Change::Rename {
        from: path.clone(),
        to: "changed.png".into(),
    })
    .unwrap();
    draw(&ctx, &mut v, &[]);
    assert!(
        !v.copy
            .has_target(v.session.as_ref().unwrap().as_ref().unwrap())
    );
    let next = tempfile::tempdir().unwrap();
    let replacement = next.path().join("corners-mirror.png");
    std::fs::copy(&path, &replacement).unwrap();
    ctx.test_ui(
        egui::RawInput {
            dropped_files: vec![session::dropped(next.path().to_path_buf())],
            ..Default::default()
        },
        |ui| v.draw(ui, None),
    );
    assert!(send.send(Change::Remove(path)).is_err());
    wait_for(&ctx, &mut v, 1);
    assert_eq!(v.session.unwrap().unwrap().current(), replacement);
    assert!(!v.menu.is_open());
}

#[test]
fn inserting_a_folder_segment_above_the_viewport_keeps_the_highlight_on_screen() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_owned();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    let mut session = OpenPaths::new(
        root.clone(),
        vec!["a.png".into(), "b.png".into()],
        Depth::Shallow,
    )
    .open(&Default::default())
    .unwrap();
    session.enable_roots(std::sync::Arc::new([(0, root.clone())].into()));
    v.session = Ok(Some(session));
    v.gallery.visible = true;
    let changes = v.opening.synthetic_arrivals();
    let size = egui::Vec2::splat(256.);
    draw_at(&ctx, &mut v, &[Key::End], size);
    changes.send(root.join("new.png").into()).unwrap();
    let frame = draw_at(&ctx, &mut v, &[], size);
    assert_eq!(v.session.unwrap().unwrap().index(), 2);
    assert_eq!(outline(&frame), ctx.content_rect());
}

#[test]
fn a_removed_cell_cannot_be_activated_by_releasing_an_old_press() {
    let path = PathBuf::from("tests/images/red.png");
    let ctx = egui::Context::default();
    let (mut v, send) = watched_gallery(&ctx, path.clone());
    send.send("tests/images/another.png".into()).unwrap();
    wait_for(&ctx, &mut v, 2);
    let pointer = |v: &mut Viewer, pressed| {
        ctx.test_ui(
            egui::RawInput {
                events: vec![Event::PointerButton {
                    pos: egui::pos2(45., 45.),
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                }],
                ..Default::default()
            },
            |ui| v.draw(ui, None),
        );
    };
    pointer(&mut v, true);
    send.send(crate::watch::Change::Remove(path)).unwrap();
    pointer(&mut v, false);
    assert!(v.gallery.visible);
    wait_for(&ctx, &mut v, 1);
    assert_eq!(
        v.session.unwrap().unwrap().current(),
        std::path::Path::new("tests/images/another.png")
    );
}

#[test]
fn an_empty_watched_gallery_releases_the_deleted_cells_pending_read() {
    let dir = tempfile::tempdir().unwrap();
    let (path, opened) = blocked_path(dir.path());
    let ctx = egui::Context::default();
    let (mut v, send) = watched_gallery(&ctx, path.clone());
    gallery_page(&ctx, &mut v, 0.);
    let writer = opened.recv_timeout(Duration::from_secs(3)).unwrap();
    send.send(crate::watch::Change::Remove(path)).unwrap();
    gallery_page(&ctx, &mut v, 0.);
    drop(writer);
    let deadline = Instant::now() + Duration::from_secs(3);
    while v.gallery.draining() {
        gallery_page(&ctx, &mut v, 0.);
        assert!(
            Instant::now() < deadline,
            "deleted image still holds a thumbnail slot"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn hiding_and_moving_out_files_remove_their_cells_in_a_watched_gallery() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("watched");
    std::fs::create_dir(&root).unwrap();
    let first = root.join("a.png");
    let last = root.join("b.png");
    std::fs::copy("tests/images/red.png", &first).unwrap();
    std::fs::copy("tests/images/red.png", &last).unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.session = Ok(None);
    v.startup = Some(OpenPaths::new(root.clone(), vec![], Depth::Shallow).sorted(Some(Sort::Name)));
    wait_for(&ctx, &mut v, 2);
    draw(&ctx, &mut v, &[Key::Enter]);
    assert!(!v.gallery.visible);
    std::fs::rename(first, root.join(".hidden.png")).unwrap();
    wait_for(&ctx, &mut v, 1);
    assert!(v.gallery.visible);
    assert_eq!(
        v.session.as_ref().unwrap().as_ref().unwrap().current(),
        last
    );
    std::fs::rename(last, dir.path().join("outside.png")).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while v.session.is_ok() {
        gallery_page(&ctx, &mut v, 0.);
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(matches!(&v.session, Err(e) if e.reason == "No supported images in directory"));
}

#[test]
fn include_hidden_follows_new_cache_entries_and_renames_in_both_directions() {
    for depth in [Depth::Shallow, Depth::Limited(2), Depth::Recursive] {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let folder = if depth == Depth::Shallow {
            root.to_owned()
        } else {
            root.join(".cache")
        };
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::copy("tests/images/red.png", root.join("first.png")).unwrap();
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx, None);
        v.session = Ok(None);
        v.startup = Some(OpenPaths::new(
            root.into(),
            vec![],
            FolderOptions {
                depth,
                include_hidden: true,
            },
        ));
        wait_for(&ctx, &mut v, 1);
        // A streamed batch can arrive before the first listing has finished.
        let deadline = Instant::now() + Duration::from_secs(5);
        while v.opening.started_at().is_some() {
            gallery_page(&ctx, &mut v, 0.);
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(2));
        }
        let hidden = folder.join(".entry");
        let visible = folder.join("visible");
        std::fs::copy("tests/images/red.png", &hidden).unwrap();
        wait_for(&ctx, &mut v, 2);
        for (from, to) in [(&hidden, &visible), (&visible, &hidden)] {
            std::fs::rename(from, to).unwrap();
            let deadline = Instant::now() + Duration::from_secs(5);
            loop {
                gallery_page(&ctx, &mut v, 0.);
                let session = v.session.as_ref().unwrap().as_ref().unwrap();
                if session.len() == 2 && (0..2).any(|i| session.image(i) == to) {
                    break;
                }
                assert!(Instant::now() < deadline, "rename with {depth:?}");
                std::thread::sleep(Duration::from_millis(2));
            }
        }

        let sidecar = folder.join("._photo.png");
        std::fs::rename(&hidden, &sidecar).unwrap();
        wait_for(&ctx, &mut v, 1);
        assert_eq!(gallery_session(&v).current(), root.join("first.png"));
        std::fs::rename(&sidecar, &visible).unwrap();
        wait_for(&ctx, &mut v, 2);
        let session = gallery_session(&v);
        assert!((0..2).any(|i| session.image(i) == visible));
    }
}

#[test]
fn enter_queued_for_a_removed_image_cannot_open_its_neighbor() {
    let ctx = egui::Context::default();
    let first = PathBuf::from("tests/images/red.png");
    let (mut v, send) = watched_gallery(&ctx, first.clone());
    send.send("tests/images/corners-rotate.png".into()).unwrap();
    wait_for(&ctx, &mut v, 2);
    draw(&ctx, &mut v, &[Key::Enter]);
    assert!(!v.gallery.visible);
    assert_eq!(gallery_session(&v).current(), first);

    send.send(crate::watch::Change::Remove(first)).unwrap();
    draw(&ctx, &mut v, &[Key::Enter]);
    draw(&ctx, &mut v, &[]);
    assert!(v.gallery.visible);
    assert_eq!(gallery_session(&v).len(), 1);
    draw(&ctx, &mut v, &[Key::Enter]);
    assert!(!v.gallery.visible);
}
