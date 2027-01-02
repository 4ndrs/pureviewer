use super::*;
use pureviewer::preferences::Store;
use std::{collections::HashSet, path::Path, time::Duration};

fn write_gif(path: &Path, frames: usize) {
    let file = std::fs::File::create(path).unwrap();
    let mut gif = gif::Encoder::new(file, 4, 2, &[255, 0, 0, 0, 255, 0]).unwrap();
    gif.set_repeat(gif::Repeat::Infinite).unwrap();
    for index in 0..frames {
        gif.write_frame(&gif::Frame {
            width: 4,
            height: 2,
            delay: 10,
            buffer: vec![(index % 2) as u8; 8].into(),
            ..Default::default()
        })
        .unwrap();
    }
}

fn grid(ctx: &egui::Context, dir: &Path, prefs: &str) -> Viewer {
    let path = dir.join("loop.gif");
    let long = dir.join("long.gif");
    write_gif(&path, 2);
    write_gif(&long, 65);
    let store = dir.join("prefs.toml");
    std::fs::write(&store, prefs).unwrap();
    let mut v = viewer(ctx, Some(Store::new(store)));
    v.session = OpenPaths::new(long, vec![path; 11], Depth::Shallow)
        .open(&Default::default())
        .map(Some);
    v.gallery.visible = true;
    v
}

const SIZE: egui::Vec2 = egui::vec2(512., 768.);

fn wait_for_previews(
    ctx: &egui::Context,
    v: &mut Viewer,
    count: usize,
) -> HashSet<egui::TextureId> {
    wait_for_preview_size(ctx, v, count, 2)
}

fn wait_for_preview_size(
    ctx: &egui::Context,
    v: &mut Viewer,
    count: usize,
    edge: usize,
) -> HashSet<egui::TextureId> {
    let mut previews = HashSet::new();
    let start = Instant::now();
    loop {
        let out = draw_at(ctx, v, &[], SIZE);
        previews.extend(
            out.uploads()
                .filter(|(_, d)| d.image.resolution() == [edge, edge])
                .map(|(id, _)| id),
        );
        if previews.len() >= count {
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(3), "got {previews:?}");
        std::thread::sleep(Duration::from_millis(5));
    }
    let out = draw_at(ctx, v, &[], SIZE);
    let on_screen = out.shapes.iter().filter(
        |s| matches!(&s.shape, egui::Shape::Mesh(mesh) if previews.contains(&mesh.texture_id)),
    );
    assert_eq!(on_screen.count(), count);
    previews
}

#[test]
fn gif_thumbnails_skip_long_clips_and_respect_visible_limits_and_scroll() {
    for (limit, count) in [
        ("", 4),
        ("gif_preview_limit = 2", 2),
        ("gif_preview_limit = 'all'", 5),
        ("gif_preview_limit = 'all'\nlimit_large_gifs = false", 6),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut v = grid(
            &ctx,
            dir.path(),
            &format!("gif_thumbnails = 'visible'\n{limit}"),
        );
        let ids = wait_for_previews(&ctx, &mut v, count);
        let start = Instant::now();
        loop {
            let out = draw_at(&ctx, &mut v, &[], SIZE);
            let mut changed = false;
            for (id, delta) in out.uploads() {
                if delta.image.resolution() == [2, 2] {
                    assert!(ids.contains(&id), "extra preview");
                    changed = true;
                }
            }
            if changed {
                break;
            }
            assert!(start.elapsed() < Duration::from_secs(3));
            std::thread::sleep(Duration::from_millis(5));
        }
        let moved = draw_at(&ctx, &mut v, &[Key::End], SIZE);
        assert!(ids.iter().all(|id| moved.textures_delta.free.contains(id)));
    }
}

