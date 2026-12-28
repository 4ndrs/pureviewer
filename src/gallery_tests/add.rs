use super::*;
use std::time::Duration;

fn settle(ctx: &egui::Context, viewer: &mut Viewer) {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        draw_at(ctx, viewer, &[], egui::vec2(512., 384.));
        if viewer.opening.started_at().is_none()
            && !viewer.opening.refreshing()
            && let Ok(Some(s)) = &viewer.session
            && s.all_entries_published()
            && !s.searching()
            && s.pending_since().is_none()
        {
            return;
        }
        assert!(Instant::now() < deadline, "collection did not settle");
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn three_files(dir: &std::path::Path) -> [PathBuf; 3] {
    ["a.png", "b.png", "c.png"].map(|name| {
        let path = dir.join(name);
        std::fs::copy("tests/images/red.png", &path).unwrap();
        path
    })
}

#[test]
fn add_files_keeps_image_and_original_repeats_and_appends_new_paths_in_picker_order() {
    let dir = tempfile::tempdir().unwrap();
    let [a, b, c] = three_files(dir.path());
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    assert!(
        !v.can_add_to_tab(),
        "a session without reusable inputs cannot be extended"
    );
    v.replace_collection(
        &ctx,
        OpenPaths::new(a.clone(), vec![a.clone()], Depth::Shallow),
    );
    settle(&ctx, &mut v);
    draw(&ctx, &mut v, &[Key::ArrowRight]);
    let selected = gallery_session(&v).current_occurrence();
    assert!(v.can_add_to_tab());
    v.add_to_tab(
        &ctx,
        OpenPaths::new(
            c.clone(),
            vec![a.clone(), b.clone(), c.clone()],
            Depth::Shallow,
        ),
    );
    settle(&ctx, &mut v);
    assert!(!v.gallery.visible);
    let s = gallery_session(&v);
    assert_eq!(s.current_occurrence(), selected);
    assert_eq!(s.index(), 1);
    assert_eq!(
        (0..s.len()).map(|i| s.image(i)).collect::<Vec<_>>(),
        [a.clone(), a, c, b]
    );
}

#[test]
fn add_folders_and_refresh_skip_appledouble_names_even_with_hidden_files() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let explicit = root.join("._photo.png");
    let hidden = root.join(".hidden.png");
    for path in [&explicit, &hidden, &root.join("._other.png")] {
        std::fs::copy("tests/images/red.png", path).unwrap();
    }
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.opening.toggle_live_updates(&ctx);
    v.replace_collection(
        &ctx,
        OpenPaths::new(explicit.clone(), vec![], Depth::Shallow),
    );
    settle(&ctx, &mut v);
    let options = pureviewer::discovery::FolderOptions {
        depth: Depth::Shallow,
        include_hidden: true,
    };
    v.add_to_tab(&ctx, OpenPaths::new(root.to_owned(), vec![], options));
    settle(&ctx, &mut v);
    assert_eq!(gallery_session(&v).len(), 2);
    std::fs::copy("tests/images/red.png", root.join("._later.png")).unwrap();
    v.opening.request_refresh(&ctx);
    settle(&ctx, &mut v);
    let s = gallery_session(&v);
    assert_eq!(s.len(), 2);
    assert_eq!(s.image(0), explicit);
    assert_eq!(s.image(1), hidden);
}

