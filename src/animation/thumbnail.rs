//! Bounded square gallery previews, composited like the opened animation.
use super::*;

pub(crate) const TICK: Duration = Duration::from_millis(80);

fn preview_reader<'a>(
    path: &Path,
    cancelled: &'a AtomicBool,
    limited: bool,
) -> Result<(Reader<'a>, u64), Failure> {
    let file = File::open(path)?;
    let len = file.metadata()?.len();
    if limited && len > 8 << 20 {
        return Err(Failure::Large);
    }
    let source = Source {
        file,
        cancelled,
        prefix: Vec::new(),
        _charge: None,
        offset: 0,
        end: Some(len),
    };
    Ok((
        Reader(std::rc::Rc::new(std::cell::RefCell::new(source))),
        len,
    ))
}

pub(crate) struct Clip {
    frames: Vec<(u128, Arc<egui::ColorImage>)>,
    cycles: Option<u64>,
    pub hold: Reservation,
}

impl Clip {
    pub fn image(&self, index: usize) -> Arc<egui::ColorImage> {
        self.frames[index].1.clone()
    }

    /// The current frame and whether playback still needs a clock.
    pub fn frame_at(&self, elapsed: Duration) -> (usize, bool) {
        let elapsed = elapsed.as_nanos();
        let period = self.frames.last().unwrap().0;
        if self
            .cycles
            .is_some_and(|count| elapsed / period >= u128::from(count))
        {
            (self.frames.len() - 1, false)
        } else {
            (
                self.frames
                    .partition_point(|(end, _)| *end <= elapsed % period),
                true,
            )
        }
    }

    pub fn decode(
        path: &Path,
        format: Format,
        budget: &Budget,
        cancelled: &AtomicBool,
        max_edge: u32,
        limited: bool,
    ) -> Result<Self, Failure> {
        let budget = budget.with_headroom(budget.limit() / 2);
        let (reader, len) = preview_reader(path, cancelled, limited)?;
        if limited && matches!(format, Format::Apng { frames } if frames > 64) {
            return Err(Failure::Large);
        }
        let max_side = if limited { 1024 } else { u16::MAX as usize };
        let mut decoder =
            Frames::open_with_preview_len(format, reader, max_side, &budget, Some(len))?;
        let (w, h) = decoder.dimensions();
        let side = w.min(h);
        let edge = side.min(160).min(max_edge);
        let size = u64::from(edge).pow(2) * 4;
        // One texture plus the CPU frames. The existing decoder reserves conversion scratch.
        let mut hold = budget.try_reserve(size).map_err(Failure::Busy)?;
        let mut frames = vec![];
        let mut end = 0;
        // Long, tiny animations can spend more memory on frame records than pixels.
        // Include the image, Arc counters and room for the growing frame table.
        let overhead = size_of::<egui::ColorImage>()
            + 2 * size_of::<usize>()
            + 2 * size_of::<(u128, Arc<egui::ColorImage>)>();
        loop {
            let n = frames.len() as u64 + 1;
            if cancelled.load(Ordering::Relaxed) {
                return Err(Failure::Invalid);
            }
            if limited && (n > 64 || n * u64::from(w) * u64::from(h) > 24 << 20) {
                return Err(Failure::Large);
            }
            let bytes = hold
                .bytes()
                .checked_add(size + overhead as u64)
                .ok_or(Failure::Large)?;
            hold.try_resize(bytes).map_err(Failure::Busy)?;
            let mut frame = decoder.next_with_preview_budget(Some(&budget))?;
            // Filter in egui's premultiplied space so hidden RGB cannot tint
            // adjacent pixels. Only modify the disposable composited frame.
            for pixel in frame.pixels.pixels_mut() {
                let [r, g, b, a] = pixel.0;
                if a != 255 {
                    pixel.0 = egui::Color32::from_rgba_unmultiplied(r, g, b, a).to_array();
                }
            }
            let square = image::imageops::crop_imm(
                &frame.pixels,
                (w - side) / 2,
                (h - side) / 2,
                side,
                side,
            );
            let pixels = image::imageops::thumbnail(&*square, edge, edge);
            // Short loops can otherwise sample the same frame at every tick.
            // APNG delays can include fractions of a millisecond.
            end += frame.delay.max(TICK).as_nanos();
            frames.push((
                end,
                Arc::new(egui::ColorImage::from_rgba_premultiplied(
                    [edge as usize; 2],
                    &pixels,
                )),
            ));
            if frame.last {
                let cycles = match decoder.finish().1 {
                    Repeat::Finite(n) => Some(u64::from(n) + 1),
                    Repeat::Infinite => None,
                };
                return (n > 1)
                    .then_some(Clip {
                        frames,
                        cycles,
                        hold,
                    })
                    .ok_or(Failure::Invalid);
            }
        }
    }
}

