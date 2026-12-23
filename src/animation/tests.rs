use super::*;
use crate::test_ui::TestContext;
fn sample(repeat: gif::Repeat) -> Vec<u8> {
    let mut bytes = Vec::new();
    {
        let mut out =
            gif::Encoder::new(&mut bytes, 2, 1, &[255, 0, 0, 0, 255, 0, 0, 0, 255]).unwrap();
        out.set_repeat(repeat).unwrap();
        for (left, indices, dispose) in [
            (0, vec![0, 0], gif::DisposalMethod::Keep),
            (1, vec![1], gif::DisposalMethod::Previous),
            (0, vec![2], gif::DisposalMethod::Background),
            (1, vec![1], gif::DisposalMethod::Keep),
        ] {
            out.write_frame(&gif::Frame {
                width: indices.len() as _,
                height: 1,
                left,
                delay: 5,
                dispose,
                buffer: indices.into(),
                ..Default::default()
            })
            .unwrap();
        }
    }
    bytes
}
#[test]
fn partial_frames_restore_previous_and_clear_background() {
    let bytes = sample(gif::Repeat::Finite(2));
    let mut frames = GifFrames::open(&bytes[..], 4096, &Budget::new(1 << 20)).unwrap();
    assert_eq!(frames.repeat(), gif::Repeat::Finite(2));
    for (index, expected) in [
        [255, 0, 0, 255, 255, 0, 0, 255],
        [255, 0, 0, 255, 0, 255, 0, 255],
        [0, 0, 255, 255, 255, 0, 0, 255],
        [0, 0, 0, 0, 0, 255, 0, 255],
    ]
    .into_iter()
    .enumerate()
    {
        let frame = frames.next().unwrap();
        assert_eq!(frame.delay, Duration::from_millis(50));
        assert_eq!(frame.last, index == 3);
        assert_eq!(frame.pixels.as_raw(), &expected);
    }
}
#[test]
fn only_multiple_frames_offer_playback_even_with_misleading_names() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("still.jpg");
    let budget = Budget::new(1 << 20);
    let load = || crate::loading::load_foreground(&path, 4096, &budget, &false.into());
    image::RgbaImage::new(2, 1)
        .save_with_format(&path, image::ImageFormat::Gif)
        .unwrap();
    assert!(load().unwrap().2.animation.is_none());
    let bytes = sample(gif::Repeat::Infinite);
    std::fs::write(&path, &bytes).unwrap();
    assert!(load().unwrap().2.animation.is_some());
    assert!(crate::loading::load_foreground(&path, 1, &budget, &false.into()).is_err());
    assert!(
        crate::loading::load_foreground(&path, 4096, &Budget::new(1024), &false.into()).is_err()
    );
    std::fs::write(&path, &bytes[..bytes.len() / 2]).unwrap();
    assert!(load().is_err());
    assert!(budget.reserve(1 << 20).is_some());
}
#[test]
fn playback_respects_deadlines_suspension_and_encoded_repeats() {
    for repeat in [Repeat::Finite(0), Repeat::Finite(1), Repeat::Infinite] {
        let mut now = Instant::now();
        let delay = Duration::from_millis(50);
        let mut clock = Clock::new(
            Animation {
                format: Format::Gif,
                delay,
                repeat,
            },
            now,
        );
        for n in 1..=8 {
            assert_eq!(clock.wait(now, false), Some(delay));
            now += delay / 2;
            assert_eq!(clock.wait(now, true), None);
            now += Duration::from_secs(60);
            assert_eq!(clock.wait(now, false), Some(delay / 2));
            now += delay / 2;
            assert_eq!(clock.wait(now, false), Some(Duration::ZERO));
            clock.present(n % 4, n % 4 == 3, delay, now);
            if repeat == Repeat::Finite(0) && n == 3 || repeat == Repeat::Finite(1) && n == 7 {
                assert_eq!(clock.wait(now, false), None);
                break;
            }
            assert!(clock.playing);
        }
    }
}
#[test]
fn one_frame_ahead_supports_backward_seek_and_wrap_without_reading_again() {
    let bytes = sample(gif::Repeat::Infinite);
    let mut file = tempfile::NamedTempFile::new().unwrap();
    std::io::Write::write_all(&mut file, &bytes).unwrap();
    let budget = Budget::new(1 << 20);
    let cancelled = AtomicBool::new(false);
    let mut stream = Stream::new(file.path(), Format::Gif, [2, 1], &budget, &cancelled).unwrap();
    assert_eq!(stream.seek(Target::Index(1)).unwrap().index, 1);
    file.as_file().set_len(0).unwrap();
    assert_eq!(stream.seek(Target::Last).unwrap().index, 3);
    assert_eq!(stream.seek(Target::Index(0)).unwrap().index, 0);
    assert_eq!(stream.seek(Target::Index(2)).unwrap().index, 2);
    cancelled.store(true, Ordering::Relaxed);
    assert!(stream.seek(Target::Last).is_err());
    drop(stream);
    assert!(budget.reserve(1 << 20).is_some());
}
#[test]
fn commands_pause_step_wrap_resume_and_restart() {
    let now = Instant::now();
    let mut clock = Clock::new(
        Animation {
            format: Format::Gif,
            delay: Duration::from_secs(1),
            repeat: Repeat::Finite(1),
        },
        now,
    );
    clock.command(Command::Step(Direction::Back), now);
    assert_eq!(clock.forced(), Some(Target::Last));
    // The last frame hasn't arrived when the opposite step is requested.
    clock.command(
        Command::Step(Direction::Forward),
        now + Duration::from_millis(5),
    );
    assert_eq!(clock.forced(), None);
    assert!(!clock.playing);
    clock.command(Command::Step(Direction::Back), now);
    assert_eq!(clock.forced(), Some(Target::Last));
    assert!(!clock.playing);
    clock.present(3, true, Duration::from_secs(1), now);
    clock.command(Command::Step(Direction::Forward), now);
    assert_eq!(clock.forced(), Some(Target::Index(0)));
    assert!(!clock.playing);
    clock.present(0, false, Duration::from_secs(1), now);
    clock.command(Command::Toggle, now);
    assert_eq!(clock.forced(), None);
    assert!(clock.playing);
    clock.command(Command::Step(Direction::Forward), now);
    assert_eq!(clock.forced(), Some(Target::Index(1)));
    assert!(!clock.playing);
    clock.command(Command::Restart, now);
    assert_eq!(clock.forced(), Some(Target::Index(0)));
    assert!(clock.playing);
}
#[test]
fn viewer_windows_play_independently_and_navigation_discards_pending_frames() {
    use crate::loader::{Content, Loader};
    let ctx = egui::Context::default();
    let budget = Budget::new(1 << 20);
    let open = || {
        let mut loader = Loader::new(ctx.clone(), budget.clone());
        loader.request_window(
            &ctx,
            0,
            "tests/images/red.gif".into(),
            vec![],
            Instant::now(),
        );
        let deadline = Instant::now() + Duration::from_secs(3);
        while !matches!(loader.poll(&ctx, Instant::now()), Content::Image(_)) {
            assert!(Instant::now() < deadline);
            std::thread::yield_now();
        }
        loader
    };
    let mut a = open();
    let b = open();
    a.command(Command::Toggle);
    assert_eq!(a.playing(), Some(false));
    assert_eq!(b.playing(), Some(true));
    a.request_window(
        &ctx,
        0,
        "tests/images/red.png".into(),
        vec![],
        Instant::now(),
    );
    assert_eq!(a.playing(), None);
    a.clear(&ctx);
    assert_eq!(b.playing(), Some(true));
}
#[test]
fn full_size_pixels_are_independent_of_metadata_limits() {
    for repeat in [
        gif::Repeat::Finite(0),
        gif::Repeat::Finite(1),
        gif::Repeat::Infinite,
    ] {
        let bytes = full_size_gif(repeat);
        let mut frames = GifFrames::open(&bytes[..], 800, &Budget::new(8 << 20)).unwrap();
        assert_eq!(frames.repeat(), repeat);
        assert_eq!(
            frames.next().unwrap().pixels[(799, 599)].0,
            [255, 0, 0, 255]
        );
        assert_eq!(
            frames.next().unwrap().pixels[(799, 599)].0,
            [0, 255, 0, 255]
        );
    }
}

