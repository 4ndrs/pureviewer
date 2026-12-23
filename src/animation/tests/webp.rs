use super::*;
fn sample(plays: u16) -> Vec<u8> {
    fn chunk(out: &mut Vec<u8>, name: &[u8; 4], data: &[u8]) {
        out.extend(name);
        out.extend((data.len() as u32).to_le_bytes());
        out.extend(data);
        if data.len() % 2 == 1 {
            out.push(0)
        }
    }
    let mut body = b"WEBP".to_vec();
    chunk(&mut body, b"VP8X", &[18, 0, 0, 0, 2, 0, 0, 0, 0, 0]);
    let [lo, hi] = plays.to_le_bytes();
    chunk(&mut body, b"ANIM", &[0, 0, 0, 0, lo, hi]);
    for (x, color, flags) in [
        (0, [255, 0, 0, 255], 0),
        (1, [0, 255, 0, 255], 1),
        (0, [0, 0, 255, 128], 0),
    ] {
        let mut frame = vec![x, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 40 + x, 0, 0, flags];
        let mut data = std::io::Cursor::new(Vec::new());
        RgbaImage::from_pixel(1, 1, image::Rgba(color))
            .write_to(&mut data, image::ImageFormat::WebP)
            .unwrap();
        frame.extend(&data.into_inner()[12..]);
        chunk(&mut body, b"ANMF", &frame);
    }
    let mut bytes = Vec::new();
    chunk(&mut bytes, b"RIFF", &body);
    bytes
}
#[test]
fn webp_marks_animated_thumbnails_only() {
    let file = tempfile::Builder::new().suffix(".jpg").tempfile().unwrap();
    let path = file.path();
    let budget = Budget::new(1 << 20);
    let load = || crate::loading::load_thumbnail(path, 64, 1024, &budget, &false.into()).unwrap();
    RgbaImage::new(3, 1)
        .save_with_format(path, image::ImageFormat::WebP)
        .unwrap();
    assert!(load().2.animation.is_none());
    std::fs::write(path, sample(2)).unwrap();
    let (pixels, _, metadata) = load();
    assert!(metadata.animation.is_some());
    assert_eq!(pixels.as_raw(), &[255, 0, 0, 255, 0, 0, 0, 0, 0, 0, 0, 0]);
}

#[test]
fn webp_rejects_an_inner_chunk_that_spills_into_the_next_frame() {
    let mut data = sample(1);
    let start = data.windows(4).position(|w| w == b"VP8L").unwrap();
    data[start + 4..start + 8].copy_from_slice(&1000u32.to_le_bytes());
    assert!(
        first(
            Format::WebP,
            io::Cursor::new(data),
            16,
            &Budget::new(1 << 20)
        )
        .is_err()
    );
}
#[test]
fn webp_stream_composites_partial_frames_and_replays_within_budget() {
    let file = tempfile::NamedTempFile::new().unwrap();
    let stop = AtomicBool::new(false);
    let budget = Budget::new(1 << 20);
    for (plays, repeat) in [
        (0, Repeat::Infinite),
        (1, Repeat::Finite(0)),
        (2, Repeat::Finite(1)),
    ] {
        std::fs::write(file.path(), sample(plays)).unwrap();
        let (_, _, metadata) =
            crate::loading::load_foreground(file.path(), 16, &budget, &stop).unwrap();
        let animation = metadata.animation.unwrap();
        assert_eq!(animation.repeat, repeat);
        assert_eq!(animation.delay, Duration::from_millis(40));
        let mut stream =
            Stream::new(file.path(), animation.format, [3, 1], &budget, &stop).unwrap();
        let second = stream.seek(Target::Index(1)).unwrap();
        assert_eq!(second.delay, Duration::from_millis(41));
        assert_eq!(second.image.pixels()[2], egui::Color32::GREEN);
        let last = stream.seek(Target::Last).unwrap();
        assert_eq!(last.image.pixels()[2], egui::Color32::TRANSPARENT);
        assert_eq!(last.image.pixels()[0], egui::Color32::from_rgb(127, 0, 128));
        assert_eq!(
            stream.seek(Target::Index(0)).unwrap().image.pixels()[0],
            egui::Color32::RED
        );
        stop.store(true, Ordering::Relaxed);
        assert!(stream.seek(Target::Last).is_err());
        stop.store(false, Ordering::Relaxed);
    }
    assert!(budget.reserve(budget.limit()).is_some());
}
#[test]
fn webp_reads_progressively_and_rejects_truncation_or_oversize() {
    let mut data = sample(1);
    data.pop();
    let budget = Budget::new(1 << 20);
    let open =
        |side, budget: &Budget| Frames::open(Format::WebP, io::Cursor::new(&data), side, budget);
    assert!(matches!(open(2, &budget), Err(Failure::Large)));
    assert!(matches!(open(3, &Budget::new(1024)), Err(Failure::Large)));
    let mut frames = open(3, &budget).unwrap();
    assert!(!frames.next().unwrap().last);
    assert!(!frames.next().unwrap().last);
    assert!(frames.next().is_err());
}

#[test]
fn webp_single_lossy_frame_replaces_background_with_separate_alpha() {
    // cwebp output for one half-transparent red pixel, excluding RIFF and VP8X.
    let lossy: [u8; 66] = [
        65, 76, 80, 72, 2, 0, 0, 0, 0, 128, 86, 80, 56, 32, 48, 0, 0, 0, 208, 1, 0, 157, 1, 42, 1,
        0, 1, 0, 2, 0, 52, 37, 160, 2, 116, 186, 1, 248, 0, 3, 176, 0, 254, 240, 196, 11, 255, 32,
        185, 97, 117, 200, 215, 255, 32, 63, 228, 7, 252, 128, 255, 248, 242, 0, 0, 0,
    ];
    let mut data = sample(1);
    data.truncate(68);
    data[38..42].copy_from_slice(&[0, 255, 0, 255]);
    data[67] = 2;
    data.extend(lossy);
    data[48..52].copy_from_slice(&82u32.to_le_bytes());
    let len = data.len() as u32 - 8;
    data[4..8].copy_from_slice(&len.to_le_bytes());
    let (pixels, _, animation) = first(
        Format::WebP,
        io::Cursor::new(data),
        16,
        &Budget::new(1 << 20),
    )
    .unwrap();
    assert!(animation.is_none());
    assert_eq!(pixels[(0, 0)][3], 128);
    assert!(pixels[(0, 0)][0] > 240);
    assert_eq!(pixels[(1, 0)].0, [0, 255, 0, 255]);
}

#[test]
fn webp_startup_uses_only_the_animated_canvas_header() {
    let file = tempfile::NamedTempFile::new().unwrap();
    let mut data = sample(2);
    data.truncate(30);
    data[24..27].copy_from_slice(&[0x01, 0x02, 0]);
    data[27..30].copy_from_slice(&[0x02, 0x01, 0]);
    std::fs::write(file.path(), data).unwrap();
    assert_eq!(
        crate::loading::display_dimensions(file.path(), &Budget::new(1 << 24)),
        Some([514., 259.])
    );
}