#[test]
fn gif_thumbnail_obeys_delays_and_finite_repeats_and_releases_memory() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("twice.gif");
    {
        let mut gif =
            gif::Encoder::new(File::create(&path).unwrap(), 4, 2, &[255, 0, 0, 0, 255, 0]).unwrap();
        gif.set_repeat(gif::Repeat::Finite(1)).unwrap();
        for index in 0..2 {
            gif.write_frame(&gif::Frame {
                width: 4,
                height: 2,
                delay: if index == 0 { 0 } else { 20 },
                buffer: vec![index; 8].into(),
                ..Default::default()
            })
            .unwrap();
        }
    }
    let cancelled = AtomicBool::new(false);
    // Half the pool stays available for foreground work, including with All.
    let budget = Budget::new(2 * (workspace(8) + 512));
    let pressure = budget.reserve(512).unwrap();
    assert!(Clip::decode(&path, Format::Gif, &budget, &cancelled, 160, true).is_err());
    drop(pressure);
    let clip = Clip::decode(&path, Format::Gif, &budget, &cancelled, 160, true).unwrap();
    for (ms, index, running) in [
        (0, 0, true),
        (99, 0, true),
        (100, 1, true),
        (300, 0, true),
        (600, 1, false),
    ] {
        assert_eq!(clip.frame_at(Duration::from_millis(ms)), (index, running));
    }
    assert_eq!(clip.image(1).pixels()[0], egui::Color32::GREEN);
    drop(clip);
    assert!(budget.reserve(budget.limit()).is_some());
}

#[test]
fn gif_thumbnail_fast_repeating_frames_do_not_freeze_at_the_preview_rate() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("fast.gif");
    {
        let mut gif =
            gif::Encoder::new(File::create(&path).unwrap(), 1, 1, &[255, 0, 0, 0, 255, 0]).unwrap();
        gif.set_repeat(gif::Repeat::Infinite).unwrap();
        for index in 0..2 {
            gif.write_frame(&gif::Frame {
                width: 1,
                height: 1,
                delay: 4,
                buffer: vec![index].into(),
                ..Default::default()
            })
            .unwrap();
        }
    }
    let clip = Clip::decode(
        &path,
        Format::Gif,
        &Budget::new(1 << 20),
        &AtomicBool::new(false),
        160,
        true,
    )
    .unwrap();
    for tick in 0..5 {
        assert_eq!(
            clip.frame_at(Duration::from_millis(tick * 80)),
            ((tick % 2) as usize, true)
        );
    }
}