#[test]
fn viewer_uploads_two_passes_then_stops_and_restart_reuses_the_same_texture() {
    use crate::loader::{Content, Loader};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("two.gif");
    std::fs::write(&path, sample(gif::Repeat::Finite(1))).unwrap();
    let ctx = egui::Context::default();
    let mut loader = Loader::new(ctx.clone(), Budget::new(1 << 20));
    let mut now = Instant::now();
    loader.request_window(&ctx, 0, path, vec![], now);
    let deadline = now + Duration::from_secs(3);
    let mut uploads = Vec::new();
    let mut restarted = false;
    while uploads.len() < 9 {
        assert!(
            Instant::now() < deadline,
            "received {} uploads",
            uploads.len()
        );
        let out = ctx.test_pass(Default::default(), |ctx| {
            assert!(!matches!(loader.poll(ctx, now), Content::Error(_)));
        });
        for (id, delta) in out.uploads() {
            if delta.image.resolution() == [2, 1] {
                uploads.push(id);
            }
        }
        if uploads.len() == 8 && !restarted {
            assert_eq!(loader.playing(), Some(false));
            restarted = true;
            loader.command(Command::Restart);
        }
        now += Duration::from_millis(50);
        std::thread::yield_now();
    }
    assert!(uploads.iter().all(|id| *id == uploads[0]));
    assert_eq!(loader.playing(), Some(true));
}

