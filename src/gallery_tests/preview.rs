use super::*;

pub(super) fn displayed_mesh(out: &egui::FullOutput) -> Option<&egui::Mesh> {
    out.shapes.iter().find_map(|s| match &s.shape {
        egui::Shape::Mesh(mesh) if mesh.texture_id != egui::TextureId::default() => {
            Some(mesh.as_ref())
        }
        _ => None,
    })
}

fn loading_cue(out: &egui::FullOutput) -> bool {
    out.shapes.iter().any(|s| {
        matches!(&s.shape, egui::Shape::Text(t) if t.galley.text()=="Loading…")
            || matches!(&s.shape, egui::Shape::Circle(c) if c.radius == 4.5)
    })
}

#[test]
fn preview_keeps_zoom_and_pan_through_a_reduced_final_image() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("wide.png");
    image::RgbaImage::new(768, 384).save(&path).unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    let (loader, requests) = loader::controlled();
    v.loader = loader;
    v.session = Ok(Some(session::Session::single_file(path)));
    v.gallery.visible = true;
    let id = wait_for_gallery_texture(&ctx, &mut v, 256);
    draw(&ctx, &mut v, &[Key::Enter]);
    let first = gallery_page(&ctx, &mut v, 0.);
    let mesh = displayed_mesh(&first).unwrap();
    assert_eq!(mesh.texture_id, id);
    assert_eq!(mesh.calc_bounds().size(), egui::vec2(256., 128.));
    assert!(!loading_cue(&first));
    assert!(v.loader.file_info().is_none());
    let (_, finish) = requests.try_recv().unwrap();
    draw(&ctx, &mut v, &[Key::Num1, Key::Plus]);
    std::thread::sleep(std::time::Duration::from_millis(155));
    let before = ctx.test_ui(
        egui::RawInput {
            events: vec![
                Event::PointerButton {
                    pos: egui::pos2(90., 90.),
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Default::default(),
                },
                Event::PointerMoved(egui::pos2(110., 100.)),
            ],
            ..Default::default()
        },
        |ui| v.draw(ui, None),
    );
    assert!(!loading_cue(&before));
    let target = displayed_mesh(&before).unwrap().calc_bounds();
    assert_eq!(target.size(), egui::vec2(960., 480.));
    assert_eq!(target.center(), egui::pos2(276., 138.));
    finish
        .send(Ok((
            egui::ColorImage::filled([384, 192], Color32::RED),
            memory::Budget::new(1 << 20).reserve(1 << 20).unwrap(),
            loading::ImageMetadata {
                reduced_from: Some([768, 384]),
                ..Default::default()
            },
        )))
        .unwrap();
    let after = ctx.test_ui(Default::default(), |ui| v.draw(ui, None));
    assert!(after.textures_delta.free.contains(&id));
    assert!(!loading_cue(&after));
    assert_eq!(displayed_mesh(&after).unwrap().calc_bounds(), target);
    let next = ctx.test_ui(Default::default(), |ui| v.draw(ui, None));
    assert_eq!(displayed_mesh(&next).unwrap().calc_bounds(), target);
}

