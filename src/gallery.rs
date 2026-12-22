use crate::{
    memory::{Budget, Reservation},
    preference_writer::PreferenceWriter,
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
    ctx.input(|input| {
        input.events.iter().any(|event| {
            matches!(event, Event::Key {
            key: Key::G,
            pressed: true,
            repeat: false,
            modifiers,
            ..
        } if modifiers.is_none())
        })
    })
}

struct CellPress {
    index: usize,
    origin: egui::Pos2,
    time: f64,
}

pub struct Gallery {
    pub visible: bool,
    tiles: Tiles,
    writer: PreferenceWriter<u32>,
    size: u32,
    wheel: f32,
    offset: f32,
    viewport: Vec2,
    pressed_cell: Option<CellPress>,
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
                order: None,
                visible: 0..0,
                releases: 0,
                draining: false,
                active: Vec::new(),
                loaded: Default::default(),
                retired: Vec::new(),
            },
            writer: PreferenceWriter::new(store, Store::try_set_thumbnail_size),
            size,
            wheel: 0.,
            offset: 0.,
            viewport: Vec2::ZERO,
            pressed_cell: None,
        }
    }

    pub fn begin_frame(&mut self, ctx: &egui::Context) {
        let before = self.tiles.retired.len();
        self.tiles
            .retired
            .retain(|(frame, _)| *frame == ctx.cumulative_frame_nr());
        if self.tiles.retired.len() != before {
            self.tiles.releases += 1;
        }
        if !self.visible {
            self.tiles.poll(ctx);
        }
    }

    pub fn draining(&self) -> bool {
        !self.tiles.active.is_empty() || !self.tiles.retired.is_empty()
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
            self.writer.save(self.size);
        }
    }

    pub fn reveal(&mut self) {
        self.viewport = Vec2::ZERO;
    }
    fn navigate(&mut self, ctx: &egui::Context, session: &mut Session, columns: usize) -> bool {
        let window = ctx.content_rect();
        let count = session.len();
        let mut reveal = self.viewport != window.size();
        self.viewport = window.size();
        ctx.input(|i| {
            for event in &i.events {
                // Applying egui's smoothed remainder on later frames would move
                // a selection just revealed by keyboard navigation or resize.
                if let Event::MouseWheel {
                    unit,
                    delta,
                    modifiers,
                } = event
                    && !modifiers.command
                {
                    self.offset -= delta.y
                        * match unit {
                            egui::MouseWheelUnit::Point => 1.,
                            egui::MouseWheelUnit::Line => 48.,
                            egui::MouseWheelUnit::Page => window.height(),
                        };
                    reveal = false;
                }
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
        });
        reveal
    }

    fn click(
        &mut self,
        ctx: &egui::Context,
        cell_at: impl Fn(egui::Pos2) -> Option<usize>,
    ) -> Option<usize> {
        // A frame can contain several releases. Apply egui's click limits to
        // each gesture since primary_clicked() describes the whole frame.
        let limits = ctx.options(|o| o.input_options);
        let mut start_drag = false;
        let click = ctx.input(|input| {
            // The grid already reflects all wheel events in this frame.
            // Earlier presses cannot safely target that layout.
            let events = match input
                .events
                .iter()
                .rposition(|e| matches!(e, Event::MouseWheel { .. }))
            {
                Some(wheel) => {
                    self.pressed_cell = None;
                    &input.events[wheel + 1..]
                }
                None => &input.events[..],
            };
            for event in events {
                match *event {
                    Event::PointerButton {
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers,
                        pos,
                    } => {
                        let modified = if cfg!(target_os = "macos") {
                            modifiers.mac_cmd
                        } else {
                            modifiers.alt
                        };
                        self.pressed_cell =
                            cell_at(pos).filter(|_| !modified).map(|index| CellPress {
                                index,
                                origin: pos,
                                time: input.time,
                            });
                        start_drag = self.pressed_cell.is_none();
                    }
                    Event::PointerMoved(pos)
                        if self
                            .pressed_cell
                            .as_ref()
                            .is_some_and(|p| p.origin.distance(pos) > limits.max_click_dist) =>
                    {
                        self.pressed_cell = None;
                    }
                    Event::PointerButton {
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        pos,
                        ..
                    } => {
                        // Native commands run after the whole input batch.
                        start_drag = false;
                        if let Some(press) = self.pressed_cell.take()
                            && input.time - press.time <= limits.max_click_duration
                            && press.origin.distance(pos) <= limits.max_click_dist
                            && cell_at(pos) == Some(press.index)
                        {
                            return Some(press.index);
                        }
                    }
                    _ => {}
                }
            }
            None
        });
        if start_drag {
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        click
    }

    pub fn draw(
        &mut self,
        ctx: &egui::Context,
        session: &mut Session,
        draining: bool,
        menu_active: bool,
    ) {
        self.resize(ctx);
        let window = ctx.content_rect();
        let grid = Grid::new(window, self.size);
        let reveal = self.navigate(ctx, session, grid.columns);
        if !self.visible {
            self.close(ctx);
            return;
        }
        let visible = grid.rows(session, &mut self.offset, reveal);
        let offset = self.offset;
        if menu_active {
            // Suppress a release following a press that dismissed the menu.
            self.pressed_cell = None;
        } else if let Some(n) = self.click(ctx, |pos| {
            visible
                .clone()
                .find(|&n| thumbnail_rect(grid.cell(n, offset)).contains(pos))
        }) {
            session.select(n);
            self.close(ctx);
            return;
        }
        let pixels = (grid.edge * ctx.pixels_per_point()).ceil().clamp(1., 1024.) as u32;

        self.tiles
            .update(ctx, session, visible.clone(), pixels, draining);
        let painter = ctx.layer_painter(egui::LayerId::background());
        for n in visible {
            self.tiles
                .paint(&painter, grid.cell(n, self.offset), n, session.index() == n);
        }
    }
}

struct Grid {
    window: Rect,
    columns: usize,
    edge: f32,
    left: f32,
}
impl Grid {
    fn new(window: Rect, size: u32) -> Self {
        let edge = window.width().clamp(1., size as f32);
        let columns = (window.width() / edge).floor().max(1.) as usize;
        let left = window.center().x - columns as f32 * edge * 0.5;
        Self {
            window,
            columns,
            edge,
            left,
        }
    }
    fn rows(&self, session: &Session, scroll: &mut f32, reveal: bool) -> Range<usize> {
        let Self {
            window,
            columns,
            edge,
            ..
        } = *self;
        let mut offset = *scroll;
        let count = session.len();
        let rows = count.div_ceil(columns);
        if reveal {
            let top = (session.index() / columns) as f32 * edge;
            let bottom_aligned = top + edge - window.height();
            offset = offset.clamp(top.min(bottom_aligned), top.max(bottom_aligned));
        }
        offset = offset.clamp(0., (rows as f32 * edge - window.height()).max(0.));
        let start = (offset / edge).floor() as usize * columns;
        let end = (((offset + window.height()) / edge).ceil() as usize * columns).min(count);
        *scroll = offset;
        start..end
    }
    fn cell(&self, n: usize, offset: f32) -> Rect {
        let Self {
            window,
            columns,
            edge,
            left,
        } = *self;
        let pos = egui::pos2(
            left + (n % columns) as f32 * edge,
            window.top() + (n / columns) as f32 * edge - offset,
        );
        Rect::from_min_size(pos, Vec2::splat(edge))
    }
}
fn thumbnail_rect(cell: Rect) -> Rect {
    cell.shrink(2.)
}

impl Tiles {
    fn paint(&self, painter: &egui::Painter, cell: Rect, n: usize, selected: bool) {
        let rect = thumbnail_rect(cell);
        match self.loaded.get(&n) {
            Some(Tile::Image(texture, _, animated)) => {
                painter.image(
                    texture.id(),
                    rect,
                    Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                    Color32::WHITE,
                );
                if *animated {
                    crate::animation::mark(painter, rect);
                }
            }
            Some(Tile::Failed) => {
                let r = Rect::from_center_size(rect.center(), Vec2::splat(18.));
                painter.line_segment([r.left_top(), r.right_bottom()], (2., Color32::GRAY));
                painter.line_segment([r.left_bottom(), r.right_top()], (2., Color32::GRAY));
            }
            None | Some(Tile::Retry(_)) => {
                painter.rect_filled(rect, 0., Color32::from_gray(22));
            }
        }
        if selected {
            painter.rect_stroke(
                cell.shrink(1.),
                0.,
                (2., Color32::LIGHT_GRAY),
                egui::StrokeKind::Inside,
            );
        }
    }
}

enum Tile {
    Image(egui::TextureHandle, Reservation, bool),
    Failed,
    Retry(Option<u64>),
}

const MAX_THUMBNAIL_JOBS: usize = 4;

struct Active {
    path: std::path::PathBuf,
    retry_at: Option<u64>,
    index: usize,
    cancelled: Arc<AtomicBool>,
    result:
        mpsc::Receiver<Result<(egui::ColorImage, Reservation, bool), crate::loading::LoadError>>,
}

impl Drop for Active {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

struct Tiles {
    budget: Budget,
    edge: u32,
    order: Option<u64>,
    visible: Range<usize>,
    releases: u64,
    draining: bool,
    active: Vec<Active>,
    loaded: HashMap<usize, Tile>,
    retired: Vec<(u64, Reservation)>,
}

impl Tiles {
    fn keep(&mut self, ctx: &egui::Context, visible: Range<usize>) {
        if self.visible == visible {
            return;
        }
        for job in &self.active {
            if !visible.contains(&job.index) {
                job.cancelled.store(true, Ordering::Relaxed);
            }
        }
        self.visible = visible;
        // Never start offscreen work. Keep nearby results from previous pages
        // within one eighth of the shared budget, capped at 64 MiB per window.
        let allowance = if self.visible.is_empty() {
            0
        } else {
            (self.budget.limit() / 8).min(64 << 20)
        };
        self.trim(ctx, allowance);
    }

    fn trim(&mut self, ctx: &egui::Context, mut allowance: u64) {
        let middle = self.visible.start + self.visible.len() / 2;
        let mut hidden: Vec<_> = self
            .loaded
            .keys()
            .copied()
            .filter(|n| !self.visible.contains(n))
            .collect();
        hidden.sort_unstable_by_key(|n| (n.abs_diff(middle), *n));
        for (rank, index) in hidden.into_iter().enumerate() {
            if let Tile::Image(_, hold, _) = &self.loaded[&index]
                && rank < 256
                && hold.bytes() <= allowance
            {
                allowance -= hold.bytes();
                continue;
            }
            // Texture frees take effect after painting this frame.
            if let Some(Tile::Image(_, hold, _)) = self.loaded.remove(&index) {
                self.retired.push((ctx.cumulative_frame_nr(), hold));
                ctx.request_repaint();
            }
        }
    }

    fn poll(&mut self, ctx: &egui::Context) {
        self.active.retain(|job| {
            let result = match job.result.try_recv() {
                Ok(result) => Some(result),
                Err(mpsc::TryRecvError::Disconnected) => None,
                Err(mpsc::TryRecvError::Empty) => return true,
            };
            if job.cancelled.load(Ordering::Relaxed) {
                self.releases += 1;
            } else {
                let tile = match result {
                    Some(Ok((pixels, hold, animated))) => Tile::Image(
                        ctx.load_texture("gallery", pixels, egui::TextureOptions::LINEAR),
                        hold,
                        animated,
                    ),
                    Some(Err(error)) if error.budget_shortfall.is_some() => {
                        Tile::Retry(job.retry_at)
                    }
                    _ => Tile::Failed,
                };
                // Failed retries cannot wake one another in a busy loop.
                if !matches!(tile, Tile::Retry(Some(_))) {
                    self.releases += 1;
                }
                self.loaded.insert(job.index, tile);
            }
            false
        });
    }

    fn update(
        &mut self,
        ctx: &egui::Context,
        session: &Session,
        visible: Range<usize>,
        edge: u32,
        draining: bool,
    ) {
        let max_side = ctx.input(|i| i.max_texture_side);
        let edge = edge.min(max_side as u32);
        if edge != self.edge || self.order != Some(session.order_id) {
            self.order = Some(session.order_id);
            self.keep(ctx, 0..0);
            self.edge = edge;
        }
        self.keep(ctx, visible.clone());
        self.poll(ctx);
        if self.draining && !draining {
            self.releases += 1;
        }
        self.draining = draining;
        // A blocked read may hold a slot without holding any image memory.
        // Evict hidden textures immediately and retry once after retirement.
        if visible
            .clone()
            .any(|i| matches!(self.loaded.get(&i), Some(Tile::Retry(_))))
        {
            self.trim(ctx, 0);
        }
        if self.active.len() >= MAX_THUMBNAIL_JOBS || !self.retired.is_empty() {
            return;
        }
        let mut started_retry = false;
        for index in visible {
            // The previous read may still be blocked even after cancellation,
            // resize or session replacement. Keep every occurrence in the grid.
            if self
                .active
                .iter()
                .any(|job| job.path == session.image(index))
            {
                continue;
            }
            let retry = match self.loaded.get(&index) {
                None => false,
                Some(Tile::Retry(at)) if !started_retry && *at != Some(self.releases) => true,
                _ => continue,
            };
            self.start(ctx, session, index, max_side, retry);
            started_retry |= retry;
            if self.active.len() >= MAX_THUMBNAIL_JOBS {
                break;
            }
        }
        // Permanent budget pressure must stay navigable and idle.
        if self.active.is_empty() && !draining {
            for tile in self.loaded.values_mut() {
                if matches!(tile, Tile::Retry(Some(at)) if *at == self.releases) {
                    *tile = Tile::Failed;
                }
            }
        }
    }

    fn start(
        &mut self,
        ctx: &egui::Context,
        session: &Session,
        index: usize,
        max_side: usize,
        retry: bool,
    ) {
        let edge = self.edge;
        let path = session.image(index).to_owned();
        let wake = Repaint::current(ctx);
        let budget = self.budget.clone();
        let (send, result) = mpsc::channel();
        let cancelled = Arc::new(AtomicBool::new(false));
        self.active.push(Active {
            path: path.clone(),
            retry_at: retry.then_some(self.releases),
            index,
            cancelled: cancelled.clone(),
            result,
        });
        std::thread::spawn(move || {
            let tile =
                std::panic::catch_unwind(|| thumbnail(&path, edge, max_side, &budget, &cancelled))
                    .unwrap_or_else(|_| {
                        Err(crate::loading::LoadError::new(
                            &path,
                            "Could not decode thumbnail",
                        ))
                    });
            let _ = send.send(tile);
            wake.request();
        });
    }
}

fn thumbnail(
    path: &std::path::Path,
    edge: u32,
    max_side: usize,
    budget: &Budget,
    cancelled: &AtomicBool,
) -> Result<(egui::ColorImage, Reservation, bool), crate::loading::LoadError> {
    let (source, mut hold, metadata) =
        crate::loading::load_thumbnail(path, edge, max_side, budget, cancelled)?;
    let (w, h) = source.dimensions();
    let side = w.min(h);
    let crop = image::imageops::crop_imm(&source, (w - side) / 2, (h - side) / 2, side, side);
    let edge = edge.min(side);
    // The full decoder has finished. Replace its scratch estimate with the
    // live source buffer and room for both the crop and egui conversion.
    let bytes = 8 * u64::from(edge).pow(2);
    hold.try_resize(source.as_raw().len() as u64 + bytes)
        .map_err(|shortfall| crate::loading::LoadError::budget(path, shortfall))?;
    let pixels = image::imageops::thumbnail(&*crop, edge, edge);
    let image = egui::ColorImage::from_rgba_unmultiplied([edge as usize; 2], &pixels);
    drop(pixels);
    drop(source);
    hold.resize(bytes);
    Ok((image, hold, metadata.animation.is_some()))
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
        let (pixels, hold, _) = thumbnail(&path, 4, 4096, &budget, &Default::default()).unwrap();
        assert_eq!(pixels.size, [4, 4]);
        assert!(pixels.pixels.iter().all(|p| *p == Color32::RED));
        assert!(budget.reserve(8 << 20).is_none());
        drop((pixels, hold));
        assert!(budget.reserve(8 << 20).is_some());
        assert!(thumbnail(&path, 4, 4096, &budget, &true.into()).is_err());
    }
}
