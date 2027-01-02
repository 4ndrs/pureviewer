use crate::{
    memory::{Budget, Reservation},
    preference_writer::PreferenceWriter,
    session::Session,
    window::Repaint,
};
use eframe::egui::{self, Color32, Event, Key, Rect, Vec2};
use std::{
    collections::{HashMap, VecDeque},
    ops::Range,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

use pureviewer::preferences::{GifPreviewLimit, GifThumbnails, Store, THUMBNAIL_SIZES};

pub fn take_switch_key(ctx: &egui::Context, shortcut: Key) -> bool {
    if ctx.egui_wants_keyboard_input()
        || egui::Popup::is_any_open(ctx)
        || ctx.memory(|m| m.top_modal_layer().is_some())
    {
        return false;
    }
    ctx.input_mut(|input| {
        // The gallery opens later in the frame. Don't let a second tap in
        // this batch reach the window before search can handle Escape.
        let before = input.events.len();
        input.events.retain(|event| {
            !matches!(event, Event::Key {
                key, pressed: true, repeat: false, modifiers, ..
            } if *key == shortcut && modifiers.is_none())
        });
        input.events.len() != before
    })
}

fn progress_count(cue: &str, count: usize) -> String {
    format!("{cue} {}", media_count(count))
}

fn media_count(count: usize) -> String {
    let noun = match (crate::video::enabled(), count) {
        (true, 1) => "file",
        (true, _) => "files",
        (false, 1) => "image",
        (false, _) => "images",
    };
    format!("{} {noun}", grouped_count(count))
}

pub fn grouped_count(count: usize) -> String {
    let mut digits = count.to_string();
    let mut end = digits.len();
    while end > 3 {
        end -= 3;
        digits.insert(end, ',');
    }
    digits
}

mod animated_previews;
mod folders;
mod search;
pub use search::Find;
mod status;
pub use status::status_focused;

pub(crate) mod filmstrip;
type Occurrence = (u64, usize);

#[derive(Clone, Copy)]
struct Anchor {
    occurrence: Occurrence,
    top: f32,
    edge: f32,
}

impl Anchor {
    fn top_at(self, edge: f32) -> f32 {
        // Keep the visible fraction of a clipped row, and the distance
        // from the window top for a highlight farther down the screen.
        if self.top < 0. {
            self.top * (edge / self.edge)
        } else {
            self.top
        }
    }
}

enum CellClick {
    FocusWindow,
    Highlight,
    Open,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct CellTarget {
    position: usize,
    image: Option<usize>,
}

struct PointerInput {
    tiled: bool,
    reveal: bool,
    allow_click: bool,
}

struct CellPress {
    tile: Rect,
    file: Option<crate::file_drag::File>,
    moved: bool,
    click: CellClick,
    target: CellTarget,
    origin: egui::Pos2,
    time: f64,
}

pub struct Position {
    folders: folders::Browser,
    size: u32,
    editor: Option<egui::text_edit::TextEditState>,
    search: Option<search::Bar>,
    pub visible: bool,
    offset: f32,
    follow_top: bool,
    anchor: Option<Anchor>,
    viewport: Vec2,
}

pub(crate) struct ClosedScroll {
    path_match: Option<usize>,
    anchor: Anchor,
    path: std::path::PathBuf,
    viewport: Vec2,
}

impl ClosedScroll {
    pub fn observe_batch(&mut self, session: &Session, count: usize) {
        if self.path_match.is_none() {
            self.path_match = session.find_appended_path(&self.path, count);
        }
    }
}

impl Position {
    pub fn closed_scroll(&self, session: &Session) -> Option<ClosedScroll> {
        let anchor = self.anchor.filter(|_| self.visible && !self.follow_top)?;
        let index = session.position_of(anchor.occurrence)?;
        Some(ClosedScroll {
            path_match: None,
            anchor,
            path: session.image(index).to_owned(),
            viewport: self.viewport,
        })
    }
}

impl Default for Position {
    fn default() -> Self {
        Self {
            folders: Default::default(),
            size: 0,
            editor: None,
            search: None,
            visible: false,
            offset: 0.,
            follow_top: true,
            anchor: None,
            viewport: Vec2::ZERO,
        }
    }
}

pub struct Gallery {
    folders: folders::Browser,
    pub snapshot: bool,
    progress_label: Option<String>,
    progress_slot: Option<(Vec2, Vec2)>,
    panel_bounds: Rect,
    overlay_bounds: Rect,
    motion: status::Motion,
    details: bool,
    details_height: Option<f32>,
    search: Option<search::Bar>,
    closing_search: Option<Box<search::Bar>>,
    pub visible: bool,
    was_empty: bool,
    arrival_progress_at: Option<f64>,
    tiles: Tiles,
    preview: Option<(Occurrence, Preview)>,
    writer: PreferenceWriter<u32>,
    size: u32,
    pub gif_thumbnails: GifThumbnails,
    pub gif_preview_limit: GifPreviewLimit,
    gif_workers: u32,
    limit_large_gifs: bool,
    pub spacing: u32,
    pub frame_enabled: bool,
    wheel: f32,
    offset: f32,
    follow_top: bool,
    anchor: Option<Anchor>,
    viewport: Vec2,
    pub drag: crate::file_drag::Source,
    pressed_cell: Option<CellPress>,
    held_cells: HashMap<usize, bool>,
    all_cells_held: bool,
    scrollbar: ScrollState,
}

impl Gallery {
    pub fn new(store: Option<Store>, budget: Budget) -> Self {
        let prefs = store
            .as_ref()
            .and_then(|s| s.read().ok())
            .map(|p| p.settings());
        let size = prefs.map_or(256, |p| p.thumbnail_size);
        Self {
            folders: Default::default(),
            snapshot: false,
            progress_label: None,
            progress_slot: None,
            panel_bounds: Rect::NOTHING,
            overlay_bounds: Rect::NOTHING,
            motion: Default::default(),
            details: false,
            details_height: None,
            search: None,
            closing_search: None,
            visible: false,
            was_empty: false,
            arrival_progress_at: None,
            preview: None,
            tiles: Tiles {
                previews: Default::default(),
                filmstrips: budget.filmstrips().register(),
                budget,
                edge: 0,
                order: None,
                covers: Vec::new(),
                visible: 0..0,
                releases: 0,
                draining: false,
                active: Vec::new(),
                writes: Default::default(),
                loaded: Default::default(),
                retired: Vec::new(),
            },
            writer: PreferenceWriter::new(store, size, Store::try_set_thumbnail_size),
            size,
            spacing: prefs.map_or(4, |p| p.thumbnail_spacing),
            gif_thumbnails: prefs.map(|p| p.gif_thumbnails).unwrap_or_default(),
            gif_preview_limit: prefs.map(|p| p.gif_preview_limit).unwrap_or_default(),
            gif_workers: prefs.map_or(pureviewer::preferences::DEFAULT_GIF_WORKERS, |p| {
                p.gif_workers
            }),
            limit_large_gifs: prefs.is_none_or(|p| p.limit_large_gifs),
            frame_enabled: prefs.is_none_or(|p| p.gallery_frame),
            wheel: 0.,
            offset: 0.,
            follow_top: true,
            anchor: None,
            viewport: Vec2::ZERO,
            drag: Default::default(),
            pressed_cell: None,
            held_cells: Default::default(),
            all_cells_held: false,
            scrollbar: ScrollState::default(),
        }
    }

    pub fn refresh_sources(
        &self,
        session: &Session,
    ) -> Vec<(std::path::PathBuf, Option<crate::loading::SourceVersion>)> {
        let mut sources = Vec::new();
        let mut add = |occurrence, version| {
            if let Some(index) = session.position_of(occurrence) {
                sources.push((session.image(index).to_owned(), version));
            }
        };
        for (&occurrence, tile) in &self.tiles.loaded {
            add(
                occurrence,
                match tile {
                    Tile::Image(image) | Tile::Unverified(image) => image.version,
                    _ => None,
                },
            );
        }
        if let Some((occurrence, preview)) = &self.preview {
            add(*occurrence, preview.version);
        }
        for job in &self.tiles.active {
            if !job.cancelled.load(Ordering::Relaxed) {
                add(job.occurrence, None);
            }
        }
        sources
    }

    pub fn hold_cell(&mut self, index: usize, gone: bool) {
        // A replaced file can't be offered with its old drag preview.
        // Removal or rename also invalidates a pending click.
        *self.held_cells.entry(index).or_default() |= gone;
    }

    pub fn hold_all_cells(&mut self) {
        self.pressed_cell = None;
        self.all_cells_held = true;
    }

    pub fn begin_frame(&mut self, ctx: &egui::Context) {
        self.progress_label = None;
        self.overlay_bounds = Rect::NOTHING;
        let bounds = std::mem::replace(&mut self.panel_bounds, Rect::NOTHING);
        if bounds.is_positive()
            && !egui::Popup::is_any_open(ctx)
            && ctx.memory(|m| m.top_modal_layer().is_none())
        {
            ctx.input_mut(|input| {
                // Keep egui's smooth delta for the details scroll area. Only
                // the viewer and grid consume the raw wheel events.
                let over_panel = input
                    .pointer
                    .latest_pos()
                    .is_some_and(|p| bounds.contains(p));
                input.events.retain(|event| match event {
                    Event::PointerButton {
                        pos, pressed: true, ..
                    } => !bounds.contains(*pos),
                    Event::MouseWheel { .. } | Event::Zoom(_) => !over_panel,
                    _ => true,
                })
            });
        }
        // Copy and the context menu inspect secondary presses before the
        // search controls run. Only the grid can supply a file target.
        if self.visible
            && let Some(bar) = self.search.as_ref().or(self.closing_search.as_deref())
        {
            let bounds = self.search_bounds();
            let filters = bar.filter_bounds;
            let pill = bar.pill.rect;
            let popup = egui::Popup::is_any_open(ctx);
            ctx.input_mut(|input| {
                // Keep the fading popup above the grid until its last painted frame.
                let over_filters = input
                    .pointer
                    .latest_pos()
                    .is_some_and(|p| filters.contains(p));
                input.events.retain(|event| match event {
                    Event::MouseWheel { .. } | Event::Zoom(_) => !over_filters,
                    Event::PointerButton {
                        pos, pressed: true, ..
                    } if filters.contains(*pos) => false,
                    Event::PointerButton {
                        button: egui::PointerButton::Secondary,
                        pos,
                        ..
                    } => !popup && !bounds.contains(*pos) && !pill.contains(*pos),
                    _ => true,
                });
            });
        }
    }

    pub fn begin_tiles(&mut self, ctx: &egui::Context) {
        self.held_cells.clear();
        self.all_cells_held = false;
        let before = self.tiles.retiring();
        self.tiles
            .filmstrips
            .retired
            .retain(|(frame, _)| *frame == ctx.cumulative_frame_nr());
        self.tiles
            .retired
            .retain(|(frame, _)| *frame == ctx.cumulative_frame_nr());
        if self.tiles.retiring() != before {
            self.tiles.releases += 1;
        }
        // The last cell can be removed with reads still in flight.
        // An empty watched folder draws a placeholder instead of the grid.
        if !self.visible || self.tiles.visible.is_empty() {
            self.tiles.stop_previews(ctx);
            self.tiles.poll(ctx, None);
        }
    }

    pub fn draining(&self) -> bool {
        !self.tiles.active.is_empty() || self.tiles.retiring() > 0 || self.tiles.previews.busy()
    }

    fn activate_thumbnail(&mut self, ctx: &egui::Context, session: &mut Session) {
        session.view.reset_for_image_change();
        self.open_current(ctx, session);
    }

    pub fn can_activate(&self, session: &Session) -> bool {
        (!self.folders.active || self.folders.selected_file() == Some(session.index()))
            && self.available(session)
    }

    fn available(&self, session: &Session) -> bool {
        session.matches().position(session.index()).is_some()
            && session.matches().len() > 0
            && !self.all_cells_held
            && self.held_cells.get(&session.index()) != Some(&true)
    }

    pub fn open_current(&mut self, ctx: &egui::Context, session: &Session) {
        if self.folders.active {
            self.folders.opened = true;
        }
        self.navigated(ctx, session);
        self.tiles.poll(ctx, Some(session));
        let occurrence = session.current_occurrence();
        if self.tiles.order == Some(session.order_id)
            && matches!(self.tiles.loaded.get(&occurrence), Some(Tile::Image(tile)) if tile.original.is_some())
            && let Some(Tile::Image(preview)) = self.tiles.loaded.remove(&occurrence)
        {
            self.preview = Some((occurrence, preview));
        }
        self.hide_grid(ctx);
        self.follow_top = false;
    }

    pub fn preview(&self, session: &Session) -> Option<(egui::TextureId, Vec2)> {
        let (occurrence, preview) = self.preview.as_ref()?;
        (*occurrence == session.current_occurrence())
            .then_some((preview.texture.id(), preview.original?))
    }

    pub fn release_for_playback(&mut self, ctx: &egui::Context, shortfall: u64) -> bool {
        self.clear_preview(ctx);
        let retiring: u64 = self
            .tiles
            .retired
            .iter()
            .map(|(_, hold)| hold.bytes())
            .sum();
        if retiring < shortfall {
            self.evict_cached_tabs(ctx);
        }
        self.tiles.retiring() > 0
    }

    pub fn cancel_pending(&mut self, ctx: &egui::Context) {
        self.tiles.stop_previews(ctx);
        self.clear_preview(ctx);
        for job in &self.tiles.active {
            job.cancelled.store(true, Ordering::Relaxed);
        }
    }

    pub fn clear_preview(&mut self, ctx: &egui::Context) {
        if let Some((_, preview)) = self.preview.take() {
            self.tiles
                .retired
                .push((ctx.cumulative_frame_nr(), preview.hold));
            ctx.request_repaint();
        }
    }

    pub fn waiting(&mut self, ctx: &egui::Context, count: usize, folder_since: Option<f64>) {
        self.was_empty = true;
        if count == 0
            && let Some(since) = folder_since
        {
            let remaining = since + 0.5 - ctx.input(|i| i.time);
            if remaining <= 0. {
                self.overlay(ctx, "Waiting for folder…".into());
                return;
            }
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(remaining));
        }
        self.progress(ctx, count, "Loading…");
    }

    fn progress(&mut self, ctx: &egui::Context, count: usize, cue: &str) {
        self.overlay(ctx, progress_count(cue, count));
    }

    pub fn overlay_bottom(&self, column: Rect) -> f32 {
        let search = self.search_bounds();
        let mut bottom = self.panel_bounds.bottom().max(self.overlay_bounds.bottom());
        if self.visible
            && let Some(bar) = self.search.as_ref().or(self.closing_search.as_deref())
            && bar.pill.rect.intersects(column)
        {
            bottom = bottom.max(bar.pill.rect.bottom());
        }
        if self.visible && search.intersects(column) {
            bottom.max(search.bottom())
        } else {
            bottom
        }
    }

    fn status_offset(&self, ctx: &egui::Context, bounds: Rect) -> Vec2 {
        let search = self.search_bounds();
        let bottom = if self.visible && search.expand(8.).x_range().intersects(bounds.x_range()) {
            search.bottom()
        } else if let Some(bottom) = self
            // Keep the status in place when the image controls fade or the background changes.
            .frame_layout(ctx)
            .and_then(|frame| frame.overlapping_controls(bounds))
        {
            bottom
        } else {
            return Vec2::ZERO;
        };
        egui::vec2(0., (bottom + 8. - bounds.top()).max(0.))
    }

    pub fn overlay(&mut self, ctx: &egui::Context, text: String) {
        self.overlay_after(ctx, text, Rect::NOTHING);
    }

    fn overlay_after(&mut self, ctx: &egui::Context, text: String, previous: Rect) {
        if self.snapshot {
            self.progress_label = Some(text);
            return;
        }
        let window = ctx.content_rect();
        let painter = ctx
            .layer_painter(egui::LayerId::background())
            .with_clip_rect(window);
        let visuals = &ctx.global_style().visuals;
        let frame = crate::appearance::overlay(visuals).inner_margin(egui::Margin::symmetric(8, 5));
        let available = window
            .with_min_y(window.top().max(previous.bottom()))
            .shrink(8.)
            - frame.total_margin();
        let label = painter.layout(
            text,
            egui::FontId::proportional(14.),
            visuals.strong_text_color(),
            available.width().max(1.),
        );
        let mut rect = Rect::from_min_size(available.min, label.size());
        rect = rect.translate(self.status_offset(ctx, rect + frame.total_margin()));
        self.overlay_bounds = rect + frame.total_margin();
        painter.add(frame.paint(rect));
        painter.galley(rect.min, label, visuals.strong_text_color());
    }

    pub fn switch(
        &mut self,
        ctx: &egui::Context,
        next: Position,
        current: Option<&Session>,
        incoming: Option<&Session>,
    ) -> Position {
        let saved = Position {
            folders: std::mem::take(&mut self.folders),
            size: self.size,
            editor: search::switch_editor(ctx, next.editor),
            search: self.search.take(),
            visible: self.visible,
            offset: self.offset,
            follow_top: self.follow_top,
            anchor: self.anchor,
            viewport: self.viewport,
        };
        self.hide_snapshot(ctx);
        self.clear_preview(ctx);
        if let Some(session) = current.filter(|_| self.visible) {
            self.tiles.park(session);
        }
        self.close(ctx);
        if let Some(session) = incoming.filter(|_| next.visible) {
            self.tiles.restore(session);
        }
        self.tiles
            .trim_warm(ctx, self.tiles.allowance(), MAX_OFFSCREEN_TILES);
        self.folders = next.folders;
        self.folders.pressed = None;
        self.search = next.search;
        if let Some(bar) = &mut self.search {
            bar.filter_bounds = Rect::NOTHING;
        }
        self.visible = next.visible;
        self.offset = next.offset;
        self.follow_top = next.follow_top;
        self.anchor = next.anchor;
        self.viewport = next.viewport;
        if self.size != next.size {
            self.reveal();
        }
        saved
    }

    pub fn close(&mut self, ctx: &egui::Context) {
        self.folders = Default::default();
        self.arrival_progress_at = None;
        self.hide_grid(ctx);
    }

    fn hide_grid(&mut self, ctx: &egui::Context) {
        self.folders.pressed = None;
        self.closing_search = None;
        search::hide_filters(ctx);
        if let Some(bar) = &mut self.search {
            bar.filter_bounds = Rect::NOTHING;
            bar.pending_move = None;
        }
        self.follow_top = true;
        self.anchor = None;
        self.scrollbar = ScrollState::default();
        self.pressed_cell = None;
        self.was_empty = false;
        self.visible = false;
        self.tiles.keep(ctx, None, 0..0);
        ctx.request_repaint();
    }

    pub fn poll_thumbnail_size(&mut self) -> crate::preference_writer::Status {
        self.writer.poll()
    }

    pub fn apply_thumbnail_size(&mut self, size: u32) {
        self.writer.observe(size);
        if self.size != size {
            self.size = size;
            self.reveal();
        }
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
                        ..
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
            ctx.request_repaint();
        }
    }

    pub fn hold_order(&self, ctx: &egui::Context) -> bool {
        // A ready update must not change the target between the last paint
        // and this frame's input, even for a press and release in one frame.
        self.visible
            && (self.search.as_ref().is_some_and(|s| s.activate.is_some())
                || self.drag.active()
                || self.pressed_cell.is_some()
                || self.scrollbar.grab.is_some()
                || ctx.input(|i| {
                    i.events.iter().any(|e| match e {
                        Event::PointerButton {
                            button: egui::PointerButton::Primary,
                            pressed: true,
                            ..
                        } => true,
                        Event::MouseWheel {
                            modifiers, delta, ..
                        } => self.follow_top && !modifiers.command && delta.y != 0.,
                        Event::Key {
                            key:
                                Key::ArrowUp
                                | Key::ArrowDown
                                | Key::ArrowLeft
                                | Key::ArrowRight
                                | Key::End
                                | Key::PageUp
                                | Key::PageDown
                                | Key::G
                                | Key::Enter,
                            pressed: true,
                            repeat: false,
                            modifiers,
                            ..
                        } => modifiers.is_none(),
                        _ => false,
                    })
                }))
    }

    pub fn preserve_selection(&mut self) {
        self.follow_top = false;
    }

    pub fn order_changed(&mut self, session: &mut Session) {
        if self.visible && self.follow_top {
            self.offset = 0.;
            session.select(0);
        } else if self.visible && self.anchor.is_some() {
            self.restore_anchor(session);
        } else if session.sort() != pureviewer::discovery::Sort::Original {
            self.reveal();
        }
    }

    pub fn update_arrival_progress(
        &mut self,
        ctx: &egui::Context,
        session: &Session,
        started: bool,
    ) {
        if !session.extending() || session.pending_since().is_some() {
            self.arrival_progress_at = None;
        } else if started {
            self.arrival_progress_at = Some(ctx.input(|i| i.time) + 0.150);
        }
    }

    pub fn showing_sort_progress(&self, ctx: &egui::Context, session: &Session) -> bool {
        session.extending()
            && session.pending_since().is_none()
            && self
                .arrival_progress_at
                .is_none_or(|at| ctx.input(|i| i.time) >= at)
    }

    fn invalidate(&mut self, ctx: &egui::Context, occurrence: Occurrence) {
        self.folders.invalidate();
        self.tiles.filmstrips.remove(ctx, |id| id == occurrence);
        if self
            .preview
            .as_ref()
            .is_some_and(|(id, _)| *id == occurrence)
        {
            self.clear_preview(ctx);
        }
        for job in &self.tiles.active {
            if job.occurrence == occurrence {
                job.cancelled.store(true, Ordering::Relaxed);
            }
        }
        if let Some(Tile::Image(preview) | Tile::Unverified(preview)) =
            self.tiles.loaded.remove(&occurrence)
        {
            self.tiles
                .retired
                .push((ctx.cumulative_frame_nr(), preview.hold));
            ctx.request_repaint();
        }
        self.tiles.writes.retain(|(id, _, _)| *id != occurrence);
    }

    pub fn removed(
        &mut self,
        ctx: &egui::Context,
        session: &Session,
        removal: crate::session::Removal,
    ) {
        self.invalidate(ctx, removal.occurrence);
        if session.len() == 0 {
            self.hide_grid(ctx);
            self.visible = true;
            self.reveal();
            return;
        }
        if let Some(anchor) = self.anchor
            && anchor.occurrence == removal.occurrence
        {
            self.anchor = removal.neighbor.map(|occurrence| Anchor {
                occurrence,
                ..anchor
            });
        }
        self.restore_anchor(session);
    }

    pub fn arrived(&mut self, ctx: &egui::Context, occurrence: Occurrence) {
        self.invalidate(ctx, occurrence);
        if self.tiles.writes.len() == 256 {
            self.tiles.writes.pop_front();
        }
        self.tiles.writes.push_back((occurrence, Instant::now(), 0));
    }

    pub fn retry_open(&mut self, ctx: &egui::Context, session: &Session) -> bool {
        let Some((_, start, attempts)) = self
            .tiles
            .writes
            .iter_mut()
            .find(|(id, _, _)| *id == session.current_occurrence())
        else {
            return false;
        };
        if *attempts >= 4 || start.elapsed() >= Duration::from_secs(4) {
            return false;
        }
        let due = Duration::from_millis(200 * ((2 << *attempts) - 1));
        let delay = due.saturating_sub(start.elapsed());
        ctx.request_repaint_after(delay);
        if delay.is_zero() {
            *attempts += 1;
            return true;
        }
        false
    }

    pub fn order_extended(&mut self, session: &mut Session, grew: bool) {
        self.folders.invalidate();
        if !self.visible {
            return;
        }
        if grew && self.follow_top {
            session.select(0);
        }
        self.restore_anchor(session);
    }

    pub fn restore_scroll(&mut self, session: &Session, mut scroll: ClosedScroll) {
        // Prefer the same occurrence. An earlier file may have disappeared
        // since close, so also try the path found during rediscovery.
        let source = scroll.anchor.occurrence.1;
        let occurrence = [Some(source), scroll.path_match]
            .into_iter()
            .flatten()
            .map(|source| (session.session_id, source))
            .find(|&id| {
                session.match_position_of(id).is_some()
                    && session.occurrence_path(id) == scroll.path
            });
        if let Some(id) = occurrence {
            scroll.anchor.occurrence = id;
            self.follow_top = false;
            self.viewport = scroll.viewport;
            self.anchor = Some(scroll.anchor);
            self.restore_anchor(session);
        }
    }

    fn restore_anchor(&mut self, session: &Session) {
        // A new order can replace every visible cell without changing the range.
        self.tiles.visible = 0..0;
        if self.follow_top {
            self.offset = 0.;
        } else {
            let grid = self.grid(Rect::from_min_size(egui::Pos2::ZERO, self.viewport));
            self.align_anchor(session, &grid);
        }
    }

    fn grid(&self, window: Rect) -> Grid {
        Grid::new(window, self.size, self.spacing, self.frame_enabled)
    }

    fn align_anchor(&mut self, session: &Session, grid: &Grid) {
        if let Some(anchor) = self.anchor
            && let Some(index) = session.match_position_of(anchor.occurrence)
        {
            // Keep the same occurrence across successive sub-row insertions.
            // Picking the new leftmost cell each time would slowly lose it.
            self.offset = grid.cell(index, 0.).top() - grid.window.top() - anchor.top_at(grid.edge);
        }
    }

    pub fn reveal(&mut self) {
        self.viewport = Vec2::ZERO;
    }
    fn navigate(&mut self, events: &[Event], session: &mut Session, grid: &Grid) -> bool {
        let Grid {
            window,
            columns,
            edge,
            ..
        } = *grid;
        let count = session.matches().len();
        let mut reveal =
            self.viewport != window.size() || self.anchor.is_some_and(|a| a.edge != edge);
        if reveal && !self.follow_top {
            self.align_anchor(session, grid);
            if let Some(anchor) = self.anchor
                && anchor.occurrence != session.current_occurrence()
            {
                // Preserve the selection fallback when one row covered the
                // viewport and narrowing to one column would clip it away.
                reveal = window.width() < self.viewport.x
                    && columns == 1
                    && anchor.top + anchor.edge >= self.viewport.y
                    && anchor.top + edge <= 0.;
            }
        }
        self.viewport = window.size();
        let pending = self.search.as_mut().and_then(|bar| bar.pending_move.take());
        for event in pending.iter().chain(events) {
            if matches!(event, Event::MouseWheel { modifiers, .. } if !modifiers.command) {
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
                if session.reordering_matches()
                    && matches!(
                        key,
                        Key::ArrowUp
                            | Key::ArrowDown
                            | Key::ArrowLeft
                            | Key::ArrowRight
                            | Key::PageUp
                            | Key::PageDown
                            | Key::End
                    )
                    && let Some(bar) = &mut self.search
                {
                    bar.pending_move = Some(event.clone());
                    continue;
                }
                let index = session.matches().position(session.index()).unwrap();
                if *key == Key::Enter && self.can_activate(session) {
                    self.visible = false;
                    break;
                }
                let Some(next) = grid.step(*key, index, count) else {
                    continue;
                };
                if *key == Key::Home {
                    self.anchor = None;
                    self.offset = 0.;
                } else if *key == Key::End {
                    self.offset = grid.height(count) - window.height();
                }
                self.follow_top = *key == Key::Home;
                session.select(session.matches().session_index(next));
                if let Some(bar) = &mut self.search {
                    bar.moved(session.current_occurrence());
                }
                reveal = true;
            }
        }
        reveal
    }

    fn start_file_drag(&mut self, ctx: &egui::Context, session: &Session) {
        // Try the file once. A rejected or unsupported drag still owns
        // the pressed cell until release, pointer loss or focus loss.
        if let Some(press) = &mut self.pressed_cell
            && press.moved
            && let Some(file) = press.file.take()
            && let Some(index) = press.target.image
            && !self.held_cells.contains_key(&index)
        {
            let preview = self.tiles.drag_preview(session, index, &file.path);
            self.drag.start(
                ctx,
                file,
                preview.map(|p| crate::file_drag::Preview {
                    image: &p.pixels,
                    bounds: press.tile.translate(-press.origin.to_vec2()),
                    uv: p.crop(),
                }),
            );
            // On handoff the system owns mouse-up and start clears the button.
            if !ctx.input(|i| i.pointer.primary_down()) {
                self.pressed_cell = None;
            }
        }
    }

    fn pointer_input(
        &mut self,
        ctx: &egui::Context,
        bar: &Scrollbar,
        grid: &Grid,
        session: &Session,
        PointerInput {
            tiled,
            reveal,
            allow_click,
        }: PointerInput,
    ) -> Option<(CellTarget, CellClick)> {
        let search = self.search_bounds();
        let hits = session.matches();
        let mut offset = if self.folders.active {
            self.folders.offset
        } else {
            self.offset
        };
        let cell_at = |gallery: &Gallery, pos: egui::Pos2, offset: f32| {
            if search.contains(pos) || !grid.window.contains(pos) {
                return None;
            }
            let count = if gallery.folders.active {
                gallery.folders.len()
            } else {
                hits.len()
            };
            grid.rows(count, offset).find_map(|position| {
                let tile = grid.tile(position, offset);
                tile.contains(pos).then(|| {
                    let image = if gallery.folders.active {
                        gallery.folders.file(position)
                    } else {
                        Some(hits.session_index(position))
                    };
                    (
                        CellTarget { position, image },
                        tile,
                        image.and_then(|i| session.drag_file(i)),
                    )
                })
            })
        };
        // A frame can contain several releases. Apply egui's click limits to
        // each gesture since primary_clicked() describes the whole frame.
        let limits = ctx.options(|o| o.input_options);
        let mut start_drag = false;
        // The text editor may have surrendered focus while drawing this frame.
        let mut editing = self.search.as_ref().is_some_and(|s| s.editing_at_press);
        let click = ctx.input(|input| {
            let mut highlight = None;
            // A focus gain and the activating press can arrive together in
            // either order. Only the first primary press consumes that gain.
            let mut focused = input
                .events
                .iter()
                .find_map(|event| match event {
                    Event::WindowFocused(gained) => Some(!gained),
                    _ => None,
                })
                .unwrap_or(input.focused);
            let mut activating = !focused && self.pressed_cell.is_none();
            // Wheel input invalidates cell targets, but a scrollbar gesture
            // can start before the last wheel event in the same frame.
            let last_wheel = input
                .events
                .iter()
                .rposition(|e| matches!(e, Event::MouseWheel { .. }));
            // Wheel input cancels activation, but the hold lasts until release.
            if last_wheel.is_some()
                && let Some(press) = &mut self.pressed_cell
            {
                press.moved = true;
                press.file = None;
            }
            for (index, event) in input.events.iter().enumerate() {
                match *event {
                    // Apply raw deltas in pointer order unless keyboard reveal
                    // or a captured thumb owns the offset.
                    Event::MouseWheel {
                        unit,
                        delta,
                        modifiers,
                        ..
                    } if !reveal && !modifiers.command && self.scrollbar.grab.is_none() => {
                        if delta.y != 0. {
                            self.follow_top = false;
                            self.anchor = None;
                        }
                        let scale = match unit {
                            egui::MouseWheelUnit::Point => 1.,
                            egui::MouseWheelUnit::Line => 48.,
                            egui::MouseWheelUnit::Page => bar.track.height(),
                        };
                        offset = (offset - delta.y * scale).clamp(0., bar.max_offset);
                    }
                    _ if !allow_click => continue,
                    Event::PointerButton {
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers,
                        pos,
                    } => {
                        let focus_only = std::mem::take(&mut activating) || !focused;
                        if bar.contains(pos) {
                            self.pressed_cell = None;
                            start_drag = false;
                            self.follow_top = false;
                            self.anchor = None;
                            offset = self.scrollbar.press(bar, pos.y, offset, input.time);
                            continue;
                        }
                        if self.all_cells_held {
                            continue;
                        }
                        let cancelled = last_wheel.is_some_and(|wheel| index < wheel);
                        let modified = crate::window::drag_modifier(modifiers);
                        self.pressed_cell = cell_at(self, pos, offset).filter(|_| !modified).map(
                            |(target, tile, path)| CellPress {
                                tile,
                                file: path
                                    .filter(|_| !cancelled && modifiers.is_none())
                                    .and_then(|path| self.drag.press(path, pos, input.viewport())),
                                moved: cancelled,
                                click: if focus_only {
                                    CellClick::FocusWindow
                                } else if editing {
                                    CellClick::Highlight
                                } else {
                                    CellClick::Open
                                },
                                target,
                                origin: pos,
                                time: input.time,
                            },
                        );
                        start_drag =
                            !cancelled && (modified || (!tiled && self.pressed_cell.is_none()));
                    }
                    Event::WindowFocused(true) => focused = true,
                    Event::PointerGone | Event::WindowFocused(false) => {
                        if matches!(event, Event::WindowFocused(false)) {
                            focused = false;
                            activating = true;
                        }
                        self.scrollbar.grab = None;
                        self.pressed_cell = None;
                        start_drag = false;
                    }
                    Event::PointerMoved(pos) => {
                        if let Some(press) = &mut self.pressed_cell {
                            press.moved |= press.origin.distance(pos) > limits.max_click_dist;
                        }
                    }
                    Event::PointerButton {
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        pos,
                        ..
                    } => {
                        // Native commands run after the whole input batch.
                        start_drag = false;
                        if let Some(grab) = self.scrollbar.grab.take() {
                            offset = bar.offset(pos.y, grab);
                            continue;
                        }
                        if let Some(press) = self.pressed_cell.take()
                            && !press.moved
                            && !press
                                .target
                                .image
                                .is_some_and(|index| self.held_cells.get(&index) == Some(&true))
                            && input.time - press.time <= limits.max_click_duration
                            && press.origin.distance(pos) <= limits.max_click_dist
                            && cell_at(self, pos, offset)
                                .is_some_and(|(target, ..)| target == press.target)
                        {
                            editing = false;
                            match press.click {
                                CellClick::FocusWindow => {}
                                CellClick::Open => return Some((press.target, press.click)),
                                CellClick::Highlight => {
                                    highlight = Some((press.target, press.click))
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
            if let (Some(grab), Some(pos)) = (self.scrollbar.grab, input.pointer.latest_pos()) {
                // Recompute even with a stationary pointer as new rows arrive.
                offset = bar.offset(pos.y, grab);
            }
            highlight
        });
        if self.folders.active {
            self.folders.offset = offset;
        } else {
            self.offset = offset;
        }
        if start_drag {
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        click
    }

    #[cfg(target_os = "macos")]
    pub fn thumbnail_resizing(&self) -> (bool, bool) {
        (
            Some(&self.size) != THUMBNAIL_SIZES.last(),
            Some(&self.size) != THUMBNAIL_SIZES.first(),
        )
    }

    #[cfg(target_os = "macos")]
    pub fn selected_copy_target(
        &self,
        session: &Session,
    ) -> Option<(usize, crate::loading::SourceVersion)> {
        if self.tiles.order != Some(session.order_id) || !self.can_activate(session) {
            return None;
        }
        self.copy_target(session, session.index())
    }

    pub fn copy_index(
        &self,
        ctx: &egui::Context,
        session: &Session,
        pos: egui::Pos2,
    ) -> Option<(usize, crate::loading::SourceVersion)> {
        let grid = self.grid(ctx.content_rect());
        if !self.visible
            || self.viewport != grid.window.size()
            || self.was_empty
            || self.tiles.order != Some(session.order_id)
            || !grid.window.contains(pos)
            || Scrollbar::new(
                ctx,
                &grid,
                if self.folders.active {
                    self.folders.len()
                } else {
                    session.matches().len()
                },
            )
            .contains(pos)
        {
            return None;
        }
        if folders::button(grid.window).contains(pos) {
            return None;
        }
        if self.folders.active {
            let index = self.folders.file_at(&grid, pos)?;
            return self.copy_target(session, index);
        }
        let index = self
            .tiles
            .visible
            .clone()
            .find(|&n| grid.tile(n, self.offset).contains(pos))?;
        let index = session.matches().session_index(index);
        self.copy_target(session, index)
    }

    fn copy_target(
        &self,
        session: &Session,
        index: usize,
    ) -> Option<(usize, crate::loading::SourceVersion)> {
        match self.tiles.loaded.get(&session.occurrence(index))? {
            Tile::Image(preview)
                if preview.animation.is_none()
                    && crate::video::format(session.image(index)).is_none() =>
            {
                Some((index, preview.version?))
            }
            _ => None,
        }
    }

    pub fn draw(
        &mut self,
        ctx: &egui::Context,
        tiled: bool,
        session: &mut Session,
        draining: bool,
        receiving: bool,
        menu_active: bool,
    ) {
        let old_offset = self.offset;
        self.resize(ctx);
        let window = ctx.content_rect();
        let grid = self.grid(window);
        self.mode_input(ctx, session, menu_active);
        if self.folders.active {
            self.draw_folders(ctx, session, &grid, tiled, draining, menu_active);
            if self.visible {
                self.show_progress(ctx, session, receiving);
                self.paint_mode(ctx);
            }
            return;
        }
        self.tiles.set_covers(Vec::new());
        if session.matches().len() == 0 {
            self.paint_mode(ctx);
            self.tiles.keep(ctx, None, 0..0);
            self.was_empty = true;
            self.show_progress(ctx, session, receiving);
            ctx.layer_painter(egui::LayerId::background()).text(
                self.notice_rect(ctx).center(),
                egui::Align2::CENTER_CENTER,
                if session.searching() {
                    "Searching…"
                } else {
                    "No matches"
                },
                egui::FontId::proportional(16.),
                ctx.global_style().visuals.text_color(),
            );
            return;
        }
        if session.matches().position(session.index()).is_none() {
            session.select(session.matches().session_index(0));
        }
        let mut reveal = ctx.input(|i| self.navigate(&i.events, session, &grid));
        if self.take_activation(session) {
            self.visible = false;
        }
        if !self.visible {
            self.activate_thumbnail(ctx, session);
            return;
        }
        // Reflow may move the anchored occurrence away from the first column.
        // Only a subsequent scroll or clamp should pick a new leftmost cell.
        let aligned_offset = self.offset;
        let bar = Scrollbar::new(ctx, &grid, session.matches().len());
        let hits = session.matches();
        let mut selected = hits.position(session.index()).unwrap();
        grid.clamp_offset(selected, &mut self.offset, reveal, bar.max_offset);
        let before_pointer = self.offset;
        // A click queued before the first cells arrived has no target.
        let was_empty = std::mem::take(&mut self.was_empty);
        let allow_click = !menu_active && !was_empty;
        if !allow_click {
            self.pressed_cell = None;
            self.scrollbar.grab = None;
        }
        if let Some((
            CellTarget {
                position,
                image: Some(n),
            },
            click,
        )) = self.pointer_input(
            ctx,
            &bar,
            &grid,
            session,
            PointerInput {
                tiled,
                reveal,
                allow_click,
            },
        ) {
            session.select(n);
            if matches!(click, CellClick::Open) {
                self.activate_thumbnail(ctx, session);
                return;
            }
            self.follow_top = false;
            self.highlighted_by_click(ctx, session);
            selected = position;
            if let Some(search) = &mut self.search
                && !search.after_click.is_empty()
            {
                let events = std::mem::take(&mut search.after_click);
                reveal = self.navigate(&events, session, &grid);
                if !self.visible {
                    self.activate_thumbnail(ctx, session);
                    return;
                }
                selected = session
                    .matches()
                    .position(session.index())
                    .unwrap_or(position);
                grid.clamp_offset(selected, &mut self.offset, reveal, bar.max_offset);
            }
        }
        let hits = session.matches();
        self.start_file_drag(ctx, session);
        let visible = grid.rows(hits.len(), self.offset);
        // A partial search can clamp the viewport before the anchored match
        // has a rank. Keep its saved offset unless the user moves again.
        let moved = self.offset != aligned_offset
            && (!session.reordering_matches() || self.offset != before_pointer);
        if !self.follow_top && (reveal || self.anchor.is_none() || moved) {
            // At large offsets rounding can clamp an anchored row by a few
            // pixels. That isn't a scroll and must not replace the selection
            // with the first visible cell of an incomplete result set.
            let keep_selected = self
                .anchor
                .is_some_and(|a| a.occurrence == session.current_occurrence());
            let index = if (reveal || keep_selected) && self.offset == before_pointer {
                selected
            } else if self.offset == before_pointer
                && let Some(anchor) = self.anchor
                && let Some(index) = session.match_position_of(anchor.occurrence)
                && visible.contains(&index)
            {
                // A shorter last row can clamp the scroll position during
                // reflow. Keep the same occurrence even if it changed column.
                index
            } else {
                visible.start
            };
            let top = grid.cell(index, self.offset).top() - window.top();
            self.anchor = Some(Anchor {
                occurrence: session.occurrence(hits.session_index(index)),
                top,
                edge: grid.edge,
            });
        }
        // Round the painted edge up so small resizes can reuse sharp textures
        // instead of cancelling every visible decode on each pixel of movement.
        // Size the cache for Compact so spacing changes reuse the same textures.
        let edge = Grid::new(window, self.size, 4, self.frame_enabled)
            .tile(0, 0.)
            .width();
        let pixels =
            ((edge * ctx.pixels_per_point()).ceil().clamp(1., 1024.) as u32).next_multiple_of(32);

        let now = ctx.input(|i| i.time);
        let moved = self.offset != old_offset;
        let scrubbing = self.scrollbar.scrubbing(ctx, moved, now);
        self.tiles
            .update(ctx, session, visible.clone(), pixels, draining, scrubbing);
        self.update_previews(ctx, session, &grid, &bar, menu_active || scrubbing);
        let painter = ctx
            .layer_painter(egui::LayerId::background())
            .with_clip_rect(window);
        let style = ctx.global_style();
        for n in visible {
            let tile = grid.tile(n, self.offset);
            self.tiles.paint(
                &painter,
                &style.visuals,
                tile,
                (
                    session.occurrence(hits.session_index(n)),
                    crate::video::format(session.image(hits.session_index(n))).is_some(),
                ),
                (selected == n).then(|| grid.highlight(tile, painter.pixels_per_point())),
                self.scrollbar.defer_until,
            );
        }
        self.scrollbar
            .draw(ctx, &bar, &painter, self.offset, moved, now);
        self.show_progress(ctx, session, receiving);
        self.paint_mode(ctx);
    }

    pub fn show_progress(&mut self, ctx: &egui::Context, session: &Session, receiving: bool) {
        let now = ctx.input(|i| i.time);
        if receiving {
            let cue = session
                .pending_since()
                .and_then(|started| crate::placeholder::sorting_label(ctx, started, session.sort()))
                .unwrap_or("Loading…");
            self.progress(ctx, session.discovered_len(), cue);
        } else if let Some(at) = self.arrival_progress_at
            && now < at
        {
            ctx.request_repaint_after(Duration::from_secs_f64(at - now));
        } else if self.showing_sort_progress(ctx, session) {
            self.overlay(
                ctx,
                format!(
                    "Sorting… {} / {}",
                    grouped_count(session.published_images()),
                    grouped_count(session.discovered_len())
                ),
            );
        }
    }

    pub fn refresh_label(
        &self,
        ctx: &egui::Context,
        opening: &crate::opening::Opening,
        show_info: bool,
    ) -> Option<String> {
        if !self.snapshot && opening.refresh_failed() {
            return Some("Folder unavailable. Refresh to retry.".into());
        }
        if !show_info || !crate::placeholder::progress_due(ctx, opening.refreshing_since()?) {
            return None;
        }
        ctx.request_repaint_after(Duration::from_millis(100));
        use crate::opening::RefreshProgress;
        let count = |checked| {
            let noun = if checked == 1 { "check" } else { "checks" };
            format!("{} {noun}", grouped_count(checked))
        };
        let label = |cue: &str, checked| {
            if checked == 0 {
                cue.into()
            } else {
                format!("{cue} {}", count(checked))
            }
        };
        match opening
            .refresh_progress()
            .unwrap_or(RefreshProgress::Initial(0))
        {
            // The disabled Refresh action already says “Checking…”.
            RefreshProgress::Initial(checked) if self.snapshot => {
                (checked > 0).then(|| count(checked))
            }
            RefreshProgress::Initial(checked) => Some(label("Refreshing…", checked)),
            RefreshProgress::CatchUp(checked) => Some(label("Catching up…", checked)),
            RefreshProgress::Both(first, second) => Some(format!(
                "{}\n{}",
                label("Refreshing…", first),
                label("Catching up…", second),
            )),
        }
    }

    pub fn status(
        &mut self,
        ctx: &egui::Context,
        session: &mut Session,
        show_info: bool,
        opening: &crate::opening::Opening,
    ) {
        if let Some(label) = self.refresh_label(ctx, opening, show_info) {
            // A retry warning can share this corner with discovery progress.
            self.overlay_after(ctx, label, self.overlay_bounds);
        } else if show_info
            && let Some(started) = session.pending_since()
            && crate::placeholder::progress_due(ctx, started)
            && let Some(progress) = session.sort_progress(ctx)
        {
            use crate::session::SortProgress;
            let count = |cue: &str, done, total| {
                format!("{cue}… {} / {}", grouped_count(done), grouped_count(total))
            };
            let label = match progress {
                SortProgress::ReadingDates(done, total) => count("Reading dates", done, total),
                SortProgress::SortingNames(done, total) => count("Sorting names", done, total),
                SortProgress::Merging(done, total) => count("Merging", done, total),
                SortProgress::Shuffling(total) => progress_count("Shuffling…", total),
                SortProgress::Sorting => "Sorting…".into(),
            };
            self.overlay(ctx, label);
        } else if show_info && self.folders.active {
            if !self.visible {
                self.folders.refresh(session, self.saved_filter().cloned());
            }
            let (position, count) = self
                .folders
                .counter((!self.visible).then(|| session.index()));
            if let Some(position) = position {
                self.position(ctx, position, count);
            } else {
                self.overlay(ctx, media_count(count));
            }
        } else if show_info && let Some(index) = session.matches().position(session.index()) {
            self.position(ctx, index, session.matches().len());
        }
    }

    pub fn position(&mut self, ctx: &egui::Context, index: usize, total: usize) {
        self.overlay(
            ctx,
            format!("{} of {}", grouped_count(index + 1), grouped_count(total)),
        );
    }
}

#[derive(Default)]
struct ScrollState {
    grab: Option<f32>,
    last_scroll: Option<f64>,
    defer_until: f64,
}

impl ScrollState {
    fn draw(
        &mut self,
        ctx: &egui::Context,
        bar: &Scrollbar,
        painter: &egui::Painter,
        offset: f32,
        moved: bool,
        now: f64,
    ) {
        let expanded = self.grab.is_some()
            || ctx.input(|i| i.pointer.hover_pos().is_some_and(|p| bar.contains(p)));
        if expanded || moved {
            self.last_scroll = Some(now);
        }
        if let Some(last) = self.last_scroll {
            bar.paint(ctx, painter, offset, expanded, now - last);
        }
    }

    const SETTLE_SECONDS: f64 = 0.1;

    fn press(&mut self, bar: &Scrollbar, y: f32, offset: f32, now: f64) -> f32 {
        // Keep the grab point proportional across resizes. Track clicks center the thumb.
        let fraction = (y - bar.top(offset)) / bar.length;
        let grab = if (0.0..=1.0).contains(&fraction) {
            fraction
        } else {
            0.5
        };
        self.grab = Some(grab);
        self.defer_until = now + Self::SETTLE_SECONDS;
        bar.offset(y, grab)
    }

    fn scrubbing(&mut self, ctx: &egui::Context, moved: bool, now: f64) -> bool {
        // Pause loading cues on any scroll. Only a thumb drag defers work.
        if moved {
            self.defer_until = now + Self::SETTLE_SECONDS;
        }
        if self.grab.is_none() || now >= self.defer_until {
            return false;
        }
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(self.defer_until - now));
        true
    }
}

struct Scrollbar {
    track: Rect,
    length: f32,
    max_offset: f32,
}

impl Scrollbar {
    fn new(ctx: &egui::Context, grid: &Grid, count: usize) -> Self {
        let window = grid.window;
        let height = window.height();
        let content = grid.height(count);
        let track = window.with_min_x(window.right() - ctx.global_style().spacing.scroll.bar_width);
        Self {
            track,
            length: (height * height / content).max(32.).min(height * 0.95),
            max_offset: (content - height).max(0.),
        }
    }

    fn paint(
        &self,
        ctx: &egui::Context,
        painter: &egui::Painter,
        offset: f32,
        expanded: bool,
        age: f64,
    ) {
        if self.max_offset == 0. || age >= 2.5 {
            return;
        }
        if !expanded {
            if age < 2. {
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(2. - age));
            } else {
                ctx.request_repaint();
            }
        }
        let top = self.top(offset);
        let fade = ((2.5 - age) * 2.).min(1.) as f32;
        crate::scrollbar::paint(
            painter,
            self.track,
            1,
            top..top + self.length,
            expanded,
            fade,
        );
    }

    fn contains(&self, pos: egui::Pos2) -> bool {
        self.max_offset > 0. && self.track.height() > 0. && self.track.contains(pos)
    }

    fn top(&self, offset: f32) -> f32 {
        self.track.top() + offset / self.max_offset * (self.track.height() - self.length)
    }

    fn offset(&self, y: f32, grab: f32) -> f32 {
        let travel = self.track.height() - self.length;
        if travel <= 0. {
            return 0.;
        }
        ((y - self.track.top() - self.length * grab) / travel).clamp(0., 1.) * self.max_offset
    }
}

struct Grid {
    window: Rect,
    columns: usize,
    edge: f32,
    gap: f32,
    inset: f32,
}
impl Grid {
    fn step(&self, key: Key, index: usize, count: usize) -> Option<usize> {
        let columns = self.columns;
        Some(match key {
            Key::Home => 0,
            Key::End => count - 1,
            Key::PageUp | Key::PageDown => {
                let page = (((self.window.height() + self.gap) / self.edge) as usize).max(1);
                let row = index / columns;
                let target = if key == Key::PageUp {
                    row.saturating_sub(page)
                } else {
                    row.saturating_add(page).min((count - 1) / columns)
                };
                (target * columns + index % columns).min(count - 1)
            }
            Key::ArrowLeft => index.saturating_sub(1),
            Key::ArrowRight => (index + 1).min(count - 1),
            Key::ArrowUp => index.saturating_sub(columns),
            Key::ArrowDown => (index + columns).min(count - 1),
            _ => return None,
        })
    }

    fn new(window: Rect, size: u32, spacing: u32, framed: bool) -> Self {
        let width = window.width().max(1.);
        let columns = (width / size as f32).round().max(1.) as usize;
        // A framed row has one fewer gap than tiles. Include the missing
        // trailing gap in the pitch so every row shares the same squares.
        let gap = if framed { spacing as f32 } else { 0. };
        let edge = (width + gap) / columns as f32;
        let inset = if framed {
            0.
        } else {
            (spacing as f32).min((edge - 4.).max(0.)) * 0.5
        };
        Self {
            window,
            columns,
            edge,
            gap,
            inset,
        }
    }
    fn clamp_offset(&self, index: usize, scroll: &mut f32, reveal: bool, max_offset: f32) {
        let Self {
            window,
            columns,
            edge,
            ..
        } = *self;
        let mut offset = *scroll;

        if reveal {
            let top = (index / columns) as f32 * edge;
            let bottom_aligned = top + edge - self.gap - window.height();
            offset = offset.clamp(top.min(bottom_aligned), top.max(bottom_aligned));
        }
        *scroll = offset.clamp(0., max_offset);
    }

    fn rows(&self, count: usize, offset: f32) -> Range<usize> {
        let Self {
            window,
            columns,
            edge,
            ..
        } = *self;
        let start = ((offset + self.gap) / edge).floor() as usize * columns;
        let end = (((offset + window.height()) / edge).ceil() as usize * columns).min(count);
        start..end
    }
    fn cell(&self, n: usize, offset: f32) -> Rect {
        let Self {
            window,
            columns,
            edge,
            ..
        } = *self;
        let pos = egui::pos2(
            window.left() + (n % columns) as f32 * edge,
            window.top() + (n / columns) as f32 * edge - offset,
        );
        Rect::from_min_size(pos, Vec2::splat(edge))
    }
    fn height(&self, count: usize) -> f32 {
        (count.div_ceil(self.columns) as f32 * self.edge - self.gap).max(0.)
    }
    fn highlight(&self, mut tile: Rect, scale: f32) -> Rect {
        // Push both strokes past the clip on flush sides only. Compare in
        // physical pixels so fractional pitches do not leave a stray line.
        if self.gap > 0. {
            for axis in 0..2 {
                if (tile.min[axis] * scale).round() <= (self.window.min[axis] * scale).round() {
                    tile.min[axis] -= 4.;
                }
                if (tile.max[axis] * scale).round() >= (self.window.max[axis] * scale).round() {
                    tile.max[axis] += 4.;
                }
            }
        }
        tile
    }

    fn tile(&self, n: usize, offset: f32) -> Rect {
        let cell = self.cell(n, offset);
        Rect::from_min_size(cell.min, Vec2::splat(self.edge - self.gap)).shrink(self.inset)
    }
}

impl Tiles {
    fn drag_preview(
        &self,
        session: &Session,
        index: usize,
        path: &std::path::Path,
    ) -> Option<&Preview> {
        let Tile::Image(tile) = self.loaded.get(&session.occurrence(index))? else {
            return None;
        };
        (self.order == Some(session.order_id) && session.image(index) == path).then_some(tile)
    }

    fn paint(
        &self,
        painter: &egui::Painter,
        visuals: &egui::Visuals,
        rect: Rect,
        (occurrence, video): (Occurrence, bool),
        highlight: Option<Rect>,
        settle: f64,
    ) {
        match self.loaded.get(&occurrence) {
            Some(Tile::Image(preview)) => {
                let (texture, uv) = self
                    .previews
                    .texture(occurrence, preview.texture.id())
                    .map_or_else(
                        || (preview.texture.id(), preview.crop()),
                        |id| (id, Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.))),
                    );
                painter.image(texture, rect, uv, Color32::WHITE);
                if video {
                    crate::appearance::ThumbnailMark::Video.paint(painter, rect);
                } else if preview.animation.is_some() {
                    crate::appearance::ThumbnailMark::Animation.paint(painter, rect);
                }
            }
            Some(Tile::Failed) => {
                painter.rect_filled(rect, 0., visuals.panel_fill);
                let painter = painter.with_clip_rect(rect);
                let r = Rect::from_center_size(rect.center(), Vec2::splat(18.));
                painter.line_segment(
                    [r.left_top(), r.right_bottom()],
                    (2., visuals.weak_text_color()),
                );
                painter.line_segment(
                    [r.left_bottom(), r.right_top()],
                    (2., visuals.weak_text_color()),
                );
            }
            None | Some(Tile::Retry(_) | Tile::Incomplete(_) | Tile::Unverified(_)) => {
                painter.rect_filled(rect, 0., visuals.widgets.inactive.weak_bg_fill);
                if let Some(job) = self.active.iter().find(|job| {
                    job.occurrence == occurrence && !job.cancelled.load(Ordering::Relaxed)
                }) {
                    crate::placeholder::thumbnail_wait(painter, rect, job.started, settle);
                }
            }
        }
        if let Some(highlight) = highlight {
            // The inner keyline keeps the highlight visible on matching image pixels.
            let ink = if visuals.dark_mode {
                Color32::LIGHT_GRAY
            } else {
                Color32::BLACK
            };
            for (width, color) in [(3.0_f32, visuals.extreme_bg_color), (2., ink)] {
                painter.rect_stroke(
                    highlight,
                    0.,
                    (width.min(rect.width() * 0.5), color),
                    egui::StrokeKind::Inside,
                );
            }
        }
    }
}

pub(crate) fn center_crop(size: Vec2) -> Rect {
    let edge = size.min_elem();
    Rect::from_center_size(egui::pos2(0.5, 0.5), Vec2::splat(edge) / size)
}

struct Preview {
    // Share egui's upload buffer within the existing CPU + texture reservation.
    pixels: Arc<egui::ColorImage>,
    texture: egui::TextureHandle,
    hold: Reservation,
    original: Option<Vec2>,
    version: Option<crate::loading::SourceVersion>,
    animation: Option<crate::animation::Format>,
}

impl Preview {
    fn crop(&self) -> Rect {
        center_crop(self.original.unwrap_or(Vec2::splat(1.)))
    }
}

struct Thumbnail {
    image: egui::ColorImage,
    hold: Reservation,
    original: Option<Vec2>,
    version: Option<crate::loading::SourceVersion>,
    animation: Option<crate::animation::Format>,
}

struct Warm {
    occurrence: Occurrence,
    edge: u32,
    image: Preview,
}

enum Tile {
    Image(Preview),
    // Restored pixels stay unavailable to paint, drag, copy and image view
    // until the regular visible worker checks the source version.
    Unverified(Preview),
    Failed,
    Incomplete(Instant),
    Retry(Option<u64>),
}

const MAX_THUMBNAIL_JOBS: usize = 4;
const MAX_OFFSCREEN_TILES: usize = 256;

enum Delivery {
    Unchanged,
    Decoded(Result<Thumbnail, crate::loading::LoadError>),
}

struct Active {
    started: f64,
    path: std::path::PathBuf,
    retry_at: Option<u64>,
    occurrence: Occurrence,
    cancelled: Arc<AtomicBool>,
    result: mpsc::Receiver<Delivery>,
}

impl Drop for Active {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

struct Tiles {
    previews: animated_previews::Previews,
    filmstrips: filmstrip::Filmstrips,
    budget: Budget,
    edge: u32,
    order: Option<u64>,
    covers: Vec<Occurrence>,
    visible: Range<usize>,
    releases: u64,
    draining: bool,
    active: Vec<Active>,
    writes: VecDeque<(Occurrence, Instant, u8)>,
    loaded: HashMap<Occurrence, Tile>,
    retired: Vec<(u64, Reservation)>,
}

impl Tiles {
    // A folder page can have three non-adjacent covers per visible cell.
    fn set_covers(&mut self, covers: Vec<Occurrence>) {
        if self.covers != covers {
            self.visible = 0..0;
            self.covers = covers;
        }
    }

    fn page_index(&self, session: &Session, n: usize) -> usize {
        if self.covers.is_empty() {
            session.matches().session_index(n)
        } else {
            session.position_of(self.covers[n]).unwrap()
        }
    }

    fn page_position(&self, session: &Session, occurrence: Occurrence) -> Option<usize> {
        if self.covers.is_empty() {
            session.match_position_of(occurrence)
        } else {
            self.covers.iter().position(|&id| id == occurrence)
        }
    }

    // Transfer only the visible page. The incoming page comes out before
    // trimming, so switching between two pages only needs room for one.
    fn park(&mut self, session: &Session) {
        let entries =
            self.visible
                .clone()
                .take_while(|&n| n < session.matches().len())
                .filter_map(|n| {
                    let occurrence =
                        self.covers.get(n).copied().unwrap_or_else(|| {
                            session.occurrence(session.matches().session_index(n))
                        });
                    let (Tile::Image(image) | Tile::Unverified(image)) =
                        self.loaded.remove(&occurrence)?
                    else {
                        return None;
                    };
                    Some(Warm {
                        occurrence,
                        edge: self.edge,
                        image,
                    })
                });
        self.filmstrips.warm().splice(0..0, entries);
    }

    fn restore(&mut self, session: &Session) {
        for entry in self
            .filmstrips
            .warm()
            .extract_if(.., |w| w.occurrence.0 == session.session_id)
        {
            self.edge = entry.edge;
            self.order = Some(session.order_id);
            self.loaded
                .insert(entry.occurrence, Tile::Unverified(entry.image));
        }
    }

    fn allowance(&self) -> u64 {
        (self.budget.limit() / 8).min(64 << 20)
    }

    fn trim_warm(&mut self, ctx: &egui::Context, mut allowance: u64, mut slots: usize) {
        for entry in self.filmstrips.warm().extract_if(.., |w| {
            let bytes = w.image.hold.bytes();
            if slots == 0 || bytes > allowance {
                return true;
            }
            slots -= 1;
            allowance -= bytes;
            false
        }) {
            self.retired
                .push((ctx.cumulative_frame_nr(), entry.image.hold));
            ctx.request_repaint();
        }
    }

    fn retiring(&self) -> usize {
        self.retired.len() + self.filmstrips.retired.len()
    }

    fn keep(&mut self, ctx: &egui::Context, session: Option<&Session>, visible: Range<usize>) {
        if session.is_some() && !visible.is_empty() && self.visible == visible {
            return;
        }
        for job in &self.active {
            if !session
                .and_then(|s| self.page_position(s, job.occurrence))
                .is_some_and(|i| visible.contains(&i))
            {
                job.cancelled.store(true, Ordering::Relaxed);
            }
        }
        self.stop_previews(ctx);
        self.visible = visible;
        // Never start offscreen work. Keep nearby results from previous pages
        // within one eighth of the shared budget, capped at 64 MiB per window.
        let allowance = if self.visible.is_empty() {
            0
        } else {
            self.allowance()
        };
        self.trim(ctx, session, allowance);
    }

    fn trim(&mut self, ctx: &egui::Context, session: Option<&Session>, mut allowance: u64) {
        let middle = self.visible.start + self.visible.len() / 2;
        let mut hidden: Vec<_> = self
            .loaded
            .iter()
            .filter_map(|(&occurrence, tile)| {
                let position = session
                    .and_then(|s| self.page_position(s, occurrence))
                    .unwrap_or(usize::MAX);
                // A version check or replacement decode may be blocked. Its
                // old texture is expendable even if the cell is visible.
                (!self.visible.contains(&position)
                    || (allowance == 0 && matches!(tile, Tile::Unverified(_))))
                .then_some((position.abs_diff(middle), occurrence))
            })
            .collect();
        hidden.sort_unstable();
        let mut slots = MAX_OFFSCREEN_TILES;
        for (_, index) in hidden {
            if let Tile::Image(preview) = &self.loaded[&index]
                && slots > 0
                && preview.hold.bytes() <= allowance
            {
                allowance -= preview.hold.bytes();
                slots -= 1;
                continue;
            }
            // Texture frees take effect after painting this frame.
            if let Some(Tile::Image(preview) | Tile::Unverified(preview)) =
                self.loaded.remove(&index)
            {
                self.retired.push((ctx.cumulative_frame_nr(), preview.hold));
                ctx.request_repaint();
            }
        }
        // Nearby cells in the active gallery take precedence over inactive tabs.
        if session.is_some() {
            self.trim_warm(ctx, allowance, slots);
        }
    }

    fn poll(&mut self, ctx: &egui::Context, session: Option<&Session>) {
        self.active.retain(|job| {
            let delivery = match job.result.try_recv() {
                Ok(result) => Some(result),
                Err(mpsc::TryRecvError::Disconnected) => None,
                Err(mpsc::TryRecvError::Empty) => return true,
            };
            // Without a visible collection we only drain obsolete workers.
            if let Some(session) = session.filter(|s| s.session_id == job.occurrence.0)
                && !job.cancelled.load(Ordering::Relaxed)
            {
                let result = match delivery {
                    Some(Delivery::Unchanged) => {
                        if let Some(Tile::Unverified(image)) = self.loaded.remove(&job.occurrence) {
                            self.loaded.insert(job.occurrence, Tile::Image(image));
                        }
                        return false;
                    }
                    Some(Delivery::Decoded(result)) => Some(result),
                    None => None,
                };
                let version = result
                    .as_ref()
                    .and_then(|r| r.as_ref().ok())
                    .and_then(|tile| tile.version);
                self.filmstrips.check(ctx, session, &job.path, version);
                let tile = match result {
                    Some(Ok(tile)) => {
                        self.filmstrips
                            .capture(ctx, &self.budget, job.occurrence, &tile);
                        let pixels = Arc::new(tile.image);
                        Tile::Image(Preview {
                            original: tile.original,
                            texture: ctx.load_texture(
                                "gallery",
                                pixels.clone(),
                                egui::TextureOptions::LINEAR,
                            ),
                            pixels,
                            hold: tile.hold,
                            version: tile.version,
                            animation: tile.animation,
                        })
                    }
                    Some(Err(error)) if error.budget_shortfall.is_some() => {
                        Tile::Retry(job.retry_at)
                    }
                    Some(Err(error)) if !error.hard_limit => {
                        if let Some((_, start, attempts)) = self
                            .writes
                            .iter_mut()
                            .rev()
                            .find(|(id, _, _)| *id == job.occurrence)
                            && *attempts < 4
                            && start.elapsed() < Duration::from_secs(4)
                        {
                            let delay = Duration::from_millis(200 << *attempts);
                            *attempts += 1;
                            ctx.request_repaint_after(delay);
                            Tile::Incomplete(Instant::now() + delay)
                        } else {
                            Tile::Failed
                        }
                    }
                    _ => Tile::Failed,
                };
                // Failed retries cannot wake one another in a busy loop.
                if !matches!(tile, Tile::Retry(Some(_))) {
                    self.releases += 1;
                }
                if let Some(Tile::Unverified(image)) = self.loaded.insert(job.occurrence, tile) {
                    self.retired.push((ctx.cumulative_frame_nr(), image.hold));
                    ctx.request_repaint();
                }
            } else {
                self.releases += 1;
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
        scrubbing: bool,
    ) {
        let max_side = ctx.input(|i| i.max_texture_side);
        let edge = edge.min(max_side as u32);
        if edge != self.edge || self.order != Some(session.order_id) {
            self.order = Some(session.order_id);
            self.keep(ctx, None, 0..0);
            self.edge = edge;
        }
        self.keep(ctx, Some(session), visible.clone());
        self.poll(ctx, Some(session));
        if self.draining && !draining {
            self.releases += 1;
        }
        self.draining = draining;
        if scrubbing {
            return;
        }
        // A blocked read may hold a slot without holding any image memory.
        // Evict hidden textures immediately and retry once after retirement.
        if visible.clone().any(|i| {
            matches!(
                self.loaded
                    .get(&session.occurrence(self.page_index(session, i))),
                Some(Tile::Retry(_))
            )
        }) {
            self.filmstrips.evict(ctx, &self.budget);
            self.trim(ctx, Some(session), 0);
        }
        if self.active.len() >= MAX_THUMBNAIL_JOBS || self.retiring() > 0 {
            return;
        }
        let mut started_retry = false;
        for index in visible {
            let index = self.page_index(session, index);
            // The previous read may still be blocked even after cancellation,
            // resize or session replacement. Keep every occurrence in the grid.
            if self
                .active
                .iter()
                .any(|job| job.path == session.image(index))
            {
                continue;
            }
            let retry = match self.loaded.get(&session.occurrence(index)) {
                None | Some(Tile::Unverified(_)) => false,
                Some(Tile::Incomplete(due)) => {
                    let wait = due.saturating_duration_since(Instant::now());
                    if !wait.is_zero() {
                        ctx.request_repaint_after(wait);
                        continue;
                    }
                    false
                }
                Some(Tile::Retry(at)) if !started_retry && *at != Some(self.releases) => true,
                _ => continue,
            };
            // Leave slots for images while video decoders start.
            if crate::video::format(session.image(index)).is_some()
                && self
                    .active
                    .iter()
                    .filter(|job| crate::video::format(&job.path).is_some())
                    .count()
                    >= 2
            {
                continue;
            }
            self.stop_previews(ctx);
            self.start(ctx, session, index, max_side, retry);
            started_retry |= retry;
            if self.active.len() >= MAX_THUMBNAIL_JOBS {
                break;
            }
        }
        // Permanent budget pressure must stay navigable and idle.
        if self.active.is_empty() && !draining && !self.previews.busy() {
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
        let version = match self.loaded.get(&session.occurrence(index)) {
            Some(Tile::Unverified(image)) => image.version,
            _ => None,
        };
        let path = session.image(index).to_owned();
        let wake = Repaint::current(ctx);
        let budget = self.budget.clone();
        let (send, result) = mpsc::channel();
        let cancelled = Arc::new(AtomicBool::new(false));
        self.active.push(Active {
            started: ctx.input(|i| i.time),
            path: path.clone(),
            retry_at: retry.then_some(self.releases),
            occurrence: session.occurrence(index),
            cancelled: cancelled.clone(),
            result,
        });
        std::thread::spawn(move || {
            if version.is_some() && version == crate::loading::SourceVersion::read(&path) {
                let _ = send.send(Delivery::Unchanged);
                wake.request();
                return;
            }
            let tile =
                std::panic::catch_unwind(|| thumbnail(&path, edge, max_side, &budget, &cancelled))
                    .unwrap_or_else(|_| {
                        Err(crate::loading::LoadError::new(
                            &path,
                            "Could not decode thumbnail",
                        ))
                    });
            #[cfg(test)]
            if tile.is_ok() {
                crate::gallery_tests::performance::TILE.get_or_init(std::time::Instant::now);
            }
            let _ = send.send(Delivery::Decoded(tile));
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
) -> Result<Thumbnail, crate::loading::LoadError> {
    let (source, mut hold, metadata) =
        crate::loading::load_thumbnail(path, edge, max_side, budget, cancelled)?;
    let (w, h) = source.dimensions();
    let short = w.min(h);
    let edge = edge.min(short);
    let scale = |n| (u64::from(n) * u64::from(edge)).div_ceil(u64::from(short)) as u32;
    let (width, height) = (scale(w), scale(h));
    let bytes = 8 * u64::from(width) * u64::from(height);
    let source_bytes = source.as_raw().len() as u64;
    let [ow, oh] = metadata.reduced_from.unwrap_or([w, h]);
    // Prefer a sharp square to an oversized or unaffordable panorama.
    let (pixels, original) = if width.max(height) <= (edge * 4).min(max_side as u32)
        && hold.try_resize(source_bytes + bytes).is_ok()
    {
        (
            image::imageops::thumbnail(&source, width, height),
            Some(egui::vec2(ow as f32, oh as f32)),
        )
    } else {
        hold.try_resize(source_bytes + 8 * u64::from(edge).pow(2))
            .map_err(|shortfall| crate::loading::LoadError::budget(path, shortfall))?;
        let crop =
            image::imageops::crop_imm(&source, (w - short) / 2, (h - short) / 2, short, short);
        (image::imageops::thumbnail(&*crop, edge, edge), None)
    };
    let bytes = pixels.as_raw().len() as u64 * 2;
    let image = egui::ColorImage::from_rgba_unmultiplied(
        [pixels.width() as usize, pixels.height() as usize],
        &pixels,
    );
    drop(pixels);
    drop(source);
    hold.resize(bytes);
    Ok(Thumbnail {
        image,
        hold,
        original,
        version: metadata.version,
        animation: metadata.animation.map(|animation| animation.format),
    })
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
        let Thumbnail {
            image: pixels,
            hold,
            original,
            ..
        } = thumbnail(&path, 4, 4096, &budget, &Default::default()).unwrap();
        assert_eq!(pixels.resolution(), [w as usize, h as usize]);
        assert_eq!(pixels.pixels()[0], Color32::BLUE);
        let crop = center_crop(original.unwrap());
        assert!((crop.size() * pixels.source_size() - Vec2::splat(4.)).length() < 0.001);
        assert_eq!(crop.center(), egui::pos2(0.5, 0.5));
        assert!(budget.reserve(8 << 20).is_none());
        drop((pixels, hold));
        assert!(budget.reserve(8 << 20).is_some());
        assert!(thumbnail(&path, 4, 4096, &budget, &true.into()).is_err());
    }
}

#[test]
fn panorama_keeps_full_cell_detail_without_a_large_preview() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("panorama.bmp");
    let budget = Budget::new(1 << 20);
    for (w, h) in [(4096, 8), (8, 4096)] {
        image::RgbaImage::from_fn(w, h, |x, y| {
            if x.max(y) == 2048 {
                image::Rgba([255, 0, 0, 255])
            } else {
                image::Rgba([0, 0, 255, 255])
            }
        })
        .save(&path)
        .unwrap();
        let Thumbnail {
            image,
            hold,
            original,
            ..
        } = thumbnail(&path, 8, 4096, &budget, &Default::default()).unwrap();
        assert!(original.is_none());
        assert_eq!(image.resolution(), [8, 8]);
        assert_eq!(image[(4, 4)], Color32::RED);
        assert_eq!(hold.bytes(), 512);
    }
}

#[test]
fn gallery_wave_only_marks_active_visible_work_and_stops_repainting() {
    use crate::{Depth, OpenPaths, test_ui::TestContext};
    let ctx = egui::Context::default();
    let mut gallery = Gallery::new(None, Budget::new(1 << 20));
    gallery.visible = true;
    // Repeated occurrences must wait for the same path's active read.
    let path = std::path::PathBuf::from("pending.png");
    let mut session = OpenPaths::new(path.clone(), vec![path.clone(); 2], Depth::Shallow)
        .open(&Default::default())
        .unwrap();
    let (_send, result) = mpsc::channel();
    gallery.tiles.order = Some(session.order_id);
    gallery.tiles.edge = 256;
    gallery.tiles.active.push(Active {
        started: 0.,
        path,
        occurrence: session.current_occurrence(),
        retry_at: None,
        result,
        cancelled: Default::default(),
    });
    let mut draw = |time, events| {
        ctx.test_pass(
            egui::RawInput {
                time: Some(time),
                events,
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(512., 256.),
                )),
                ..Default::default()
            },
            |ctx| gallery.draw(ctx, false, &mut session, false, false, false),
        )
    };
    let dots = |out: &egui::FullOutput| {
        out.shapes
            .iter()
            .filter_map(|s| match &s.shape {
                // The folder mode button has an outline. Loading dots are solid.
                egui::Shape::Circle(c) if c.stroke.is_empty() => Some(c.center),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let mut frame = |time| draw(time, Vec::new());
    let first = frame(0.);
    assert_eq!(
        first
            .shapes
            .iter()
            .filter(
                |s| matches!(&s.shape, egui::Shape::Rect(r) if r.fill == ctx.global_style().visuals.widgets.inactive.weak_bg_fill)
            )
            .count(),
        2
    );
    // Drain egui’s startup repaints before checking the scheduled wake.
    let _ = frame(0.050);
    let pending = frame(0.150);
    let delay = pending.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
    assert!(!delay.is_zero() && delay <= Duration::from_millis(200));
    assert!(dots(&frame(0.349)).is_empty());
    let resting = vec![
        egui::pos2(115., 127.),
        egui::pos2(127., 127.),
        egui::pos2(139., 127.),
    ];
    assert_eq!(dots(&frame(0.350)), resting);
    let rising = frame(0.602);
    assert_eq!(
        rising.viewport_output[&egui::ViewportId::ROOT].repaint_delay,
        Duration::ZERO
    );
    let wave = dots(&rising);
    assert_eq!(wave[0].y, 121.);
    assert!(wave[0].y < wave[1].y && wave[1].y < wave[2].y);
    ctx.global_style_mut(|style| style.animation_time = 0.);
    assert!(dots(&frame(0.7)).is_empty());
    ctx.global_style_mut(|style| style.animation_time = 0.1);
    // Scroll down and back while the first row is still visible. The second
    // wheel event should extend the pause, without resetting the job clock.
    let wheel = |y| {
        vec![Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0., y),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: Default::default(),
        }]
    };
    assert!(dots(&draw(1.370, wheel(-32.))).is_empty());
    assert!(dots(&draw(1.402, wheel(32.))).is_empty());
    let mut frame = |time| draw(time, Vec::new());
    assert!(dots(&frame(1.501)).is_empty());
    assert_eq!(dots(&frame(1.502)), wave);
    assert_eq!(dots(&frame(2.402)), resting);
    let idle = frame(4.5);
    assert_eq!(
        idle.viewport_output[&egui::ViewportId::ROOT].repaint_delay,
        Duration::MAX
    );
    gallery.cancel_pending(&ctx);
    let cancelled = ctx.test_pass(Default::default(), |ctx| {
        gallery.draw(ctx, false, &mut session, false, false, false)
    });
    assert!(dots(&cancelled).is_empty());
}