#[test]
#[ignore = "manual timing comparison with synthetic local files"]
fn measure_gallery_preview() {
    let dir = tempfile::tempdir().unwrap();
    let fixture = image::RgbImage::from_fn(1536, 1024, |x, y| {
        image::Rgb([x as u8, y as u8, (x ^ y) as u8])
    });
    for extension in ["jpg", "png"] {
        let path = dir.path().join(format!("gradient.{extension}"));
        fixture.save(&path).unwrap();
        for run in 0..4 {
            for reuse in [false, true] {
                let ctx = egui::Context::default();
                let budget = memory::Budget::new(64 << 20);
                let mut v = ViewerConfig {
                    store: None,
                    budget: budget.clone(),
                    prefetch: [0; 2],
                    alpha: false,
                }
                .viewer(&ctx, egui::ViewportId::ROOT);
                v.session = Ok(Some(session::Session::single_file(path.clone())));
                v.gallery.visible = true;
                let id = wait_for_gallery_texture(&ctx, &mut v, 256);
                // Both paths start with the same warm file and gallery.
                // Discard the texture at exit to reproduce the old behavior.
                let start = Instant::now();
                let _ = ctx.test_pass(Default::default(), |ctx| {
                    let session = v.session.as_ref().unwrap().as_ref().unwrap();
                    if reuse {
                        v.gallery.open_current(ctx, session);
                    } else {
                        v.gallery.close(ctx);
                    }
                });
                let mut first = None;
                let mut peak = 0;
                loop {
                    let out = gallery_page(&ctx, &mut v, 0.);
                    let elapsed = start.elapsed();
                    if let Err(used) = budget.try_reserve(budget.limit()) {
                        peak = peak.max(used);
                    }
                    if let Some(mesh) = displayed_mesh(&out) {
                        let useful = *first.get_or_insert(elapsed);
                        if mesh.texture_id != id {
                            println!(
                                "{extension} run={run} reuse={reuse} first={useful:.2?} final={elapsed:.2?} sampled_budget_bytes={peak}"
                            );
                            break;
                        }
                    }
                    assert!(elapsed.as_secs() < 15);
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
            }
        }
    }
}

#[test]
fn repeated_paths_never_receive_an_obsolete_preview_or_completion() {
    for replace_session in [false, true] {
        let path = PathBuf::from("tests/images/corners-rotate.png");
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx, None);
        let (loader, requests) = loader::controlled();
        v.loader = loader;
        v.session = OpenPaths::new(path.clone(), vec![path.clone()], Depth::Shallow)
            .open(&Default::default())
            .map(Some);
        v.gallery.visible = true;
        let id = wait_for_gallery_texture(&ctx, &mut v, 2);
        draw(&ctx, &mut v, &[Key::Enter]);
        let out = gallery_page(&ctx, &mut v, 0.);
        let mesh = displayed_mesh(&out).unwrap();
        assert_eq!(mesh.texture_id, id);
        let bounds = mesh.calc_bounds();
        assert_eq!(bounds.center(), egui::pos2(128., 128.));
        assert_eq!(bounds.height(), 256.);
        assert!((bounds.width() - 170.667).abs() < 0.001);
        let (_, late) = requests.try_recv().unwrap();
        let mut input = egui::RawInput::default();
        if replace_session {
            input
                .dropped_files
                .push(crate::session::dropped(path.clone()));
        } else {
            input.events.push(Event::Key {
                key: Key::ArrowRight,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Default::default(),
            });
        }
        let out = ctx.test_ui(input, |ui| v.draw(ui, None));
        assert!(out.textures_delta.free.contains(&id));
        assert!(displayed_mesh(&out).is_none());
        late.send(Ok((
            egui::ColorImage::filled([2, 3], Color32::RED),
            memory::Budget::new(96).reserve(96).unwrap(),
            Default::default(),
        )))
        .unwrap();
        let deadline = Instant::now() + std::time::Duration::from_secs(2);
        loop {
            let out = gallery_page(&ctx, &mut v, 0.);
            assert!(displayed_mesh(&out).is_none());
            if let Ok((requested, finish)) = requests.try_recv() {
                assert_eq!(requested, path);
                finish
                    .send(Err(loading::LoadError::new(&path, "Decode failed")))
                    .unwrap();
                break;
            }
            assert!(Instant::now() < deadline);
        }
        let out = gallery_page(&ctx, &mut v, 0.);
        assert!(v.loader.showing_error());
        assert!(!loading_cue(&out));
        assert!(displayed_mesh(&out).is_none());
    }
}

#[test]
fn ready_small_image_or_failure_skips_preview_and_cue() {
    let path = PathBuf::from("tests/images/corners-rotate.png");
    for success in [true, false] {
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx, None);
        v.session = Ok(Some(session::Session::single_file(path.clone())));
        v.gallery.visible = true;
        let id = wait_for_gallery_texture(&ctx, &mut v, 2);
        v.loader = loader::immediate(if success {
            Ok((
                egui::ColorImage::filled([2, 3], Color32::RED),
                memory::Budget::new(96).reserve(96).unwrap(),
                Default::default(),
            ))
        } else {
            Err(loading::LoadError::new(&path, "Decode failed"))
        });
        draw(&ctx, &mut v, &[Key::Enter]);
        let out = gallery_page(&ctx, &mut v, 0.);
        assert!(out.textures_delta.free.contains(&id));
        assert!(!loading_cue(&out));
        assert_eq!(v.loader.showing_image(), success);
        assert_eq!(v.loader.showing_error(), !success);
        assert!(displayed_mesh(&out).is_none_or(|mesh| mesh.texture_id != id));
    }
}