#[test]
fn gif_thumbnails_follow_pointer_and_focused_window_changes_then_release_on_open() {
    use pureviewer::preferences::GifThumbnails;
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let mut v = grid(&ctx, dir.path(), "gif_thumbnails='hover'");
    let event = |v: &mut Viewer, event: Event, focused: bool| {
        ctx.test_ui(
            egui::RawInput {
                events: vec![event],
                focused,
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, SIZE)),
                ..Default::default()
            },
            |ui| v.draw(ui, None),
        )
    };
    let hover = egui::pos2(360., 144.);
    event(&mut v, Event::PointerMoved(hover), true);
    let id = *wait_for_previews(&ctx, &mut v, 1).iter().next().unwrap();
    let frame = draw_at(&ctx, &mut v, &[], SIZE);
    assert!(!outline(&frame).contains(hover));
    assert!(frame.shapes.iter().any(|s| {
        matches!(&s.shape, egui::Shape::Mesh(m) if m.texture_id == id && m.calc_bounds().contains(hover))
    }));
    let control = event(&mut v, Event::PointerMoved(egui::pos2(487., 25.)), true);
    assert!(control.textures_delta.free.contains(&id));

    let store = Store::new(dir.path().join("prefs.toml"));
    let old = store.read().unwrap().settings();
    let mut edit = old;
    edit.gif_thumbnails = GifThumbnails::Selected;
    store.save_settings(old, edit).unwrap();
    event(&mut v, Event::WindowFocused(true), true);
    draw_at(&ctx, &mut v, &[Key::ArrowRight], SIZE);
    let id = *wait_for_previews(&ctx, &mut v, 1).iter().next().unwrap();
    let moved = draw_at(&ctx, &mut v, &[Key::ArrowDown], SIZE);
    assert!(moved.textures_delta.free.contains(&id));
    let id = *wait_for_previews(&ctx, &mut v, 1).iter().next().unwrap();
    let unfocused = event(&mut v, Event::WindowFocused(false), false);
    assert!(unfocused.textures_delta.free.contains(&id));
    event(&mut v, Event::WindowFocused(true), true);
    let id = *wait_for_previews(&ctx, &mut v, 1).iter().next().unwrap();
    let opened = draw_at(&ctx, &mut v, &[Key::Enter], SIZE);
    assert!(opened.textures_delta.free.contains(&id));
    assert!(!v.gallery.visible);
}

#[test]
fn gif_thumbnails_retire_when_occluded_and_when_switching_tabs() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let mut v = grid(&ctx, dir.path(), "gif_thumbnails='visible'");
    let ids = wait_for_previews(&ctx, &mut v, 4);
    let mut input = egui::RawInput::default();
    input
        .viewports
        .get_mut(&egui::ViewportId::ROOT)
        .unwrap()
        .occluded = Some(true);
    let hidden = ctx.test_ui(input, |ui| v.draw(ui, None));
    assert!(ids.iter().all(|id| hidden.textures_delta.free.contains(id)));
    let ids = wait_for_previews(&ctx, &mut v, 4);
    let blank = tabs::shortcut(&ctx, &mut v, tabs::command(), Key::T);
    assert!(ids.iter().all(|id| blank.textures_delta.free.contains(id)));
    tabs::shortcut(&ctx, &mut v, egui::Modifiers::CTRL, Key::Tab);
    wait_for_previews(&ctx, &mut v, 4);
}

#[test]
fn gif_thumbnail_cancellation_allows_a_full_budget_ordinary_thumbnail_to_retry() {
    let dir = tempfile::tempdir().unwrap();
    let first = dir.path().join("large.gif");
    let next = dir.path().join("next.bmp");
    {
        let mut gif = gif::Encoder::new(
            std::fs::File::create(&first).unwrap(),
            672,
            672,
            &[255, 0, 0, 0, 255, 0],
        )
        .unwrap();
        for index in 0..2 {
            gif.write_frame(&gif::Frame {
                width: 672,
                height: 672,
                delay: 10,
                buffer: vec![index; 672 * 672].into(),
                ..Default::default()
            })
            .unwrap();
        }
    }
    image::RgbaImage::new(1024, 1024).save(&next).unwrap();
    let path = dir.path().join("prefs.toml");
    std::fs::write(&path, "gif_thumbnails='visible'").unwrap();
    let ctx = egui::Context::default();
    let config = ViewerConfig {
        store: Some(Store::new(path)),
        budget: memory::Budget::new(16 << 20),
        prefetch: [0; 2],
        alpha: false,
    };
    let mut v = config.viewer(&ctx, egui::ViewportId::ROOT);
    v.session = OpenPaths::new(first, vec![next], Depth::Shallow)
        .open(&Default::default())
        .map(Some);
    v.gallery.visible = true;
    let still = wait_for_gallery_texture(&ctx, &mut v, 256);
    // The preview workspace exceeds 7 MiB while compositing the next frame.
    // Scroll as soon as the worker has reserved it, before polling the result.
    let start = Instant::now();
    while matches!(config.budget.try_reserve(config.budget.limit()), Err(bytes) if bytes < 7 << 20)
        && start.elapsed() < Duration::from_millis(250)
    {
        std::thread::yield_now();
    }
    gallery_page(&ctx, &mut v, -1.);
    assert_ne!(wait_for_gallery_texture(&ctx, &mut v, 256), still);
}

#[test]
fn folder_view_animates_direct_files_and_keeps_covers_still() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let mut v = grid(&ctx, dir.path(), "gif_thumbnails = 'visible'");
    let nested = dir.path().join("child");
    std::fs::create_dir(&nested).unwrap();
    let cover = nested.join("cover.webp");
    std::fs::copy("tests/animations/overlay.webp", &cover).unwrap();
    let direct = dir.path().join("poster.png");
    std::fs::copy("tests/animations/poster.png", &direct).unwrap();
    v.session = OpenPaths::new(
        cover,
        vec![dir.path().join("loop.gif"), direct],
        Depth::Shallow,
    )
    .open(&Default::default())
    .map(Some);
    folders::click_at(&ctx, &mut v, SIZE, egui::pos2(484., 740.));
    wait_for_previews(&ctx, &mut v, 2);
}

