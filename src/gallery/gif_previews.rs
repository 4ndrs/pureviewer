//! Speculative GIF work lives only on the active page. A new still texture
//! invalidates the corresponding animation even for a repeated path.
use super::*;
use crate::{
    animation::{
        Format,
        thumbnail::{Clip, TICK},
    },
    loading::SourceVersion,
};
use std::collections::HashSet;

type Target = (Occurrence, egui::TextureId);

struct Playing {
    clip: Clip,
    texture: egui::TextureHandle,
    started: Instant,
    frame: usize,
}

struct Job {
    key: Target,
    cancelled: Arc<AtomicBool>,
    result: mpsc::Receiver<Option<Clip>>,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

#[derive(Default)]
pub(super) struct Previews {
    // Remember failures while visible without charging them against the count.
    ready: HashMap<Target, Option<Playing>>,
    job: Option<Job>,
    due: Option<Instant>,
}

impl Previews {
    pub(super) fn busy(&self) -> bool {
        self.job.is_some()
    }

    pub(super) fn texture(
        &self,
        id: Occurrence,
        still: egui::TextureId,
    ) -> Option<egui::TextureId> {
        if self.ready.is_empty() {
            return None;
        }
        Some(self.ready.get(&(id, still))?.as_ref()?.texture.id())
    }

    fn tick(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        if let Some(due) = self.due
            && now < due
        {
            ctx.request_repaint_after(due - now);
            return;
        }
        let mut running = false;
        for p in self.ready.values_mut().flatten() {
            let (index, more) = p.clip.frame_at(now.duration_since(p.started));
            running |= more;
            if p.frame != index {
                p.texture
                    .set(p.clip.image(index), egui::TextureOptions::LINEAR);
                p.frame = index;
            }
        }
        self.due = running.then_some(now + TICK);
        if running {
            ctx.request_repaint_after(TICK);
        }
    }

    fn start(
        &mut self,
        ctx: &egui::Context,
        key: Target,
        (path, version): (&std::path::Path, SourceVersion),
        tiles_budget: &Budget,
        edge: u32,
        limited: bool,
    ) {
        let wake = Repaint::current(ctx);
        let budget = tiles_budget.clone();
        let (send, result) = mpsc::channel();
        let cancelled = Arc::new(AtomicBool::new(false));
        self.job = Some(Job {
            key,
            cancelled: cancelled.clone(),
            result,
        });
        let path = path.to_owned();
        std::thread::spawn(move || {
            let clip = std::panic::catch_unwind(|| {
                if cancelled.load(Ordering::Relaxed) || SourceVersion::read(&path) != Some(version)
                {
                    return None;
                }
                let clip = Clip::decode(&path, &budget, &cancelled, edge, limited)?;
                (!cancelled.load(Ordering::Relaxed) && SourceVersion::read(&path) == Some(version))
                    .then_some(clip)
            })
            .ok()
            .flatten();
            let _ = send.send(clip);
            wake.request();
        });
    }
}

impl Tiles {
    fn keep_gifs(&mut self, ctx: &egui::Context, wanted: &HashSet<Target>) {
        if let Some(job) = &self.gifs.job
            && !wanted.contains(&job.key)
        {
            job.cancelled.store(true, Ordering::Relaxed);
        }
        for (_, playing) in self.gifs.ready.extract_if(|key, _| !wanted.contains(key)) {
            if let Some(p) = playing {
                self.retired.push((ctx.cumulative_frame_nr(), p.clip.hold));
                ctx.request_repaint();
            }
        }
        if self.gifs.ready.is_empty() {
            self.gifs.due = None;
        }
        let Some(job) = &self.gifs.job else { return };
        let result = match job.result.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return,
            other => other.ok().flatten(),
        };
        let job = self.gifs.job.take().unwrap();
        if job.cancelled.load(Ordering::Relaxed) {
            // An ordinary thumbnail may have used its retry while the
            // compositor still held its workspace. Wake that retry once.
            self.releases += 1;
            ctx.request_repaint();
            return;
        }
        let playing = result.map(|clip| Playing {
            texture: ctx.load_texture("GIF thumbnail", clip.image(0), egui::TextureOptions::LINEAR),
            clip,
            started: Instant::now(),
            frame: 0,
        });
        self.gifs.ready.insert(job.key, playing);
    }

    pub(super) fn stop_gifs(&mut self, ctx: &egui::Context) {
        if self.gifs.busy() || !self.gifs.ready.is_empty() {
            self.keep_gifs(ctx, &HashSet::new());
        }
    }
}