#[test]
fn activating_the_current_thumbnail_respects_actual_size() {
    for enter in [true, false] {
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx, None);
        let mut session = session::Session::single_file("tests/images/corners-rotate.png".into());
        session.view.actual_size();
        let zoomed = session.view.update(
            egui::vec2(2., 3.),
            egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(256., 256.)),
            1.,
            &[Event::Zoom(2.)],
        );
        assert_eq!(zoomed.height(), 6.);
        v.session = Ok(Some(session));
        let (loader, _requests) = loader::controlled();
        v.loader = loader;
        v.gallery.visible = true;
        wait_for_gallery_texture(&ctx, &mut v, 2);
        if enter {
            draw(&ctx, &mut v, &[Key::Enter]);
        } else {
            let _ = click(&ctx, &mut v, 45.);
        }
        assert!(!v.gallery.visible);
        let out = gallery_page(&ctx, &mut v, 0.);
        assert_eq!(displayed_mesh(&out).unwrap().calc_bounds().height(), 3.);
    }
}

#[test]
fn gallery_round_trips_keep_actual_size_of_a_reduced_image() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("wide.png");
    image::RgbaImage::new(768, 384).save(&path).unwrap();
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.session = Ok(Some(session::Session::single_file(path)));
    let reduced = || {
        Ok((
            egui::ColorImage::filled([384, 192], Color32::RED),
            memory::Budget::new(1 << 20).reserve(1 << 20).unwrap(),
            loading::ImageMetadata {
                reduced_from: Some([768, 384]),
                ..Default::default()
            },
        ))
    };
    v.loader = loader::immediate(reduced());
    draw(&ctx, &mut v, &[Key::Num1]);
    let width = |v: &mut Viewer| {
        displayed_mesh(&gallery_page(&ctx, v, 0.))
            .unwrap()
            .calc_bounds()
            .width()
    };
    assert_eq!(width(&mut v), 384.);
    for ready in [true, false, false] {
        draw(&ctx, &mut v, &[Key::G]);
        wait_for_gallery_texture(&ctx, &mut v, 256);
        draw(&ctx, &mut v, &[Key::G]);
        if ready {
            v.loader = loader::immediate(reduced());
        } else {
            let (loader, requests) = loader::controlled();
            v.loader = loader;
            assert_eq!(width(&mut v), 384.);
            requests.try_recv().unwrap().1.send(reduced()).unwrap();
        }
        assert_eq!(width(&mut v), 384.);
    }
}

#[test]
fn sorting_keeps_the_pending_preview_with_its_occurrence() {
    let path = PathBuf::from("tests/images/corners-rotate.png");
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    let (loader, requests) = loader::controlled();
    v.loader = loader;
    v.session = OpenPaths::new(path.clone(), vec!["a.png".into(), path], Depth::Shallow)
        .open(&Default::default())
        .map(Some);
    v.gallery.visible = true;
    let id = wait_for_gallery_texture(&ctx, &mut v, 2);
    draw(&ctx, &mut v, &[Key::Enter]);
    let first = gallery_page(&ctx, &mut v, 0.);
    assert_eq!(displayed_mesh(&first).unwrap().texture_id, id);
    let (_, finish) = requests.try_recv().unwrap();
    v.session
        .as_mut()
        .unwrap()
        .as_mut()
        .unwrap()
        .request_sort(Sort::Name);
    let deadline = Instant::now() + std::time::Duration::from_secs(2);
    loop {
        let out = gallery_page(&ctx, &mut v, 0.);
        assert_eq!(displayed_mesh(&out).map(|m| m.texture_id), Some(id));
        let session = v.session.as_ref().unwrap().as_ref().unwrap();
        if session.pending_since().is_none() {
            assert_eq!(session.index(), 1);
            break;
        }
        assert!(Instant::now() < deadline);
    }
    drop(finish);
    let out = gallery_page(&ctx, &mut v, 0.);
    assert!(out.textures_delta.free.contains(&id));
    assert!(v.loader.showing_error());
}

