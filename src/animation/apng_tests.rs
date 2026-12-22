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
            assert_eq!(frame.image.pixels, expected);
            assert_eq!(
                frame.delay,
                Duration::from_millis(if index == 0 { 250 } else { 20 })
            );
            assert_eq!(frame.last, index == 3);
        }
        assert_eq!(
            stream.seek(Target::Index(0)).unwrap().image.pixels,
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
    encoder.set_animated(100, 1).unwrap();
    let mut out = encoder.write_header().unwrap();
    for _ in 0..100 {
        out.write_image_data(&[0; 1024 * 8 * 4]).unwrap();
    }
    out.finish().unwrap();
    let budget = Budget::new(4 << 20);
    let cancelled = false.into();
    let mut stream = Stream::new(&path, Format::Apng, [1024, 8], &budget, &cancelled).unwrap();
    assert_eq!(stream.seek(Target::Last).unwrap().index, 99);
}
