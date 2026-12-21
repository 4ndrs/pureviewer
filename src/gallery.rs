use crate::{
    memory::{Budget, Reservation},
    session::Session,
    window::Repaint,
};
use eframe::egui::{self, Color32, Event, Key, Rect, Vec2};
use std::{
    collections::HashMap,
    ops::Range,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
};

use pureviewer::preferences::{Store, THUMBNAIL_SIZES};

pub fn toggle(ctx: &egui::Context) -> bool {
    if ctx.wants_keyboard_input()
        || egui::Popup::is_any_open(ctx)
        || ctx.memory(|m| m.top_modal_layer().is_some())
    {
        return false;
    }
    ctx.input(|input|input.events.iter().any(|event| matches!(event,Event::Key{key:Key::G, pressed:true, repeat:false, modifiers,..} if modifiers.is_none())))
}

pub struct Gallery {
    pub visible: bool,
    tiles: Tiles,
    store: Option<Store>,
    size: u32,
    wheel: f32,
    offset: f32,
    viewport: Vec2,
}

impl Gallery {
    pub fn new(store: Option<Store>, budget: Budget) -> Self {
        let size = store
            .as_ref()
            .and_then(|s| s.read().ok())
            .map_or(256, |p| p.thumbnail_size);
        Self {
            visible: false,
            tiles: Tiles {
                budget,
                edge: 0,
                active: None,
                loaded: Default::default(),
                retired: Vec::new(),
            },
            store,
            size,
            wheel: 0.,
            offset: 0.,
            viewport: Vec2::ZERO,
        }
    }

    pub fn begin_frame(&mut self, ctx: &egui::Context) {
        self.tiles
            .retired
            .retain(|(frame, _)| *frame == ctx.cumulative_frame_nr());
        if !self.visible {
            self.tiles.poll(ctx);
        }
    }

    pub fn close(&mut self, ctx: &egui::Context) {
        self.visible = false;
        self.tiles.keep(ctx, 0..0);
        ctx.request_repaint();
    }

    fn resize(&mut self, ctx: &egui::Context) {
        let previous = self.size;
        ctx.input(|i| {
            for event in &i.events {
                let steps = match event {
                    Event::Key {
                        key: Key::Plus | Key::Equals,
                        pressed: true,
                        modifiers,
                        ..
                    } if modifiers.is_none() || modifiers.shift => 1,
                    Event::Key {
                        key: Key::Minus,
                        pressed: true,
                        ..
                    } => -1,
                    Event::MouseWheel {
                        unit,
                        delta,
                        modifiers,
                    } if modifiers.command => {
                        self.wheel += match unit {
                            egui::MouseWheelUnit::Point => delta.y / 50.,
                            _ => delta.y,
                        };
                        let steps = self.wheel.trunc();
                        self.wheel -= steps;
                        steps as isize
                    }
                    _ => continue,
                };
                let index = THUMBNAIL_SIZES.binary_search(&self.size).unwrap();
                self.size = THUMBNAIL_SIZES[index
                    .saturating_add_signed(steps)
                    .min(THUMBNAIL_SIZES.len() - 1)];
            }
        });
        if previous != self.size {
            self.reveal();
            if let Some(store) = &self.store
                && let Err(error) = store.set_thumbnail_size(self.size)
            {
                eprintln!("Cannot save gallery thumbnail size: {error}");
            }
        }
    }

    pub fn reveal(&mut self) {
        self.viewport = Vec2::ZERO;
    }
    pub fn draw(&mut self, ctx: &egui::Context, session: &mut Session) {
        self.resize(ctx);
        let window = ctx.content_rect();
        let edge = window.width().clamp(1., self.size as f32);
        let columns = (window.width() / edge).floor().max(1.) as usize;
        let count = session.images().len();
        let rows = count.div_ceil(columns);
        let left = window.center().x - columns as f32 * edge * 0.5;
        let mut reveal = self.viewport != window.size();
        self.viewport = window.size();
        ctx.input(|i| {
            for event in &i.events {
                if let Event::Key {
                    key,
                    modifiers,
                    pressed: true,
                    ..
                } = event
                    && modifiers.is_none()
                {
                    let index = session.index();
                    let next = match key {
                        Key::ArrowLeft => index.saturating_sub(1),
                        Key::ArrowRight => (index + 1).min(count - 1),
                        Key::ArrowUp => index.saturating_sub(columns),
                        Key::ArrowDown => (index + columns).min(count - 1),
                        Key::Enter => {
                            self.visible = false;
                            break;
                        }
                        _ => continue,
                    };
                    session.select(next);
                    reveal = true;
                }
            }
            self.offset -= i.smooth_scroll_delta.y;
        });
        if reveal {
            let top = (session.index() / columns) as f32 * edge;
            self.offset = self
                .offset
                .clamp(top - (window.height() - edge).max(0.), top);
        }
        self.offset = self
            .offset
            .clamp(0., (rows as f32 * edge - window.height()).max(0.));
        let start = (self.offset / edge).floor() as usize * columns;
        let end = (((self.offset + window.height()) / edge).ceil() as usize * columns).min(count);
        let pixels = (edge * ctx.pixels_per_point()).ceil().clamp(1., 1024.) as u32;
        self.tiles.update(ctx, session, start..end, pixels);
        let painter = ctx.layer_painter(egui::LayerId::background());
        let click = ctx.input(|i| {
            i.pointer
                .primary_clicked()
                .then(|| i.pointer.interact_pos())
                .flatten()
        });
        for n in start..end {
            let pos = egui::pos2(
                left + (n % columns) as f32 * edge,
                window.top() + (n / columns) as f32 * edge - self.offset,
            );
            let cell = Rect::from_min_size(pos, Vec2::splat(edge));
            if click.is_some_and(|p| cell.contains(p)) {
                session.select(n);
                self.visible = false;
            }
            let rect = cell.shrink(2.);
            match self.tiles.loaded.get(&n) {
                Some(Some((texture, _))) => {
                    painter.image(
                        texture.id(),
                        rect,
                        Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                        Color32::WHITE,
                    );
                }
                Some(None) => {
                    let r = Rect::from_center_size(rect.center(), Vec2::splat(18.));
                    painter.line_segment([r.left_top(), r.right_bottom()], (2., Color32::GRAY));
                    painter.line_segment([r.left_bottom(), r.right_top()], (2., Color32::GRAY));
                }
                None => {
                    painter.rect_filled(rect, 0., Color32::from_gray(22));
                }
            }
            if session.index() == n {
                painter.rect_stroke(
                    cell.shrink(1.),
                    0.,
                    (2., Color32::LIGHT_GRAY),
                    egui::StrokeKind::Inside,
                );
            }
        }
        if !self.visible {
            self.close(ctx);
        }
    }
}

