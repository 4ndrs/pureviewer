use super::*;

fn sample(poster: bool, plays: u32) -> Vec<u8> {
    let mut bytes = vec![];
    let mut encoder = png::Encoder::new(&mut bytes, 2, 1);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_animated(4, plays).unwrap();
    encoder.set_sep_def_img(poster).unwrap();
    let mut out = encoder.write_header().unwrap();
    if poster {
        out.write_image_data(&[255; 8]).unwrap();
    }
    out.set_frame_delay(1, 4).unwrap();
    out.write_image_data(&[255, 0, 0, 255, 255, 0, 0, 255])
        .unwrap();
    out.set_frame_dimension(1, 1).unwrap();
    out.set_frame_position(1, 0).unwrap();
    out.set_frame_delay(2, 0).unwrap();
    out.set_dispose_op(png::DisposeOp::Previous).unwrap();
    out.set_blend_op(png::BlendOp::Over).unwrap();
    out.write_image_data(&[0, 0, 255, 128]).unwrap();
    out.set_frame_position(0, 0).unwrap();
    out.set_dispose_op(png::DisposeOp::Background).unwrap();
    out.set_blend_op(png::BlendOp::Source).unwrap();
    out.write_image_data(&[0, 255, 0, 128]).unwrap();
    out.set_frame_position(1, 0).unwrap();
    out.write_image_data(&[0; 4]).unwrap();
    out.finish().unwrap();
    bytes
}

#[test]
fn apng_opens_on_the_first_animation_frame_even_with_a_poster() {
    use crate::loading::{load_foreground, load_thumbnail};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("photo.jpg");
    let budget = Budget::new(4 << 20);
    for poster in [true, false] {
        std::fs::write(&path, sample(poster, 2)).unwrap();
        for (pixels, _, metadata) in [
            load_foreground(&path, 4096, &budget, &false.into()).unwrap(),
            load_thumbnail(&path, 256, 4096, &budget, &false.into()).unwrap(),
        ] {
            assert_eq!(pixels[(0, 0)].0, [255, 0, 0, 255]);
            assert!(metadata.animation.is_some());
        }
    }
}

#[test]
fn apng_composites_partial_frames_and_honors_encoded_timing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("frames.apng");
    let budget = Budget::new(4 << 20);
    for (plays, repeat) in [
        (0, Repeat::Infinite),
        (1, Repeat::Finite(0)),
        (100_000, Repeat::Finite(99_999)),
    ] {
        std::fs::write(&path, sample(true, plays)).unwrap();
        let animation = crate::loading::load_foreground(&path, 4096, &budget, &false.into())
            .unwrap()
            .2
            .animation
            .unwrap();
        assert_eq!(animation.repeat, repeat);
        let cancelled = false.into();
        let mut stream = Stream::new(&path, animation.format, [2, 1], &budget, &cancelled).unwrap();
        let red = egui::Color32::RED;
        let clear = egui::Color32::TRANSPARENT;
        for (index, expected) in [
            [red, red],
            [red, egui::Color32::from_rgb(127, 0, 128)],
            [egui::Color32::from_rgba_unmultiplied(0, 255, 0, 128), red],
            [clear, clear],
        ]
        .into_iter()
        .enumerate()
        {
            let frame = stream.seek(Target::Index(index)).unwrap();
            assert_eq!(frame.image.pixels(), expected);
            assert_eq!(
                frame.delay,
                Duration::from_millis(if index == 0 { 250 } else { 20 })
            );
            assert_eq!(frame.last, index == 3);
        }
        assert_eq!(
            stream.seek(Target::Index(0)).unwrap().image.pixels(),
            [red, red]
        );
        cancelled.store(true, Ordering::Relaxed);
        assert!(stream.seek(Target::Last).is_err());
    }
}

#[test]
fn apng_many_frames_fit_in_the_same_workspace() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("wide.png");
    let mut encoder = png::Encoder::new(std::fs::File::create(&path).unwrap(), 1024, 8);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_animated(600, 1).unwrap();
    let mut out = encoder.write_header().unwrap();
    for _ in 0..600 {
        out.write_image_data(&[0; 1024 * 8 * 4]).unwrap();
    }
    out.finish().unwrap();
    let budget = Budget::new(4 << 20);
    let cancelled = false.into();
    let animation = crate::loading::load_foreground(&path, 4096, &budget, &cancelled)
        .unwrap()
        .2
        .animation
        .unwrap();
    let mut stream = Stream::new(&path, animation.format, [1024, 8], &budget, &cancelled).unwrap();
    assert_eq!(stream.seek(Target::Last).unwrap().index, 599);
}