#[test]
fn rapid_steps_in_one_input_batch_advance_for_each_tap() {
    check_steps(
        &[egui::Key::Period, egui::Key::Period],
        &[egui::Color32::BLUE, egui::Color32::RED],
    );
}

#[test]
fn opposite_steps_before_presentation_cancel_even_at_the_start() {
    // The following forward step must start from the original first frame.
    check_steps(
        &[egui::Key::Comma, egui::Key::Period, egui::Key::Period],
        &[egui::Color32::RED, egui::Color32::GREEN],
    );
}

fn check_steps(keys: &[egui::Key], expected: &[egui::Color32]) {
    use egui::{Event, Key};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("steps.gif");
    std::fs::write(&path, sample(gif::Repeat::Infinite)).unwrap();
    let ctx = egui::Context::default();
    let mut viewer = crate::ViewerConfig {
        store: None,
        budget: Budget::new(1 << 20),
        prefetch: [0; 2],
        alpha: false,
    }
    .viewer(&ctx, egui::ViewportId::ROOT);
    viewer.session = Ok(Some(crate::session::Session::single_file(path)));
    let mut draw = |keys: &[Key]| {
        let mut raw = egui::RawInput::default();
        for &key in keys {
            for pressed in [true, false] {
                raw.events.push(Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: Default::default(),
                });
            }
        }
        let out = ctx.test_ui(raw, |ui| viewer.draw(ui, None));
        out.uploads().find_map(|(_, delta)| {
            let egui::ImageData::Color(image) = &delta.image;
            (image.resolution() == [2, 1]).then(|| image.pixels().to_vec())
        })
    };
    let deadline = Instant::now() + Duration::from_secs(2);
    while draw(&[]).is_none() {
        assert!(Instant::now() < deadline);
    }
    let mut pixels = draw(keys);
    while pixels.as_deref() != Some(expected) {
        assert!(
            Instant::now() < deadline,
            "steps {keys:?} did not reach {expected:?}"
        );
        pixels = draw(&[]);
    }
    assert_eq!(viewer.loader.playing(), Some(false));
}