#[test]
fn gif_controls_start_only_after_the_still_preview_is_replaced() {
    let path = PathBuf::from("tests/images/red.gif");
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    let (loader, requests) = loader::controlled();
    v.loader = loader;
    v.session = Ok(Some(session::Session::single_file(path.clone())));
    v.gallery.visible = true;
    let id = wait_for_gallery_texture(&ctx, &mut v, 4);
    draw(&ctx, &mut v, &[Key::Enter]);
    draw(&ctx, &mut v, &[Key::Space]);
    let still = gallery_page(&ctx, &mut v, 0.);
    assert_eq!(displayed_mesh(&still).unwrap().texture_id, id);
    assert_eq!(v.loader.playing(), None);

    let (_, finish) = requests.try_recv().unwrap();
    let (pixels, hold, metadata) = loading::load_foreground(
        &path,
        4096,
        &memory::Budget::new(32 << 20),
        &Default::default(),
    )
    .unwrap();
    finish
        .send(Ok((
            egui::ColorImage::from_rgba_unmultiplied([4, 4], &pixels),
            hold,
            metadata,
        )))
        .unwrap();
    let animated = gallery_page(&ctx, &mut v, 0.);
    assert!(animated.textures_delta.free.contains(&id));
    assert_ne!(displayed_mesh(&animated).unwrap().texture_id, id);
    assert_eq!(v.loader.playing(), Some(true));
    draw(&ctx, &mut v, &[Key::Space]);
    assert_eq!(v.loader.playing(), Some(false));
    draw(&ctx, &mut v, &[Key::Period]);
    assert_eq!(v.loader.playing(), Some(false));
    draw(&ctx, &mut v, &[Key::Home]);
    assert_eq!(v.loader.playing(), Some(true));
    draw(&ctx, &mut v, &[Key::G]);
    assert_eq!(v.loader.playing(), None);
}

#[test]
fn gif_playback_waits_for_preview_memory_without_a_second_decode() {
    // The 4 × 4 first frame fits beside the thumbnail. Playback needs
    // the entire budget, including the thumbnail's 128 bytes.
    check_gif_admission("tests/images/red.gif".into(), 4, (256 << 10) + 24 * 16);
}

#[test]
fn gif_playback_reclaims_filmstrip_without_a_second_decode() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("large.gif");
    {
        let file = std::fs::File::create(&path).unwrap();
        let mut encoder = gif::Encoder::new(file, 200, 200, &[255, 0, 0, 0, 255, 0]).unwrap();
        encoder.set_repeat(gif::Repeat::Infinite).unwrap();
        for i in [0, 1] {
            encoder
                .write_frame(&gif::Frame {
                    width: 200,
                    height: 200,
                    buffer: vec![i; 40000].into(),
                    delay: 10,
                    ..Default::default()
                })
                .unwrap();
        }
    }
    // Even after the tile retires, the strip leaves playback 64 bytes short.
    check_gif_admission(path, 200, (256 << 10) + 24 * 40_000 + 7200 - 64);
}

fn check_gif_admission(path: PathBuf, side: usize, limit: u64) {
    let budget = memory::Budget::new(limit);
    let ctx = egui::Context::default();
    let mut v = ViewerConfig {
        store: None,
        budget: budget.clone(),
        prefetch: [0; 2],
        alpha: false,
    }
    .viewer(&ctx, egui::ViewportId::ROOT);
    let (loader, requests) = loader::controlled();
    v.loader = loader;
    v.gallery.apply_thumbnail_size(128);
    v.session = Ok(Some(session::Session::single_file(path.clone())));
    v.gallery.visible = true;
    let id = wait_for_gallery_texture(&ctx, &mut v, side.min(128));
    draw(&ctx, &mut v, &[Key::Enter]);
    let first = gallery_page(&ctx, &mut v, 0.);
    assert_eq!(displayed_mesh(&first).unwrap().texture_id, id);
    let (_, finish) = requests.try_recv().unwrap();
    let (pixels, hold, metadata) =
        loading::load_foreground(&path, 4096, &budget, &Default::default()).unwrap();
    finish
        .send(Ok((
            egui::ColorImage::from_rgba_unmultiplied([side, side], &pixels),
            hold,
            metadata,
        )))
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(155));
    let retiring = gallery_page(&ctx, &mut v, 0.);
    assert_eq!(displayed_mesh(&retiring).unwrap().texture_id, id);
    assert!(!loading_cue(&retiring));
    assert!(retiring.textures_delta.free.contains(&id));
    let admitted = gallery_page(&ctx, &mut v, 0.);
    assert!(requests.try_recv().is_err(), "foreground GIF was reopened");
    assert_eq!(v.loader.playing(), Some(true));
    assert!(!loading_cue(&admitted));
    assert_ne!(displayed_mesh(&admitted).unwrap().texture_id, id);
}