#[test]
fn gif_thumbnail_can_exceed_each_file_limit_only_when_memory_allows() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("large.gif");
    let cancelled = AtomicBool::new(false);
    // Small frame patches let us exercise full-canvas work without large fixtures.
    for (width, height, count, padded) in [
        (4, 2, 2, true),
        (1025, 2, 2, false),
        (4, 2, 65, false),
        (1024, 1024, 25, false),
    ] {
        {
            let mut gif = gif::Encoder::new(
                File::create(&path).unwrap(),
                width,
                height,
                &[255, 0, 0, 0, 255, 0],
            )
            .unwrap();
            for index in 0..count {
                gif.write_frame(&gif::Frame {
                    width: 2,
                    height: 2,
                    buffer: vec![index % 2; 4].into(),
                    ..Default::default()
                })
                .unwrap();
            }
        }
        if padded {
            File::options()
                .write(true)
                .open(&path)
                .unwrap()
                .set_len((8 << 20) + 1)
                .unwrap();
        }
        let budget = Budget::new(64 << 20);
        assert!(matches!(
            Clip::decode(&path, Format::Gif, &budget, &cancelled, 16, true),
            Err(Failure::Large)
        ));
        let clip = Clip::decode(&path, Format::Gif, &budget, &cancelled, 16, false).unwrap();
        assert_eq!(clip.frame_at(Duration::from_millis(100)), (1, true));
        drop(clip);
        assert!(budget.reserve(budget.limit()).is_some());

        // The small canvas fits in both cases. The extra 2 KiB covers two
        // frames, but not the frame records and pixels for the long loop.
        if (width, height) == (4, 2) {
            let tight = Budget::new(2 * (workspace(8) + 2048));
            let preview = Clip::decode(&path, Format::Gif, &tight, &cancelled, 16, false);
            assert_eq!(preview.is_ok(), count == 2);
            drop(preview);
            assert!(tight.reserve(tight.limit()).is_some());
        }

        let small = Budget::new(2 * workspace((width as usize) * (height as usize)));
        assert!(Clip::decode(&path, Format::Gif, &small, &cancelled, 16, false).is_err());
        assert!(small.reserve(small.limit()).is_some());
    }
}

#[test]
fn previews_crop_composited_frames_and_hold_the_last_frame_after_all_plays() {
    use egui::Color32;
    // Both 4×2 canvases start red, blend blue over the right half, then
    // replace the left half with translucent green. APNG has a white poster
    // and restores the previous frame. WebP disposes to a green background.
    for (name, format, restored, plays, second_us) in [
        (
            "poster.png",
            Format::Apng { frames: 3 },
            Color32::RED,
            2,
            125_500,
        ),
        ("overlay.webp", Format::WebP, Color32::GREEN, 1, 125_000),
    ] {
        let path = Path::new("tests/animations").join(name);
        let budget = Budget::new(4 << 20);
        let clip = Clip::decode(&path, format, &budget, &false.into(), 160, true).unwrap();
        let red = Color32::RED;
        let purple = Color32::from_rgb(127, 0, 128);
        let green = Color32::from_rgba_unmultiplied(0, 255, 0, 128);
        assert_eq!(clip.image(0).pixels(), &[red; 4]);
        assert_eq!(clip.image(1).pixels(), &[red, purple, red, purple]);
        assert_eq!(clip.image(2).pixels(), &[green, restored, green, restored]);
        let at = |us| clip.frame_at(Duration::from_micros(us));
        let period = 80_000 + second_us + 100_000;
        for start in (0..plays).map(|p| p * period) {
            assert_eq!(at(start + 79_999), (0, true));
            assert_eq!(at(start + 80_000), (1, true));
            assert_eq!(at(start + 80_000 + second_us - 1), (1, true));
            assert_eq!(at(start + 80_000 + second_us), (2, true));
        }
        assert_eq!(at(plays * period), (2, false));
    }
}

#[test]
fn preview_workspace_leaves_foreground_headroom_even_with_limits_off() {
    for (name, format, workspace) in [
        ("poster.png", Format::Apng { frames: 3 }, (1 << 20) + 480),
        ("overlay.webp", Format::WebP, (320 << 10) + 176),
    ] {
        let path = Path::new("tests/animations").join(name);
        let budget = Budget::new(4 << 20);
        let cancelled = AtomicBool::new(false);
        let decode = || Clip::decode(&path, format, &budget, &cancelled, 160, false);
        let pressure = budget.reserve(budget.limit() / 2 - workspace).unwrap();
        assert!(matches!(decode(), Err(Failure::Busy(_))));
        cancelled.store(true, Ordering::Relaxed);
        assert!(matches!(decode(), Err(Failure::Invalid)));
        drop(pressure);
        cancelled.store(false, Ordering::Relaxed);
        let clip = decode().unwrap();
        assert!(budget.reserve(budget.limit() - clip.hold.bytes()).is_some());
        drop(clip);
        assert!(budget.reserve(budget.limit()).is_some());
    }
}