fn full_size_gif(repeat: gif::Repeat) -> Vec<u8> {
    let mut bytes = Vec::new();
    {
        let mut encoder = gif::Encoder::new(&mut bytes, 800, 600, &[255, 0, 0, 0, 255, 0]).unwrap();
        encoder.set_repeat(repeat).unwrap();
        for i in [0, 1] {
            encoder
                .write_frame(&gif::Frame {
                    width: 800,
                    height: 600,
                    buffer: vec![i; 800 * 600].into(),
                    ..Default::default()
                })
                .unwrap();
        }
    }
    bytes
}

#[test]
fn impossible_playback_is_a_hard_limit_even_on_prefetch_hits() {
    use crate::loader::{Content, Loader};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("two.gif");
    let bytes = full_size_gif(gif::Repeat::Infinite);
    for prefetch in [false, true] {
        std::fs::write(&path, &bytes).unwrap();
        let ctx = egui::Context::default();
        let budget = Budget::new(8 << 20);
        // The 800 by 600 first frame fits, including decoder scratch.
        assert!(crate::loading::load_thumbnail(&path, 128, 4096, &budget, &false.into()).is_ok());
        let mut loader = Loader::new(ctx.clone(), budget);
        let deadline = Instant::now() + Duration::from_secs(3);
        let neighbor = dir.path().join("neighbor.png");
        if prefetch {
            std::fs::copy("tests/images/red.png", &neighbor).unwrap();
            loader.request_window(
                &ctx,
                0,
                neighbor.clone(),
                vec![path.clone()],
                Instant::now(),
            );
            while loader.draining() {
                assert!(Instant::now() < deadline);
                loader.poll(&ctx, Instant::now());
                std::thread::yield_now();
            }
            assert!(loader.showing_image());
            let _ = ctx.test_pass(Default::default(), |_| {});
            // Only cached pixels can now serve either request.
            std::fs::remove_file(&path).unwrap();
            std::fs::remove_file(&neighbor).unwrap();
        }
        loader.request_window(
            &ctx,
            0,
            path.clone(),
            vec![neighbor.clone()],
            Instant::now(),
        );
        loop {
            assert!(Instant::now() < deadline);
            if let Content::Error(error) = loader.poll(&ctx, Instant::now()) {
                assert_eq!(error.reason, "Image too large");
                assert_eq!(error.budget_shortfall, None);
                break;
            }
            let _ = ctx.test_pass(Default::default(), |_| {});
            std::thread::yield_now();
        }

        if prefetch {
            loader.request_window(&ctx, 0, neighbor, vec![], Instant::now());
            assert!(matches!(
                loader.poll(&ctx, Instant::now()),
                Content::Image(_)
            ));
        }
    }
}

#[test]
fn held_step_keys_wrap_without_queueing_repeats_behind_a_slow_seek() {
    use egui::{Event, Key, RawInput};
    for (key, first, second) in [(Key::Comma, 3, 2), (Key::Period, 1, 2)] {
        let ctx = egui::Context::default();
        let now = Instant::now();
        let delay = Duration::from_secs(1);
        let mut clock = Clock::new(
            Animation {
                format: Format::Gif,
                delay,
                repeat: Repeat::Infinite,
            },
            now,
        );
        let input = |clock: &mut Clock, pressed| {
            let raw = RawInput {
                events: vec![Event::Key {
                    key,
                    pressed,
                    physical_key: None,
                    repeat: false,
                    modifiers: Default::default(),
                }],
                ..Default::default()
            };
            let _ = ctx.test_pass(raw, |ctx| {
                crate::menu::animation_shortcuts(ctx, false, |cmd| clock.command(cmd, now))
            });
        };
        input(&mut clock, true);
        assert_eq!(
            clock.forced(),
            Some(if first == 3 {
                Target::Last
            } else {
                Target::Index(first)
            })
        );
        clock.present(first, first == 3, delay, now);
        for _ in 0..50 {
            input(&mut clock, true);
        }
        assert_eq!(clock.forced(), Some(Target::Index(second)));
        clock.present(second, false, delay, now);
        assert_eq!(clock.forced(), None);
        input(&mut clock, true);
        assert!(clock.forced().is_some());
        input(&mut clock, false);
        assert_eq!(clock.forced(), None);
        assert!(!clock.playing);
    }
}

