use super::*;
use std::sync::{Mutex, Weak};

// Three samples in each of 40 tabs fit in 8 MiB at 92 pixels per side.
const SIDE: u32 = 92;

struct Frame {
    viewport: egui::ViewportId,
    occurrence: Occurrence,
    version: Option<crate::loading::SourceVersion>,
    texture: egui::TextureHandle,
    hold: [Reservation; 2],
}

#[derive(Default)]
struct Window {
    frames: Mutex<Vec<Frame>>,
    warm: Mutex<Vec<Warm>>,
}

// Windows share a renderer and image budget. Keep weak registrations so
// a pressure miss can retire idle windows' samples and thumbnails in the requesting paint.
pub(crate) struct Pool {
    allowance: Budget,
    windows: Mutex<Vec<Weak<Window>>>,
}

impl Pool {
    pub(crate) fn new(limit: u64) -> Self {
        Self {
            allowance: Budget::new((limit / 64).min(8 << 20)),
            windows: Default::default(),
        }
    }

    pub(super) fn register(&self) -> Filmstrips {
        let window = Arc::new(Window::default());
        let mut windows = self.windows.lock().unwrap();
        windows.retain(|w| w.strong_count() > 0);
        windows.push(Arc::downgrade(&window));
        Filmstrips {
            window,
            retired: Vec::new(),
        }
    }
}

pub(super) struct Filmstrips {
    window: Arc<Window>,
    pub(super) retired: Vec<(u64, Reservation)>,
}

impl Filmstrips {
    pub(super) fn warm(&self) -> std::sync::MutexGuard<'_, Vec<Warm>> {
        self.window.warm.lock().unwrap()
    }

    pub(super) fn remove(&mut self, ctx: &egui::Context, discard: impl Fn(Occurrence) -> bool) {
        self.remove_if(ctx, |frame| discard(frame.occurrence));
    }

    fn remove_if(&mut self, ctx: &egui::Context, discard: impl Fn(&Frame) -> bool) {
        let mut frames = self.window.frames.lock().unwrap();
        for frame in frames.extract_if(.., |frame| discard(frame)) {
            self.retired
                .extend(frame.hold.map(|hold| (ctx.cumulative_frame_nr(), hold)));
            ctx.request_repaint();
        }
    }

    pub(super) fn evict(&mut self, ctx: &egui::Context, budget: &Budget) -> bool {
        let windows = budget.filmstrips().windows.lock().unwrap();
        for window in windows.iter().filter_map(Weak::upgrade) {
            for entry in window.warm.lock().unwrap().drain(..) {
                self.retired
                    .push((ctx.cumulative_frame_nr(), entry.image.hold));
            }
            for frame in window.frames.lock().unwrap().drain(..) {
                ctx.request_repaint_of(frame.viewport);
                self.retired
                    .extend(frame.hold.map(|hold| (ctx.cumulative_frame_nr(), hold)));
            }
        }
        if self.retired.is_empty() {
            return false;
        }
        ctx.request_repaint();
        true
    }

    pub(super) fn check(
        &mut self,
        ctx: &egui::Context,
        session: &Session,
        path: &std::path::Path,
        version: Option<crate::loading::SourceVersion>,
    ) {
        self.remove_if(ctx, |frame| {
            frame.occurrence.0 == session.session_id
                && (version.is_none() || version != frame.version)
                && session.occurrence_path(frame.occurrence) == path
        });
    }

    pub(super) fn capture(
        &mut self,
        ctx: &egui::Context,
        budget: &Budget,
        occurrence: Occurrence,
        thumbnail: &Thumbnail,
    ) {
        let source = &thumbnail.image;
        let allowance = &budget.filmstrips().allowance;
        // Keep the smaller crop when even two full-size samples would exceed the quota.
        let side = if allowance.limit() < 2 * 8 * u64::from(SIDE).pow(2) {
            30
        } else {
            SIDE
        };
        let bytes = 8 * u64::from(side).pow(2);
        if ctx.input(|i| i.max_texture_side) < side as usize {
            return;
        }
        let mut count = 0;
        for frame in self.window.frames.lock().unwrap().iter() {
            if frame.occurrence == occurrence {
                return;
            }
            if frame.occurrence.0 == occurrence.0 {
                count += 1;
                if count == 3 {
                    return;
                }
            }
        }
        let Ok(quota) = allowance.try_reserve(bytes) else {
            return;
        };
        let Ok(hold) = budget.try_reserve(bytes) else {
            return;
        };
        // Borrow the premultiplied thumbnail. The filter output and upload
        // buffer fit the same two-image reservation used for texture storage.
        let (w, h) = (source.width() as u32, source.height() as u32);
        let edge = w.min(h);
        let pixels =
            image::ImageBuffer::<image::Rgba<u8>, _>::from_raw(w, h, source.as_raw()).unwrap();
        let square = image::imageops::crop_imm(&pixels, (w - edge) / 2, (h - edge) / 2, edge, edge);
        let filtered = image::imageops::thumbnail(&*square, side, side);
        let crop = egui::ColorImage::from_rgba_premultiplied([side as usize; 2], &filtered);
        drop(filtered);
        self.window.frames.lock().unwrap().push(Frame {
            viewport: ctx.viewport_id(),
            occurrence,
            version: thumbnail.version,
            texture: ctx.load_texture("filmstrip", crop, egui::TextureOptions::LINEAR),
            hold: [quota, hold],
        });
        ctx.request_repaint();
    }
}