#[test]
fn apng_extension_keeps_damaged_images_navigable_and_static_png_still() {
    use crate::loading::{is_candidate, load_foreground};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("photo.APNG");
    let budget = Budget::new(4 << 20);
    let load = || load_foreground(&path, 4096, &budget, &false.into());
    std::fs::write(&path, b"damaged").unwrap();
    assert!(is_candidate(&path, &false.into()));
    assert!(load().is_err());
    image::RgbaImage::new(2, 1)
        .save_with_format(&path, image::ImageFormat::Png)
        .unwrap();
    assert!(load().unwrap().2.animation.is_none());
    let bytes = sample(false, 0);
    let first_data = bytes.windows(4).position(|w| w == b"fdAT").unwrap();
    std::fs::write(&path, &bytes[..first_data - 4]).unwrap();
    assert!(load().is_err());
    std::fs::write(&path, &bytes[..bytes.len() - 12]).unwrap();
    assert!(load().unwrap().2.animation.is_some());
    let cancelled = false.into();
    assert!(
        Stream::new(
            &path,
            Format::Apng { frames: 4 },
            [2, 1],
            &budget,
            &cancelled
        )
        .unwrap()
        .seek(Target::Last)
        .is_err()
    );
    assert!(load_foreground(&path, 1, &budget, &cancelled).is_err());
    assert!(load_foreground(&path, 4096, &Budget::new(8192), &cancelled).is_err());
    assert!(budget.reserve(4 << 20).is_some());
}

#[test]
fn apng_one_frame_with_a_separate_poster_stays_still() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("one.png");
    let mut encoder = png::Encoder::new(std::fs::File::create(&path).unwrap(), 2, 1);
    encoder.set_color(png::ColorType::Grayscale);
    encoder.set_animated(1, 0).unwrap();
    encoder.set_sep_def_img(true).unwrap();
    let mut out = encoder.write_header().unwrap();
    out.write_image_data(&[255, 255]).unwrap();
    out.set_frame_dimension(1, 1).unwrap();
    out.set_frame_position(1, 0).unwrap();
    out.write_image_data(&[128]).unwrap();
    out.finish().unwrap();
    let (pixels, _, metadata) =
        crate::loading::load_thumbnail(&path, 256, 4096, &Budget::new(4 << 20), &false.into())
            .unwrap();
    assert!(metadata.animation.is_none());
    assert_eq!(pixels.as_raw(), &[0, 0, 0, 0, 128, 128, 128, 255]);
}

#[test]
fn apng_uses_encoded_canvas_for_startup_thumbnail_and_replay_despite_exif_rotation() {
    use crate::loading::{display_dimensions, load_foreground, load_thumbnail};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("rotate.png");
    let budget = Budget::new(4 << 20);
    let cancelled = false.into();
    for animated in [false, true] {
        let mut encoder = png::Encoder::new(std::fs::File::create(&path).unwrap(), 2, 1);
        encoder.set_color(png::ColorType::Rgb);
        if animated {
            encoder.set_animated(2, 0).unwrap();
        }
        let mut out = encoder.write_header().unwrap();
        // Little-endian TIFF orientation 6 (rotate 90 degrees clockwise).
        out.write_chunk(
            png::chunk::eXIf,
            &[
                73, 73, 42, 0, 8, 0, 0, 0, 1, 0, 18, 1, 3, 0, 1, 0, 0, 0, 6, 0, 0, 0, 0, 0, 0, 0,
            ],
        )
        .unwrap();
        out.write_image_data(&[255, 0, 0, 0, 0, 255]).unwrap();
        if animated {
            out.write_image_data(&[0; 6]).unwrap();
        }
        out.finish().unwrap();
        let size = if animated { [2, 1] } else { [1, 2] };
        assert_eq!(
            display_dimensions(&path, &budget),
            Some(size.map(|x| x as f32))
        );
        let (first, _, metadata) = load_foreground(&path, 4096, &budget, &cancelled).unwrap();
        assert_eq!(first.dimensions(), (size[0] as u32, size[1] as u32));
        assert_eq!(
            load_thumbnail(&path, 256, 4096, &budget, &cancelled)
                .unwrap()
                .0,
            first
        );
        if animated {
            let mut stream = Stream::new(
                &path,
                metadata.animation.unwrap().format,
                size,
                &budget,
                &cancelled,
            )
            .unwrap();
            stream.seek(Target::Last).unwrap();
            let replay = stream.seek(Target::Index(0)).unwrap();
            assert_eq!(replay.image.resolution(), size);
            assert_eq!(
                replay.image.pixels(),
                [egui::Color32::RED, egui::Color32::BLUE]
            );
        }
    }
}