#[test]
fn preview_reads_and_seeks_stop_at_the_original_end_and_obey_cancellation() {
    use std::io::{SeekFrom, Write};
    let mut file = tempfile::NamedTempFile::new().unwrap();
    file.write_all(b"first").unwrap();
    let cancelled = AtomicBool::new(false);
    let (mut reader, _) = preview_reader(file.path(), &cancelled, false).unwrap();
    file.write_all(b" appended").unwrap();
    assert_eq!(reader.seek(SeekFrom::End(-2)).unwrap(), 3);
    let mut bytes = vec![];
    reader.read_to_end(&mut bytes).unwrap();
    assert_eq!(bytes, b"st");
    assert!(reader.seek(SeekFrom::Current(1)).is_err());
    reader.rewind().unwrap();
    cancelled.store(true, Ordering::Relaxed);
    assert!(reader.seek(SeekFrom::Start(1)).is_err());
    assert!(reader.read_exact(&mut [0]).is_err());
}

#[test]
fn apng_limit_counts_animation_frames_and_skips_a_separate_poster() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("poster.png");
    let budget = Budget::new(4 << 20);
    for frames in [64, 65] {
        let mut encoder = png::Encoder::new(File::create(&path).unwrap(), 1, 1);
        encoder.set_animated(frames, 0).unwrap();
        encoder.set_sep_def_img(true).unwrap();
        encoder.set_frame_delay(1, 10).unwrap();
        let mut writer = encoder.write_header().unwrap();
        for n in 0..=frames {
            writer.write_image_data(&[n as u8]).unwrap();
        }
        writer.finish().unwrap();
        let decode = |limited| {
            Clip::decode(
                &path,
                Format::Apng { frames },
                &budget,
                &false.into(),
                160,
                limited,
            )
        };
        if frames > 64 {
            assert!(matches!(decode(true), Err(Failure::Large)));
        }
        let clip = decode(frames == 64).unwrap();
        assert_eq!(
            clip.frame_at(Duration::from_millis(100 * u64::from(frames))),
            (0, true)
        );
    }
}

#[test]
fn scaled_previews_filter_visible_color_without_bleeding_transparent_pixels() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("alpha.png");
    let mut encoder = png::Encoder::new(File::create(&path).unwrap(), 2, 2);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_animated(2, 0).unwrap();
    let mut writer = encoder.write_header().unwrap();
    for alpha in [0, 128] {
        let row = [255, 0, 0, 255, 0, 0, 255, alpha];
        writer.write_image_data(&row.repeat(2)).unwrap();
    }
    writer.finish().unwrap();
    let clip = Clip::decode(
        &path,
        Format::Apng { frames: 2 },
        &Budget::new(4 << 20),
        &false.into(),
        1,
        true,
    )
    .unwrap();
    assert_eq!(clip.image(0).pixels()[0].to_array(), [128, 0, 0, 128]);
    assert_eq!(clip.image(1).pixels()[0].to_array(), [128, 0, 64, 192]);
}