#[test]
fn collapsed_search_pill_stops_hover_preview_under_it() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    ctx.global_style_mut(|s| s.animation_time = 0.);
    let mut v = grid(&ctx, dir.path(), "gif_thumbnails='hover'");
    v.show_file_info = false;
    v.gallery.restore_filter(Some(session::Filter {
        text: "loop".into(),
        ..Default::default()
    }));
    draw_at(&ctx, &mut v, &[], SIZE);
    let out = draw_at(&ctx, &mut v, &[Key::Escape], SIZE);
    let pill = out
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == "loop" => {
                Some(t.visual_bounding_rect().center())
            }
            _ => None,
        })
        .unwrap();
    let hover = |v: &mut Viewer, pos| {
        ctx.test_ui(
            egui::RawInput {
                events: vec![Event::PointerMoved(pos)],
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, SIZE)),
                ..Default::default()
            },
            |ui| v.draw(ui, None),
        )
    };
    hover(&mut v, pill + egui::vec2(0., 80.));
    let id = *wait_for_previews(&ctx, &mut v, 1).iter().next().unwrap();
    assert!(hover(&mut v, pill).textures_delta.free.contains(&id));
}

#[test]
fn gif_thumbnail_limits_retry_visible_skips_and_retire_large_previews_on_change() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let mut v = grid(
        &ctx,
        dir.path(),
        "gif_thumbnails='visible'\ngif_preview_limit='all'",
    );
    let store = Store::new(dir.path().join("prefs.toml"));
    let mut ids = wait_for_previews(&ctx, &mut v, 5);
    for (limited, expected) in [(false, 6), (true, 5)] {
        let old = store.read().unwrap().settings();
        let mut edit = old;
        edit.limit_large_gifs = limited;
        store.save_settings(old, edit).unwrap();
        let out = ctx.test_ui(
            egui::RawInput {
                events: vec![Event::WindowFocused(true)],
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, SIZE)),
                ..Default::default()
            },
            |ui| v.draw(ui, None),
        );
        assert!(ids.iter().all(|id| out.textures_delta.free.contains(id)));
        ids = wait_for_previews(&ctx, &mut v, expected);
    }
}

// Inspect the dispatch before another frame collects results.
fn wait_for_dispatch(ctx: &egui::Context, v: &mut Viewer) {
    let start = Instant::now();
    while v.gallery.preview_jobs() == 0 {
        draw_at(ctx, v, &[], SIZE);
        assert!(start.elapsed() < Duration::from_secs(3));
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn gif_thumbnail_concurrency_respects_worker_and_preview_limits() {
    for (options, workers, previews) in [
        ("gif_preview_limit='all'", 4, 6),
        ("gif_preview_limit='all'\ngif_workers=1", 1, 6),
        ("gif_preview_limit='all'\ngif_workers=3", 3, 6),
        ("gif_preview_limit=2\ngif_workers=16", 2, 2),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut v = grid(
            &ctx,
            dir.path(),
            &format!("gif_thumbnails='visible'\nlimit_large_gifs=false\n{options}"),
        );
        wait_for_dispatch(&ctx, &mut v);
        assert_eq!(v.gallery.preview_jobs(), workers);
        wait_for_previews(&ctx, &mut v, previews);
        assert_eq!(v.gallery.preview_jobs(), 0);
    }
}

#[test]
fn gif_thumbnails_share_temporary_workspace_across_visible_previews() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let mut v = grid(
        &ctx,
        dir.path(),
        "gif_thumbnails='visible'\ngif_preview_limit='all'",
    );
    // Half the 32 MiB pool can fit four retained previews but only one
    // 768-square decoder workspace at a time. Small patches keep the file tiny.
    let path = dir.path().join("canvas.gif");
    {
        let mut gif = gif::Encoder::new(
            std::fs::File::create(&path).unwrap(),
            768,
            768,
            &[255, 0, 0, 0, 255, 0],
        )
        .unwrap();
        for index in 0..2 {
            gif.write_frame(&gif::Frame {
                width: 2,
                height: 2,
                delay: 10,
                buffer: vec![index; 4].into(),
                ..Default::default()
            })
            .unwrap();
        }
    }
    v.session = OpenPaths::new(path.clone(), vec![path; 3], Depth::Shallow)
        .open(&Default::default())
        .map(Some);
    wait_for_preview_size(&ctx, &mut v, 4, 160);
    assert_eq!(v.gallery.preview_jobs(), 0);
}

#[test]
fn gif_thumbnails_retry_parallel_memory_failures_once_each_in_isolation() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let mut v = grid(&ctx, dir.path(), "gif_thumbnails='visible'");
    let path = dir.path().join("loop.gif");
    v.session = OpenPaths::new(path.clone(), vec![path], Depth::Shallow)
        .open(&Default::default())
        .map(Some);

    wait_for_dispatch(&ctx, &mut v);
    assert_eq!(v.gallery.preview_jobs(), 2);
    let mut pending = HashSet::from([
        v.gallery.fail_preview_for_memory(0),
        v.gallery.fail_preview_for_memory(1),
    ]);
    draw_at(&ctx, &mut v, &[], SIZE);
    for _ in 0..2 {
        wait_for_dispatch(&ctx, &mut v);
        assert_eq!(v.gallery.preview_jobs(), 1);
        assert!(pending.remove(&v.gallery.fail_preview_for_memory(0)));
        draw_at(&ctx, &mut v, &[], SIZE);
    }
    // A second memory failure leaves a still even on subsequent repaints.
    for _ in 0..3 {
        draw_at(&ctx, &mut v, &[], SIZE);
        assert_eq!(v.gallery.preview_jobs(), 0);
    }
}

