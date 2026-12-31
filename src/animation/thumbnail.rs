//! Bounded square gallery previews, composited like the opened GIF.
use super::*;

pub(crate) const TICK: Duration = Duration::from_millis(80);

pub(crate) struct Clip {
    frames: Vec<(u64, Arc<egui::ColorImage>)>,
    cycles: Option<u64>,
    pub hold: Reservation,
}

impl Clip {
    pub fn image(&self, index: usize) -> Arc<egui::ColorImage> {
        self.frames[index].1.clone()
    }

    /// The current frame and whether playback still needs a clock.
    pub fn frame_at(&self, elapsed: Duration) -> (usize, bool) {
        let elapsed = elapsed.as_millis() as u64;
        let period = self.frames.last().unwrap().0;
        if self.cycles.is_some_and(|count| elapsed / period >= count) {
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
        budget: &Budget,
        cancelled: &AtomicBool,
        max_edge: u32,
        limited: bool,
    ) -> Result<Self, Failure> {
        const MAX_BYTES: u64 = 8 << 20;
        let budget = budget.with_headroom(budget.limit() / 2);
        let file = File::open(path).map_err(|_| Failure::Invalid)?;
        let len = file.metadata().map_err(|_| Failure::Invalid)?.len();
        if limited && len > MAX_BYTES {
            return Err(Failure::Large);
        }
        let source = Source {
            file,
            cancelled,
            prefix: Vec::new(),
            _charge: None,
            offset: 0,
        }
        .take(len);
        let max_side = if limited { 1024 } else { u16::MAX as usize };
        let mut gif = GifFrames::open(source, max_side, &budget)?;
        let (w, h) = gif.canvas.dimensions();
        let side = w.min(h);
        let edge = side.min(160).min(max_edge);
        let size = u64::from(edge).pow(2) * 4;
        // One texture plus the CPU frames. The existing decoder reserves conversion scratch.
        let mut hold = budget.try_reserve(size).map_err(Failure::Busy)?;
        let mut frames = vec![];
        let mut end = 0;
        // Long, tiny GIFs can spend more memory on frame records than pixels.
        // Include the image, Arc counters and room for the growing frame table.
        let overhead = size_of::<egui::ColorImage>()
            + 2 * size_of::<usize>()
            + 2 * size_of::<(u64, Arc<egui::ColorImage>)>();
        loop {
            let n = frames.len() as u64 + 1;
            if cancelled.load(Ordering::Relaxed) {
                return Err(Failure::Invalid);
            }
            if limited && (n > 64 || n * u64::from(w * h) > 24 << 20) {
                return Err(Failure::Large);
            }
            let bytes = hold
                .bytes()
                .checked_add(size + overhead as u64)
                .ok_or(Failure::Large)?;
            hold.try_resize(bytes).map_err(Failure::Busy)?;
            let frame = gif.next()?;
            let square = image::imageops::crop_imm(
                &frame.pixels,
                (w - side) / 2,
                (h - side) / 2,
                side,
                side,
            );
            let pixels = image::imageops::thumbnail(&*square, edge, edge);
            // Short loops can otherwise sample the same frame at every tick.
            end += frame.delay.max(TICK).as_millis() as u64;
            frames.push((
                end,
                Arc::new(egui::ColorImage::from_rgba_unmultiplied(
                    [edge as usize; 2],
                    &pixels,
                )),
            ));
            if frame.last {
                let cycles = match gif.repeat() {
                    gif::Repeat::Finite(n) => Some(u64::from(n) + 1),
                    gif::Repeat::Infinite => None,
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
    assert!(Clip::decode(&path, &budget, &cancelled, 160, true).is_err());
    drop(pressure);
    let clip = Clip::decode(&path, &budget, &cancelled, 160, true).unwrap();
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
            Clip::decode(&path, &budget, &cancelled, 16, true),
            Err(Failure::Large)
        ));
        let clip = Clip::decode(&path, &budget, &cancelled, 16, false).unwrap();
        assert_eq!(clip.frame_at(Duration::from_millis(100)), (1, true));
        drop(clip);
        assert!(budget.reserve(budget.limit()).is_some());

        // The small canvas fits in both cases. The extra 2 KiB covers two
        // frames, but not the frame records and pixels for the long loop.
        if (width, height) == (4, 2) {
            let tight = Budget::new(2 * (workspace(8) + 2048));
            let preview = Clip::decode(&path, &tight, &cancelled, 16, false);
            assert_eq!(preview.is_ok(), count == 2);
            drop(preview);
            assert!(tight.reserve(tight.limit()).is_some());
        }

        let small = Budget::new(2 * workspace((width as usize) * (height as usize)));
        assert!(Clip::decode(&path, &small, &cancelled, 16, false).is_err());
        assert!(small.reserve(small.limit()).is_some());
    }
}