#[test]
fn webp_previews_reserve_decoder_scratch_and_release_it_between_frames() {
    // Limit the free preview space beyond the ordinary canvas reservation.
    // The compressed patches fit, but the VP8 partitions and VP8L tables
    // need their own temporary space even on these tiny canvases.
    for (name, available) in [
        ("overlay.webp", 324 << 10),
        ("alpha-lossy.webp", 1 << 20),
        // Enough for the VP8 reservation, but not its compressed alpha.
        ("alpha-lossy.webp", (16 << 20) + (340 << 10)),
    ] {
        let path = Path::new("tests/animations").join(name);
        let budget = Budget::new(64 << 20);
        for limited in [true, false] {
            let decode = || Clip::decode(&path, Format::WebP, &budget, &false.into(), 160, limited);
            let pressure = budget.reserve(budget.limit() / 2 - available).unwrap();
            assert!(matches!(decode(), Err(Failure::Busy(_))), "{name}");
            drop(pressure);
            let clip = decode().unwrap();
            assert_ne!(clip.image(0).pixels(), clip.image(1).pixels());
            assert!(budget.reserve(budget.limit() - clip.hold.bytes()).is_some());
            drop(clip);
            assert!(budget.reserve(budget.limit()).is_some());
        }
    }
}

#[test]
fn apng_previews_keep_headroom_for_exif_even_with_file_limits_off() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("metadata.png");
    let frames = 1024;
    let mut encoder = png::Encoder::new(File::create(&path).unwrap(), 1024, 1);
    encoder.set_animated(frames, 0).unwrap();
    let mut writer = encoder.write_header().unwrap();
    // A wide canvas and tiny patches leave most of the cumulative row
    // allowance available for a large EXIF chunk and its retained copy.
    writer
        .write_chunk(png::chunk::eXIf, &vec![0; 4 << 20])
        .unwrap();
    writer.write_image_data(&[0; 1024]).unwrap();
    writer.set_frame_dimension(1, 1).unwrap();
    for _ in 1..frames {
        writer.write_image_data(&[1]).unwrap();
    }
    writer.finish().unwrap();

    let budget = Budget::new(24 << 20);
    let decode = || {
        Clip::decode(
            &path,
            Format::Apng { frames },
            &budget,
            &false.into(),
            160,
            false,
        )
    };
    let pressure = budget.reserve(6 << 20).unwrap();
    assert!(matches!(decode(), Err(Failure::Busy(_))));
    drop(pressure);
    let clip = decode().unwrap();
    assert_eq!(clip.image(1).pixels()[0], egui::Color32::BLACK);
    drop(clip);
    assert!(budget.reserve(budget.limit()).is_some());
}

#[test]
fn apng_previews_reject_frame_counts_that_disagree_with_the_stream() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("wrong-count.png");
    let mut bytes = include_bytes!("../../tests/animations/poster.png").to_vec();
    let start = bytes.windows(4).position(|w| w == b"acTL").unwrap() + 4;
    let budget = Budget::new(4 << 20);
    // The poster is followed by three frames. Keep the two plays and
    // use the correct acTL CRC for each altered frame count.
    for (frames, crc) in [(1u32, 0x5a23_888cu32), (2, 0x1d83_f25c), (4, 0x92c3_07fc)] {
        bytes[start..start + 4].copy_from_slice(&frames.to_be_bytes());
        bytes[start + 8..start + 12].copy_from_slice(&crc.to_be_bytes());
        std::fs::write(&path, &bytes).unwrap();
        let cancelled = false.into();
        let format = Format::Apng { frames };
        // Ordinary loads can still show the first animation frame.
        for (pixels, _, metadata) in [
            crate::loading::load_thumbnail(&path, 256, 4096, &budget, &cancelled).unwrap(),
            crate::loading::load_foreground(&path, 4096, &budget, &cancelled).unwrap(),
        ] {
            assert_eq!(pixels[(0, 0)].0, [255, 0, 0, 255]);
            assert_eq!(metadata.animation.is_some(), frames > 1);
        }
        if frames == 2 {
            let mut stream = Stream::new(&path, format, [4, 2], &budget, &cancelled).unwrap();
            assert_eq!(stream.seek(Target::Last).unwrap().index, 1);
        }
        for limited in [true, false] {
            let result = Clip::decode(&path, format, &budget, &cancelled, 160, limited);
            assert!(matches!(result, Err(Failure::Invalid)), "{frames}");
        }
        assert!(budget.reserve(budget.limit()).is_some());
    }
}