struct Active {
    index: usize,
    cancelled: Arc<AtomicBool>,
    result: mpsc::Receiver<Option<(egui::ColorImage, Reservation)>>,
}

impl Drop for Active {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

struct Tiles {
    budget: Budget,
    edge: u32,
    active: Option<Active>,
    loaded: HashMap<usize, Option<(egui::TextureHandle, Reservation)>>,
    retired: Vec<(u64, Reservation)>,
}

impl Tiles {
    fn keep(&mut self, ctx: &egui::Context, visible: Range<usize>) {
        if let Some(job) = &self.active
            && !visible.contains(&job.index)
        {
            job.cancelled.store(true, Ordering::Relaxed);
        }
        self.loaded.retain(|index, entry| {
            if visible.contains(index) {
                return true;
            }
            // The renderer applies frees after painting the current frame.
            if let Some((_, hold)) = entry.take() {
                self.retired.push((ctx.cumulative_frame_nr(), hold));
                ctx.request_repaint();
            }
            false
        });
    }

    fn poll(&mut self, ctx: &egui::Context) {
        let Some(job) = &self.active else { return };
        let result = match job.result.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Disconnected) => None,
            Err(mpsc::TryRecvError::Empty) => return,
        };
        if !job.cancelled.load(Ordering::Relaxed) {
            let tile = result.map(|(pixels, hold)| {
                (
                    ctx.load_texture("gallery", pixels, egui::TextureOptions::LINEAR),
                    hold,
                )
            });
            self.loaded.insert(job.index, tile);
        }
        self.active = None;
    }

    fn update(&mut self, ctx: &egui::Context, session: &Session, visible: Range<usize>, edge: u32) {
        let max_side = ctx.input(|i| i.max_texture_side);
        let edge = edge.min(max_side as u32);
        if edge != self.edge {
            self.keep(ctx, 0..0);
            self.edge = edge;
        }
        self.keep(ctx, visible.clone());
        self.poll(ctx);
        // Keep one decode slot even when cancellation is delayed by a blocked read.
        if self.active.is_some() || !self.retired.is_empty() {
            return;
        }
        let Some(index) = visible.clone().find(|i| !self.loaded.contains_key(i)) else {
            return;
        };
        let path = session.images()[index].clone();
        let wake = Repaint::current(ctx);
        let budget = self.budget.clone();
        let (send, result) = mpsc::channel();
        let cancelled = Arc::new(AtomicBool::new(false));
        self.active = Some(Active {
            index,
            cancelled: cancelled.clone(),
            result,
        });
        std::thread::spawn(move || {
            let tile =
                std::panic::catch_unwind(|| thumbnail(&path, edge, max_side, &budget, &cancelled))
                    .unwrap_or_default();
            let _ = send.send(tile);
            wake.request();
        });
    }
}

fn thumbnail(
    path: &std::path::Path,
    edge: u32,
    max_side: usize,
    budget: &crate::memory::Budget,
    cancelled: &std::sync::atomic::AtomicBool,
) -> Option<(egui::ColorImage, crate::memory::Reservation)> {
    let mut hold = budget.try_reserve(12 * u64::from(edge).pow(2)).ok()?;
    let (source, _memory, _) =
        crate::loading::load_cancelable(path, max_side, budget, cancelled).ok()?;
    let (w, h) = source.dimensions();
    let side = w.min(h);
    let crop = image::imageops::crop_imm(&source, (w - side) / 2, (h - side) / 2, side, side);
    let edge = edge.min(side);
    let pixels = image::imageops::thumbnail(&*crop, edge, edge);
    let image = egui::ColorImage::from_rgba_unmultiplied([edge as usize; 2], &pixels);
    drop(pixels);
    hold.resize(8 * u64::from(edge).pow(2));
    Some((image, hold))
}

#[test]
fn gallery_center_crops_both_aspects_and_releases_budget() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("crop.png");
    let budget = crate::memory::Budget::new(8 << 20);
    for (w, h) in [(12, 4), (4, 12)] {
        image::RgbaImage::from_fn(w, h, |x, y| {
            if (4..8).contains(&x.max(y)) {
                image::Rgba([255, 0, 0, 255])
            } else {
                image::Rgba([0, 0, 255, 255])
            }
        })
        .save(&path)
        .unwrap();
        let (pixels, hold) = thumbnail(&path, 4, 4096, &budget, &Default::default()).unwrap();
        assert_eq!(pixels.size, [4, 4]);
        assert!(pixels.pixels.iter().all(|p| *p == Color32::RED));
        assert!(budget.reserve(8 << 20).is_none());
        drop((pixels, hold));
        assert!(budget.reserve(8 << 20).is_some());
        assert!(thumbnail(&path, 4, 4096, &budget, &true.into()).is_none());
    }
}