#[test]
fn delayed_pipe_keeps_the_same_viewer_and_geometry_after_the_deadline() {
    use std::{
        io::{BufReader, Write},
        os::unix::net::UnixStream,
        time::{Duration, Instant},
    };
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    v.session = Ok(None);
    let (reader, mut producer) = UnixStream::pair().unwrap();
    v.stdin = Some(path_stream::PathStream::start(&ctx, b'\n', move || {
        BufReader::new(reader)
    }));
    let start = Instant::now();
    let choice = v.first_selection(&ctx, start, memory::Budget::new(loading::BUDGET));
    assert!(matches!(choice, StartupSize::Gallery));
    assert!(start.elapsed() >= Duration::from_millis(150));
    writeln!(producer, "tests/images/corners-rotate.png").unwrap();
    drop(producer);
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let frame = draw_at(&ctx, &mut v, &[], egui::vec2(740., 510.));
        assert!(
            !frame.viewport_output[&egui::ViewportId::ROOT]
                .commands
                .iter()
                .any(|cmd| matches!(cmd, ViewportCommand::InnerSize(_)))
        );
        if displayed_mesh(&frame).is_some() {
            break;
        }
        assert!(Instant::now() < deadline);
    }
    assert_eq!(
        v.session.unwrap().unwrap().current(),
        std::path::Path::new("tests/images/corners-rotate.png")
    );
}

#[test]
fn decoded_image_fits_the_existing_window_without_resizing_it() {
    for size in [egui::vec2(480., 280.), egui::vec2(160., 80.)] {
        let dir = tempfile::tempdir().unwrap();
        let store = pureviewer::preferences::Store::new(dir.path().join("preferences.toml"));
        store.try_set_gallery_window_size([1100, 700]).unwrap();
        let ctx = egui::Context::default();
        let mut v = viewer(&ctx, Some(store.clone()));
        v.session = Ok(Some(session::Session::single_file("wide.png".into())));
        v.loader = loader::immediate(Ok((
            egui::ColorImage::filled([320, 160], Color32::RED),
            memory::Budget::new(1 << 20).reserve(320 * 160 * 4).unwrap(),
            Default::default(),
        )));
        let mut frame = |size| {
            let mut input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                ..Default::default()
            };
            let root = input.viewports.get_mut(&egui::ViewportId::ROOT).unwrap();
            root.monitor_size = Some(egui::vec2(1512., 982.));
            root.native_pixels_per_point = Some(2.);
            ctx.test_ui(input, |ui| v.draw(ui, None))
        };
        let first = frame(size);
        assert!(
            !first.viewport_output[&egui::ViewportId::ROOT]
                .commands
                .iter()
                .any(|cmd| matches!(cmd, ViewportCommand::InnerSize(_)))
        );
        assert_eq!(
            displayed_mesh(&first).unwrap().calc_bounds().size(),
            egui::vec2(size.x, size.x / 2.)
        );
        let enlarged = frame(egui::vec2(800., 500.));
        assert_eq!(
            displayed_mesh(&enlarged).unwrap().calc_bounds().size(),
            egui::vec2(800., 400.)
        );
        assert!(
            !enlarged.viewport_output[&egui::ViewportId::ROOT]
                .commands
                .iter()
                .any(|cmd| matches!(cmd, ViewportCommand::InnerSize(_)))
        );
        drop(v);
        assert_eq!(store.read().unwrap().gallery_window_size, Some([1100, 700]));
    }
}

#[test]
fn empty_image_wait_shows_three_dots_then_clears_on_navigation() {
    let ctx = egui::Context::default();
    let mut v = viewer(&ctx, None);
    let (loader, _requests) = loader::controlled();
    v.loader = loader;
    let size = egui::vec2(512., 256.);
    let dots = |frame: &egui::FullOutput| {
        frame
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Circle(c) if c.radius == 4.5 => Some(c.center),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert!(dots(&draw_at(&ctx, &mut v, &[], size)).is_empty());
    std::thread::sleep(std::time::Duration::from_millis(155));
    let frame = draw_at(&ctx, &mut v, &[], size);
    let wave = dots(&frame);
    assert_eq!(wave.len(), 3);
    assert_eq!(wave[1].x, 256.);
    assert!(wave.iter().all(|p| (118. ..=128.).contains(&p.y)));
    ctx.global_style_mut(|style| style.animation_time = 0.);
    let reduced = draw_at(&ctx, &mut v, &[], size);
    assert!(dots(&reduced).is_empty());
    assert!(loading_cue(&reduced));
    ctx.global_style_mut(|style| style.animation_time = 0.1);
    assert!(dots(&draw_at(&ctx, &mut v, &[Key::ArrowRight], size)).is_empty());
}