impl Gallery {
    pub fn check_filmstrip(
        &mut self,
        ctx: &egui::Context,
        session: &Session,
        version: Option<crate::loading::SourceVersion>,
    ) {
        self.tiles
            .filmstrips
            .check(ctx, session, session.current(), version);
    }

    // A folder reconciliation only verifies files already needed by the viewer.
    // Drop detached samples instead of adding metadata reads for this overlay.
    pub fn refresh_filmstrip(&mut self, ctx: &egui::Context, session: &Session) {
        self.tiles.filmstrips.remove(ctx, |id| {
            id.0 == session.session_id
                && !matches!(
                    self.tiles.loaded.get(&id),
                    Some(Tile::Image(_) | Tile::Unverified(_))
                )
        });
    }

    pub fn evict_cached_tabs(&mut self, ctx: &egui::Context) -> bool {
        self.tiles.filmstrips.evict(ctx, &self.tiles.budget)
    }

    pub fn forget_tab(
        &mut self,
        ctx: &egui::Context,
        session: &Result<Option<Session>, crate::loading::LoadError>,
    ) {
        if let Ok(Some(s)) = session {
            self.tiles.filmstrips.remove(ctx, |id| id.0 == s.session_id);
            for entry in self
                .tiles
                .filmstrips
                .warm()
                .extract_if(.., |w| w.occurrence.0 == s.session_id)
            {
                self.tiles
                    .retired
                    .push((ctx.cumulative_frame_nr(), entry.image.hold));
                ctx.request_repaint();
            }
        }
    }

    pub fn filmstrip(&self, session: &Session) -> Vec<egui::TextureId> {
        self.tiles
            .filmstrips
            .window
            .frames
            .lock()
            .unwrap()
            .iter()
            .filter(|f| f.occurrence.0 == session.session_id)
            .map(|f| f.texture.id())
            .collect()
    }
}

#[test]
fn a_cancelled_delivery_cannot_restore_an_invalidated_filmstrip() {
    use crate::test_ui::TestContext;
    let ctx = egui::Context::default();
    let budget = Budget::new(1 << 20);
    let mut gallery = Gallery::new(None, budget.clone());
    let session = Session::single_file("example.png".into());
    let occurrence = session.current_occurrence();
    let (send, result) = mpsc::channel();
    gallery.tiles.active.push(Active {
        started: 0.,
        occurrence,
        path: session.current().to_owned(),
        retry_at: None,
        result,
        cancelled: Default::default(),
    });
    gallery.arrived(&ctx, occurrence);
    send.send(Delivery::Decoded(Ok(Thumbnail {
        image: egui::ColorImage::filled([8, 8], Color32::RED),
        hold: budget.reserve(512).unwrap(),
        original: None,
        version: None,
        animated: false,
    })))
    .unwrap();
    let frame = ctx.test_pass(Default::default(), |ctx| {
        gallery.open_current(ctx, &session)
    });
    assert!(gallery.filmstrip(&session).is_empty());
    assert!(
        !frame
            .uploads()
            .any(|(_, d)| d.image.resolution() == [30, 30])
    );
    assert!(budget.reserve(budget.limit()).is_some());
}

#[test]
fn default_budget_fits_three_filtered_crops_for_forty_tabs() {
    use crate::test_ui::TestContext;
    let ctx = egui::Context::default();
    let budget = Budget::new(pureviewer::preferences::DEFAULT_MEMORY_BUDGET_MIB << 20);
    let mut gallery = Gallery::new(None, budget.clone());
    let tile = Thumbnail {
        image: egui::ColorImage::filled([128, 128], Color32::BLUE),
        hold: budget.reserve(128 * 128 * 8).unwrap(),
        original: None,
        version: None,
        animated: false,
    };
    let frame = ctx.test_pass(Default::default(), |ctx| {
        for _ in 0..40 {
            let session = Session::synthetic_paths(std::iter::repeat_n("image.bmp".into(), 3));
            for i in 0..3 {
                gallery
                    .tiles
                    .filmstrips
                    .capture(ctx, &budget, session.occurrence(i), &tile);
            }
            assert_eq!(gallery.filmstrip(&session).len(), 3);
        }
    });
    assert_eq!(
        frame
            .uploads()
            .filter(|(_, d)| d.image.resolution() == [92, 92])
            .count(),
        120
    );
    drop(tile);
    assert!(budget.reserve(budget.limit() - (8 << 20)).is_some());
}
