use super::*;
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
    let mut frames = Frames::open(&bytes[..], 4096, &Budget::new(1 << 20)).unwrap();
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
    for repeat in [
        gif::Repeat::Finite(0),
        gif::Repeat::Finite(1),
        gif::Repeat::Infinite,
    ] {
        let mut now = Instant::now();
        let delay = Duration::from_millis(50);
        let mut clock = Clock::new(Animation { delay, repeat }, now);
        for n in 1..=8 {
            assert_eq!(clock.wait(now, false), Some(delay));
            now += delay / 2;
            assert_eq!(clock.wait(now, true), None);
            now += Duration::from_secs(60);
            assert_eq!(clock.wait(now, false), Some(delay / 2));
            now += delay / 2;
            assert_eq!(clock.wait(now, false), Some(Duration::ZERO));
            clock.present(n % 4, n % 4 == 3, delay, now);
            if repeat == gif::Repeat::Finite(0) && n == 3
                || repeat == gif::Repeat::Finite(1) && n == 7
            {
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
    let mut stream = Stream::new(file.path(), [2, 1], &budget, &cancelled).unwrap();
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
            delay: Duration::from_secs(1),
            repeat: gif::Repeat::Finite(1),
        },
        now,
    );
    assert_eq!(clock.command(Command::Back, now), Some(Target::Last));
    assert!(!clock.playing);
    clock.present(3, true, Duration::from_secs(1), now);
    assert_eq!(clock.command(Command::Forward, now), Some(Target::Index(0)));
    assert!(!clock.playing);
    clock.present(0, false, Duration::from_secs(1), now);
    assert_eq!(clock.command(Command::Toggle, now), None);
    assert!(clock.playing);
    assert_eq!(clock.command(Command::Forward, now), Some(Target::Index(1)));
    assert!(!clock.playing);
    assert_eq!(clock.command(Command::Restart, now), Some(Target::Index(0)));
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
        let mut bytes = Vec::new();
        {
            let mut encoder =
                gif::Encoder::new(&mut bytes, 800, 600, &[255, 0, 0, 0, 255, 0]).unwrap();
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
        let mut frames = Frames::open(&bytes[..], 800, &Budget::new(8 << 20)).unwrap();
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
        let out = ctx.run(Default::default(), |ctx| {
            assert!(!matches!(loader.poll(ctx, now), Content::Error(_)));
        });
        for (id, delta) in out.textures_delta.set {
            if delta.image.size() == [2, 1] {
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