#[test]
fn menu_or_focus_loss_ends_held_steps_and_repeats_cannot_start_a_new_hold() {
    let ctx = egui::Context::default();
    let now = Instant::now();
    let delay = Duration::from_secs(1);
    let animation = Animation {
        format: Format::Gif,
        delay,
        repeat: Repeat::Infinite,
    };
    let mut clock = Clock::new(animation, now);
    for menu in [true, false] {
        clock.command(Command::Step(Direction::Back), now);
        clock.present(3, true, delay, now);
        clock.command(Command::Repeat(Direction::Back), now);
        assert!(clock.forced().is_some());
        let raw = egui::RawInput {
            focused: menu,
            ..Default::default()
        };
        let _ = ctx.test_pass(raw, |ctx| {
            crate::menu::animation_shortcuts(ctx, menu, |cmd| clock.command(cmd, now))
        });
        clock.command(Command::Repeat(Direction::Back), now);
        assert_eq!(clock.forced(), None);
        assert!(!clock.playing);
    }
    let mut next = Clock::new(animation, now);
    next.command(Command::Repeat(Direction::Back), now);
    assert!(next.playing);
    assert_eq!(next.forced(), None);
}

#[test]
fn releasing_the_previous_direction_keeps_the_new_hold() {
    use egui::{Event, Key, RawInput};
    let ctx = egui::Context::default();
    let now = Instant::now();
    let mut clock = Clock::new(
        Animation {
            format: Format::Gif,
            delay: Duration::from_secs(1),
            repeat: Repeat::Infinite,
        },
        now,
    );
    for (key, pressed) in [
        (Key::Comma, true),
        (Key::Period, true),
        (Key::Comma, false),
        (Key::Period, true),
    ] {
        let raw = RawInput {
            events: vec![Event::Key {
                key,
                pressed,
                physical_key: None,
                repeat: false,
                modifiers: Default::default(),
            }],
            ..Default::default()
        };
        let _ = ctx.test_pass(raw, |ctx| {
            crate::menu::animation_shortcuts(ctx, false, |cmd| clock.command(cmd, now))
        });
    }
    assert_eq!(clock.forced(), Some(Target::Index(1)));
}

#[test]
fn gif_missing_and_short_delays_use_100ms_without_changing_longer_frames() {
    // A one-pixel GIF with optional graphic control extensions. Omit the
    // extension both at the start and after a frame with a long delay.
    let mut bytes = b"GIF89a\x01\0\x01\0\x80\0\0\0\0\0\xff\xff\xff".to_vec();
    for delay in [None, Some(45), None, Some(0), Some(1), Some(2), Some(7)] {
        if let Some(cs) = delay {
            bytes.extend_from_slice(&[0x21, 0xf9, 4, 0, cs, 0, 0, 0]);
        }
        // Image descriptor and LZW data for a single black pixel.
        bytes.extend_from_slice(&[0x2c, 0, 0, 0, 0, 1, 0, 1, 0, 0, 2, 2, 0x44, 1, 0]);
    }
    bytes.push(0x3b);
    let mut frames = GifFrames::open(&bytes[..], 1, &Budget::new(1 << 20)).unwrap();
    let delays = std::array::from_fn(|_| frames.next().unwrap().delay.as_millis());
    assert_eq!(delays, [100, 450, 100, 100, 100, 20, 70]);
}
mod webp;
