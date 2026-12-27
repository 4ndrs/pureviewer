use super::*;
use std::time::Duration;

#[test]
#[ignore = "requires libmpv and the resolution fixtures under PUREVIEWER_TEST_CLIPS"]
fn video_resolution_default() {
    check_clips(true);
}

#[test]
#[ignore = "requires libmpv and the resolution fixtures under PUREVIEWER_TEST_CLIPS"]
fn video_resolution_original() {
    check_clips(false);
}

fn check_clips(limited: bool) {
    if !crate::video::test_process_with_limit(true, limited) {
        return;
    }
    let dir = PathBuf::from(std::env::var_os("PUREVIEWER_TEST_CLIPS").unwrap());
    let ctx = egui::Context::default();
    // egui defaults to a 2048 px texture limit without a graphics backend.
    ctx.test_pass(
        egui::RawInput {
            max_texture_side: Some(8192),
            ..Default::default()
        },
        |_| {},
    );
    let mut v = viewer(&ctx, None);
    v.show_file_info = true;
    v.session = OpenPaths::new(
        dir.join("1920x1080.mp4"),
        ["3840x2160.mp4", "4608x1152.mp4", "bars.webm"]
            .map(|file| dir.join(file))
            .into(),
        Depth::Shallow,
    )
    .open(&Default::default())
    .map(Some);
    let mut previous = std::sync::Weak::new();
    for (source, capped, uncapped) in [
        ([1920, 1080], [1280, 720], [1920, 1080]),
        ([3840, 2160], [1280, 720], [3840, 2160]),
        ([4608, 1152], [1280, 320], [4096, 1024]),
        ([160, 90], [160, 90], [160, 90]),
    ] {
        let start = Instant::now();
        let size = if limited { capped } else { uncapped };
        let [w, h] = size;
        let [ow, oh] = source;
        let info = if size == source {
            format!("{w} × {h}")
        } else {
            format!("Reduced {w} × {h} (original {ow} × {oh})")
        };
        let mut frames = 0;
        while frames < 4 {
            let frame = draw_at(&ctx, &mut v, &[], egui::vec2(1024., 512.));
            assert!(!v.loader.showing_error());
            if frame
                .uploads()
                .any(|(_, upload)| upload.image.resolution() == size)
            {
                assert!(previous.upgrade().is_none());
                frames += 1;
            }
            assert!(
                start.elapsed() < Duration::from_secs(8),
                "missing frames for {info}"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        let elapsed = start.elapsed();
        let frame = draw_at(&ctx, &mut v, &[], egui::vec2(1024., 512.));
        assert!(
            frame.shapes.iter().any(
                |s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.text().starts_with(&info))
            ),
            "missing {info}"
        );
        previous = v.loader.clip.as_ref().unwrap().worker();
        if ow > 160 {
            draw(&ctx, &mut v, &[Key::Space]);
            let seek = Instant::now();
            draw(&ctx, &mut v, &[Key::L]);
            let clip = v.loader.clip.as_ref().unwrap();
            assert!(clip.seek_pending());
            // The UI previews the destination until mpv reports the new clock.
            let target = clip.playback_position();
            assert!(target >= 5.);
            loop {
                let clip = v.loader.clip.as_ref().unwrap();
                let pending = clip.seek_pending();
                let time = clip.playback_position();
                assert!(
                    seek.elapsed() < Duration::from_secs(5),
                    "{info}: paused seek to {target} stalled at {time:?}"
                );
                if !pending && (time - target).abs() < 0.1 {
                    break;
                }
                draw(&ctx, &mut v, &[]);
                std::thread::sleep(Duration::from_millis(5));
            }
            eprintln!(
                "{info}: four frames in {elapsed:?}, paused seek in {:?}",
                seek.elapsed()
            );
        }
        draw(&ctx, &mut v, &[Key::ArrowRight]);
    }
}
