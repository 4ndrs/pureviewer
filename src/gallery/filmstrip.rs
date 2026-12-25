use super::*;

const SIDE: usize = 30;
const BYTES: u64 = (SIDE * SIDE * 8) as u64;

struct Frame {
    occurrence: Occurrence,
    version: Option<crate::loading::SourceVersion>,
    texture: egui::TextureHandle,
    hold: [Reservation; 2],
}

#[derive(Default)]
pub(super) struct Filmstrips {
    frames: Vec<Frame>,
    pub(super) retired: Vec<(u64, [Reservation; 2])>,
}

impl Filmstrips {
    pub(super) fn remove(&mut self, ctx: &egui::Context, discard: impl Fn(Occurrence) -> bool) {
        for frame in self
            .frames
            .extract_if(.., |frame| discard(frame.occurrence))
        {
            self.retired.push((ctx.cumulative_frame_nr(), frame.hold));
            ctx.request_repaint();
        }
    }

    pub(super) fn capture(
        &mut self,
        ctx: &egui::Context,
        budget: &Budget,
        occurrence: Occurrence,
        thumbnail: &Thumbnail,
    ) {
        let source = &thumbnail.image;
        if self.frames.iter().any(|f| {
            f.occurrence == occurrence && (f.version.is_none() || f.version != thumbnail.version)
        }) {
            self.remove(ctx, |id| id == occurrence);
        }
        if ctx.input(|i| i.max_texture_side) < SIDE {
            return;
        }
        let mut count = 0;
        for frame in &self.frames {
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
        let Some(hold) = budget.reserve_filmstrip(BYTES) else {
            return;
        };
        let (w, h) = (source.width(), source.height());
        let edge = w.min(h);
        let sample = |i| (2 * i + 1) * edge / (2 * SIDE);
        let mut crop = egui::ColorImage::filled([SIDE, SIDE], Color32::TRANSPARENT);
        for y in 0..SIDE {
            for x in 0..SIDE {
                crop[(x, y)] = source[((w - edge) / 2 + sample(x), (h - edge) / 2 + sample(y))];
            }
        }
        self.frames.push(Frame {
            occurrence,
            version: thumbnail.version,
            texture: ctx.load_texture("filmstrip", crop, egui::TextureOptions::LINEAR),
            hold,
        });
        ctx.request_repaint();
    }
}

impl Gallery {
    // A folder reconciliation only verifies files already needed by the viewer.
    // Drop detached samples instead of adding metadata reads for this overlay.
    pub fn refresh_filmstrip(&mut self, ctx: &egui::Context, session: &Session) {
        self.tiles.filmstrips.remove(ctx, |id| {
            id.0 == session.session_id
                && !matches!(self.tiles.loaded.get(&id), Some(Tile::Image(_)))
        });
    }

    pub fn evict_filmstrips(&mut self, ctx: &egui::Context) -> bool {
        let had_frames = !self.tiles.filmstrips.frames.is_empty();
        self.tiles.filmstrips.remove(ctx, |_| true);
        had_frames
    }

    pub fn forget_filmstrip(
        &mut self,
        ctx: &egui::Context,
        session: &Result<Option<Session>, crate::loading::LoadError>,
    ) {
        if let Ok(Some(s)) = session {
            self.tiles.filmstrips.remove(ctx, |id| id.0 == s.session_id);
        }
    }

    pub fn filmstrip(&self, session: &Session) -> Vec<egui::TextureId> {
        self.tiles
            .filmstrips
            .frames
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
    send.send(Ok(Thumbnail {
        image: egui::ColorImage::filled([8, 8], Color32::RED),
        hold: budget.reserve(512).unwrap(),
        original: None,
        version: None,
        animated: false,
    }))
    .unwrap();
    let frame = ctx.test_pass(Default::default(), |ctx| gallery.begin_frame(ctx));
    assert!(gallery.filmstrip(&session).is_empty());
    assert!(
        !frame
            .uploads()
            .any(|(_, d)| d.image.resolution() == [30, 30])
    );
    assert!(budget.reserve(budget.limit()).is_some());
}