#[test]
fn saved_gif_preferences_share_preview_slots_across_detected_animations() {
    for (limit, expected) in [("2", 2), ("'all'", 4)] {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let prefs = format!(
            "gif_thumbnails='visible'\ngif_preview_limit={limit}\ngif_workers=2\nlimit_large_gifs=false"
        );
        let mut v = grid(&ctx, dir.path(), &prefs);
        let renamed = dir.path().join("loop.jpg");
        let apng = dir.path().join("loop.apng");
        std::fs::copy("tests/animations/overlay.webp", &renamed).unwrap();
        std::fs::copy("tests/animations/poster.png", &apng).unwrap();
        v.session = OpenPaths::new(
            renamed,
            vec![
                "tests/animations/poster.png".into(),
                dir.path().join("long.gif"),
                apng,
                "tests/images/red.webp".into(),
                "tests/images/red.png".into(),
            ],
            Depth::Shallow,
        )
        .open(&Default::default())
        .map(Some);

        wait_for_dispatch(&ctx, &mut v);
        assert_eq!(v.gallery.preview_jobs(), 2);
        let ids = wait_for_previews(&ctx, &mut v, expected);
        let out = draw_at(&ctx, &mut v, &[], SIZE);
        assert_eq!(v.gallery.preview_jobs(), 0);
        // The first row contains the WebP and PNG, before the 65-frame GIF.
        for x in [128., 384.] {
            assert!(
                out.shapes
                    .iter()
                    .any(|s| matches!(&s.shape, egui::Shape::Mesh(m)
                if ids.contains(&m.texture_id) && m.calc_bounds().contains(egui::pos2(x, 128.))))
            );
        }
        assert_eq!(
            std::fs::read_to_string(dir.path().join("prefs.toml")).unwrap(),
            prefs
        );
    }
}

#[test]
fn replacing_a_pending_webp_with_a_damaged_apng_keeps_the_still_and_frees_a_slot() {
    let dir = tempfile::tempdir().unwrap();
    let ctx = egui::Context::default();
    let mut v = grid(
        &ctx,
        dir.path(),
        "gif_thumbnails='visible'\ngif_preview_limit=2\ngif_workers=1",
    );
    let path = dir.path().join("replace.png");
    std::fs::copy("tests/animations/overlay.webp", &path).unwrap();
    v.session = OpenPaths::new(
        path.clone(),
        vec![
            dir.path().join("loop.gif"),
            "tests/animations/poster.png".into(),
        ],
        Depth::Shallow,
    )
    .open(&Default::default())
    .map(Some);
    wait_for_dispatch(&ctx, &mut v);

    // Keep the first frame and the next header, but truncate the final frame.
    let bytes = include_bytes!("../../tests/animations/poster.png");
    std::fs::write(&path, &bytes[..bytes.len() - 24]).unwrap();
    let occurrence = v
        .session
        .as_ref()
        .unwrap()
        .as_ref()
        .unwrap()
        .current_occurrence();
    v.gallery.arrived(&ctx, occurrence);

    let ids = wait_for_previews(&ctx, &mut v, 2);
    let out = draw_at(&ctx, &mut v, &[], SIZE);
    let first = egui::pos2(128., 128.);
    assert!(
        out.shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Mesh(mesh)
        if mesh.calc_bounds().contains(first) && !ids.contains(&mesh.texture_id)))
    );
    assert!(
        out.shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Path(mark)
        if mark.points.len() == 3 && mark.points.iter().all(|p| p.x < 40. && p.y < 40.)))
    );
    assert_eq!(v.gallery.preview_jobs(), 0);
}