impl Gallery {
    pub fn set_gif_limits(&mut self, ctx: &egui::Context, limited: bool) {
        if self.limit_gif_previews != limited {
            // Retry skipped files and discard clips decoded under the old policy.
            self.tiles.stop_gifs(ctx);
            self.limit_gif_previews = limited;
            ctx.request_repaint();
        }
    }

    pub(super) fn update_gifs(
        &mut self,
        ctx: &egui::Context,
        session: &Session,
        grid: &Grid,
        bar: &Scrollbar,
        blocked: bool,
    ) {
        if self.gif_thumbnails == GifThumbnails::Still
            || blocked
            || self.all_cells_held
            || self.tiles.draining
            || !self.tiles.active.is_empty()
            || egui::Popup::is_any_open(ctx)
        {
            self.tiles.stop_gifs(ctx);
            return;
        }
        let (now, pointer, active) = ctx.input(|i| {
            (
                i.time,
                i.pointer.hover_pos(),
                i.focused
                    && i.viewport().focused != Some(false)
                    && i.viewport().visible() != Some(false),
            )
        });
        let wait = self.scrollbar.defer_until - now;
        if !active || wait > 0. {
            if active {
                ctx.request_repaint_after(Duration::from_secs_f64(wait));
            }
            self.tiles.stop_gifs(ctx);
            return;
        }
        let search = self.search_bounds();
        let pill = self
            .search
            .as_ref()
            .or(self.closing_search.as_deref())
            .map_or(Rect::NOTHING, |bar| bar.pill.rect);
        let pointer = pointer.filter(|&pos| {
            self.gif_thumbnails == GifThumbnails::Hover
                && grid.window.contains(pos)
                && !bar.contains(pos)
                && !folders::button(grid.window).contains(pos)
                && !search.contains(pos)
                && !pill.contains(pos)
                && !self.frame(ctx).is_some_and(|frame| {
                    frame
                        .overlapping_controls(Rect::from_center_size(pos, Vec2::splat(1.)))
                        .is_some()
                })
                && ctx
                    .layer_id_at(pos)
                    .is_none_or(|id| id.order == egui::Order::Background)
        });
        let hits = session.matches();
        let mut wanted = HashSet::new();
        let mut next = None;
        let mut count = 0;
        let (visible, offset, selected) = if self.folders.active {
            let (visible, offset) = self.folders.visible(grid);
            (visible, offset, self.folders.selected_file())
        } else {
            (
                self.tiles.visible.clone(),
                self.offset,
                Some(session.index()),
            )
        };
        for n in visible {
            let index = if self.folders.active {
                let Some(index) = self.folders.file(n) else {
                    continue;
                };
                index
            } else {
                hits.session_index(n)
            };
            let occurrence = session.occurrence(index);
            let Some(Tile::Image(still)) = self.tiles.loaded.get(&occurrence) else {
                continue;
            };
            let (Some(Format::Gif), Some(version)) = (still.animation, still.version) else {
                continue;
            };
            let tile = grid.tile(n, offset);
            let eligible = match self.gif_thumbnails {
                GifThumbnails::Still => false,
                GifThumbnails::Hover => pointer.is_some_and(|pos| tile.contains(pos)),
                GifThumbnails::Selected => selected == Some(index),
                GifThumbnails::Visible => true,
            };
            if !eligible
                || self.held_cells.contains_key(&index)
                || !tile.intersect(grid.window).is_positive()
            {
                continue;
            }
            let key = (occurrence, still.texture.id());
            wanted.insert(key);
            match self.tiles.gifs.ready.get(&key) {
                Some(None) => continue,
                None if next.is_none() => next = Some((key, index, version)),
                _ => {}
            }
            count += 1;
            if Some(count) == self.gif_preview_limit.count() {
                break;
            }
        }
        let releases = self.tiles.releases;
        self.tiles.keep_gifs(ctx, &wanted);
        if self.tiles.releases != releases {
            // A cancellation just freed memory after the ordinary jobs
            // were scheduled. Give their retries the next paint first.
            return;
        }
        self.tiles.gifs.tick(ctx);
        if !self.tiles.gifs.busy()
            && self.tiles.retiring() == 0
            && let Some((key, index, version)) = next
            && !self.tiles.gifs.ready.contains_key(&key)
        {
            self.tiles.gifs.start(
                ctx,
                key,
                (session.image(index), version),
                &self.tiles.budget,
                self.tiles.edge,
                self.limit_gif_previews,
            );
        } else if !self.tiles.gifs.busy() && next.is_some() {
            // The chosen cell just completed. Recount before starting
            // another, since failures leave room for later GIFs.
            ctx.request_repaint();
        }
    }
}
