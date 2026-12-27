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
    ) -> Option<Self> {
        const MAX_BYTES: u64 = 8 << 20;
        let budget = budget.with_headroom(budget.limit() / 2);
        let file = File::open(path).ok()?;
        if file.metadata().ok()?.len() > MAX_BYTES {
            return None;
        }
        let source = Source {
            file,
            cancelled,
            prefix: Vec::new(),
            _charge: None,
            offset: 0,
        }
        .take(MAX_BYTES);
        let mut gif = GifFrames::open(source, 1024, &budget).ok()?;
        let (w, h) = gif.canvas.dimensions();
        let side = w.min(h);
        let edge = side.min(160).min(max_edge);
        let size = u64::from(edge).pow(2) * 4;
        // One texture plus the CPU frames. The existing decoder reserves conversion scratch.
        let mut hold = budget.try_reserve(size).ok()?;
        let mut frames = vec![];
        let mut end = 0;
        for n in 1..=64u64 {
            if cancelled.load(Ordering::Relaxed)
                || n * u64::from(w * h) > 24 << 20
                || !hold.resize((n + 1) * size)
            {
                return None;
            }
            let frame = gif.next().ok()?;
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
                return (n > 1).then_some(Clip {
                    frames,
                    cycles,
                    hold,
                });
            }
        }
        None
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
    let budget = Budget::new(2 * (workspace(8) + 48));
    let pressure = budget.reserve(1).unwrap();
    assert!(Clip::decode(&path, &budget, &cancelled, 160).is_none());
    drop(pressure);
    let clip = Clip::decode(&path, &budget, &cancelled, 160).unwrap();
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
    let clip = Clip::decode(&path, &Budget::new(1 << 20), &AtomicBool::new(false), 160).unwrap();
    for tick in 0..5 {
        assert_eq!(
            clip.frame_at(Duration::from_millis(tick * 80)),
            ((tick % 2) as usize, true)
        );
    }
}