#[test]
fn adding_a_recursive_folder_keeps_each_groups_hidden_and_depth_rules_on_paused_refresh() {
    use pureviewer::discovery::FolderOptions;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::create_dir(root.join("child")).unwrap();
    let save = |name: &str| {
        let path = root.join(name);
        std::fs::copy("tests/images/red.png", &path).unwrap();
        path
    };
    let a = save("a.png");
    let b = save("child/b.png");
    save("child/.excluded.png");
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.opening.toggle_live_updates(&ctx);
    let options = FolderOptions {
        depth: Depth::Shallow,
        include_hidden: true,
    };
    v.replace_collection(
        &ctx,
        OpenPaths::new(root.to_owned(), vec![], options).sorted(Some(Sort::Original)),
    );
    settle(&ctx, &mut v);
    let selected = gallery_session(&v).current_occurrence();
    v.add_to_tab(
        &ctx,
        OpenPaths::new(root.to_owned(), vec![], Depth::Recursive),
    );
    settle(&ctx, &mut v);
    assert_eq!(gallery_session(&v).len(), 2);
    assert!(v.gallery.visible);
    let hidden = save(".top.png");
    let later = save("child/later.png");
    v.opening.request_refresh(&ctx);
    settle(&ctx, &mut v);
    let s = gallery_session(&v);
    assert!(v.opening.updates_paused);
    assert_eq!(s.current_occurrence(), selected);
    assert_eq!(
        (0..s.len()).map(|i| s.image(i)).collect::<Vec<_>>(),
        [a, hidden, b, later]
    );
}

#[test]
fn an_empty_open_folder_can_be_extended_and_keeps_its_sort_and_refresh() {
    let dir = tempfile::tempdir().unwrap();
    let empty = dir.path().join("album");
    std::fs::create_dir(&empty).unwrap();
    let file = dir.path().join("z.png");
    std::fs::copy("tests/images/red.png", &file).unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.opening.toggle_live_updates(&ctx);
    v.replace_collection(
        &ctx,
        OpenPaths::new(empty.clone(), vec![], Depth::Shallow).sorted(Some(Sort::Name)),
    );
    let deadline = Instant::now() + Duration::from_secs(3);
    while v.opening.started_at().is_some() {
        draw(&ctx, &mut v, &[]);
        assert!(Instant::now() < deadline);
    }
    assert!(v.can_add_to_tab());
    v.add_to_tab(
        &ctx,
        OpenPaths::new(file.clone(), vec![file.clone()], Depth::Shallow),
    );
    settle(&ctx, &mut v);
    let incoming = empty.join("a.png");
    std::fs::copy("tests/images/red.png", &incoming).unwrap();
    v.opening.request_refresh(&ctx);
    settle(&ctx, &mut v);
    let s = gallery_session(&v);
    assert_eq!(s.sort(), Sort::Name);
    assert_eq!(s.len(), 2);
    assert_eq!(s.image(0), incoming);
    assert_eq!(s.current(), file);
}

#[cfg(target_os = "macos")]
#[test]
fn added_folders_share_the_collections_recursive_stream_limit() {
    let dir = tempfile::tempdir().unwrap();
    let roots = (0..65)
        .map(|i| {
            let root = dir.path().join(i.to_string());
            std::fs::create_dir(&root).unwrap();
            root
        })
        .collect::<Vec<_>>();
    std::fs::copy("tests/images/red.png", roots[0].join("first.png")).unwrap();
    std::fs::copy("tests/images/red.png", roots[64].join("last.png")).unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.replace_collection(
        &ctx,
        OpenPaths::new(roots[0].clone(), roots[1..32].to_vec(), Depth::Recursive),
    );
    settle(&ctx, &mut v);
    v.add_to_tab(
        &ctx,
        OpenPaths::new(roots[32].clone(), roots[33..].to_vec(), Depth::Recursive),
    );
    settle(&ctx, &mut v);
    assert_eq!(gallery_session(&v).len(), 2);
    assert!(matches!(
        v.opening.folder_status().unwrap().inputs[&64],
        opening::Coverage::Snapshot("Folder stream limit reached")
    ));
}

#[test]
fn gallery_replay_keeps_later_additions_after_an_empty_folder() {
    let dir = tempfile::tempdir().unwrap();
    let empty = dir.path().join("empty");
    std::fs::create_dir(&empty).unwrap();
    let first = dir.path().join("first.png");
    let last = dir.path().join("last.png");
    std::fs::copy("tests/images/red.png", &first).unwrap();
    std::fs::copy("tests/images/red.png", &last).unwrap();
    let mut inputs = OpenPaths::new(first, vec![], Depth::Shallow).for_gallery(true);
    inputs
        .add(OpenPaths::new(empty, vec![], Depth::Shallow), None)
        .unwrap();
    inputs
        .add(OpenPaths::new(last.clone(), vec![], Depth::Shallow), None)
        .unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.replace_collection(&ctx, inputs);
    settle(&ctx, &mut v);
    assert_eq!(gallery_session(&v).len(), 2);
    assert_eq!(gallery_session(&v).image(1), last);
    assert!(v.opening.can_refresh());
}

#[test]
fn a_picker_reply_arriving_during_a_date_sort_still_extends_the_tab() {
    use std::sync::{Mutex, mpsc};
    for progressive in [false, true] {
        let temp = tempfile::tempdir().unwrap();
        let [a, b, c] = three_files(temp.path());
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx, None);
        let (release, stalled) = mpsc::channel();
        let stalled = Mutex::new(Some(stalled));
        let (entered, waiting) = mpsc::channel();
        v.sort_workers = session::SortWorkers::new(move |path| {
            if path.ends_with("b.png")
                && let Some(wait) = stalled.lock().unwrap().take()
            {
                entered.send(()).unwrap();
                wait.recv_timeout(Duration::from_secs(8)).ok()?;
            }
            Some(std::time::UNIX_EPOCH)
        });
        v.replace_collection(
            &ctx,
            OpenPaths::new(a, vec![b], Depth::Shallow)
                .for_gallery(true)
                .sorted(progressive.then_some(Sort::Newest)),
        );
        if !progressive {
            settle(&ctx, &mut v);
            v.session
                .as_mut()
                .unwrap()
                .as_mut()
                .unwrap()
                .request_sort(Sort::Newest);
        }
        let deadline = Instant::now() + Duration::from_secs(3);
        while v.opening.started_at().is_some() || waiting.try_recv().is_err() {
            draw(&ctx, &mut v, &[]);
            assert!(Instant::now() < deadline);
        }
        let selected = gallery_session(&v).current_occurrence();
        // Allow a completed file discovery to close the progressive sort's feed.
        draw(&ctx, &mut v, &[]);
        v.add_to_tab(&ctx, OpenPaths::new(c, vec![], Depth::Shallow));
        for _ in 0..10 {
            draw(&ctx, &mut v, &[]);
            std::thread::sleep(Duration::from_millis(2));
        }
        release.send(()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while gallery_session(&v).len() != 3 {
            draw(&ctx, &mut v, &[]);
            assert!(Instant::now() < deadline);
        }
        assert_eq!(gallery_session(&v).sort(), Sort::Newest);
        assert_eq!(gallery_session(&v).current_occurrence(), selected);
    }
}

#[test]
fn matching_files_join_a_sorted_search_without_moving_the_highlighted_row() {
    let dir = tempfile::tempdir().unwrap();
    let save = |name: &str| {
        let path = dir.path().join(name);
        std::fs::copy("tests/images/red.png", &path).unwrap();
        path
    };
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    let mut images = (1..=16).map(|i| save(&format!("page{i}.png")));
    v.replace_collection(
        &ctx,
        OpenPaths::new(images.next().unwrap(), images.collect(), Depth::Shallow)
            .for_gallery(true)
            .sorted(Some(Sort::Name)),
    );
    settle(&ctx, &mut v);
    v.gallery.restore_filter(Some(session::Filter {
        text: "page".into(),
        ..Default::default()
    }));
    settle(&ctx, &mut v);
    let size = egui::vec2(512., 384.);
    draw_at(&ctx, &mut v, &[Key::ArrowDown; 4], size);
    let before = outline(&draw_at(&ctx, &mut v, &[], size));
    let selected = gallery_session(&v).current_occurrence();
    let earliest = save("a-page.png");
    v.add_to_tab(
        &ctx,
        OpenPaths::new(
            earliest.clone(),
            vec![save("unmatched.png"), save("b-page.png")],
            Depth::Shallow,
        ),
    );
    settle(&ctx, &mut v);
    let after = outline(&draw_at(&ctx, &mut v, &[], size));
    let s = gallery_session(&v);
    assert_eq!(s.current_occurrence(), selected);
    assert_eq!(s.sort(), Sort::Name);
    assert_eq!(s.len(), 19);
    assert_eq!(s.matches().len(), 18);
    assert_eq!(s.image(0), earliest);
    assert_eq!(after.top(), before.top());
}

#[test]
fn live_saves_reach_both_the_original_and_newly_added_empty_folder() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("a");
    let b = dir.path().join("b");
    std::fs::create_dir(&a).unwrap();
    std::fs::create_dir_all(b.join("child")).unwrap();
    let first = a.join("first.png");
    std::fs::copy("tests/images/red.png", &first).unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.replace_collection(
        &ctx,
        OpenPaths::new(a.clone(), vec![], Depth::Shallow).sorted(Some(Sort::Original)),
    );
    settle(&ctx, &mut v);
    v.add_to_tab(&ctx, OpenPaths::new(b.clone(), vec![], Depth::Recursive));
    settle(&ctx, &mut v);
    let next = a.join("next.png");
    let last = b.join("child/last.png");
    std::fs::copy("tests/images/red.png", &last).unwrap();
    std::fs::copy("tests/images/red.png", &next).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while gallery_session(&v).len() < 3 {
        draw(&ctx, &mut v, &[]);
        assert!(
            Instant::now() < deadline,
            "both folders should deliver live saves"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    let s = gallery_session(&v);
    assert_eq!(
        (0..s.len()).map(|i| s.image(i)).collect::<Vec<_>>(),
        [first, next, last]
    );
}

#[test]
fn the_first_arrival_from_a_repeated_added_folder_appears_once() {
    let dir = tempfile::tempdir().unwrap();
    let original = dir.path().join("original");
    let added = dir.path().join("added");
    std::fs::create_dir(&original).unwrap();
    std::fs::create_dir(&added).unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.opening.toggle_live_updates(&ctx);
    let wait = |v: &mut Viewer| {
        let deadline = Instant::now() + Duration::from_secs(3);
        while v.opening.started_at().is_some() {
            draw(&ctx, v, &[]);
            assert!(Instant::now() < deadline);
        }
    };
    v.replace_collection(&ctx, OpenPaths::new(original, vec![], Depth::Shallow));
    wait(&mut v);
    v.add_to_tab(
        &ctx,
        OpenPaths::new(added.clone(), vec![added.clone()], Depth::Shallow),
    );
    wait(&mut v);
    std::fs::copy("tests/images/red.png", added.join("first.png")).unwrap();
    v.opening.request_refresh(&ctx);
    settle(&ctx, &mut v);
    assert_eq!(gallery_session(&v).len(), 1);
}

#[test]
fn refresh_of_an_overlapping_root_only_invalidates_changed_pixels() {
    let dir = tempfile::tempdir().unwrap();
    let photo = dir.path().join("photo.png");
    image::RgbImage::new(37, 37).save(&photo).unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.opening.toggle_live_updates(&ctx);
    v.replace_collection(
        &ctx,
        OpenPaths::new(dir.path().into(), vec![], Depth::Shallow),
    );
    let original = wait_for_gallery_texture(&ctx, &mut v, 37);
    settle(&ctx, &mut v);
    v.add_to_tab(
        &ctx,
        OpenPaths::new(dir.path().into(), vec![], Depth::Recursive),
    );
    settle(&ctx, &mut v);
    draw(&ctx, &mut v, &[Key::F5]);
    let deadline = Instant::now() + Duration::from_secs(3);
    while v.opening.refreshing() {
        let frame = gallery_page(&ctx, &mut v, 0.);
        assert!(!frame.textures_delta.free.contains(&original));
        assert!(Instant::now() < deadline);
    }
    image::RgbImage::new(73, 73).save(&photo).unwrap();
    draw(&ctx, &mut v, &[Key::F5]);
    wait_for_gallery_texture(&ctx, &mut v, 73);
    assert_eq!(gallery_session(&v).len(), 1);
}
