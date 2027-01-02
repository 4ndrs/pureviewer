//! Speculative animation work lives only on the active page. A new still texture
//! invalidates the corresponding animation even for a repeated path.
use super::*;
use crate::{
    animation::{
        Failure, Format,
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
    result: mpsc::Receiver<Result<Clip, Failure>>,
    parallel: bool,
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
    jobs: Vec<Job>,
    retry: HashSet<Target>,
    due: Option<Instant>,
}

impl Previews {
    pub(super) fn busy(&self) -> bool {
        !self.jobs.is_empty()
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
        (path, version, format): (&std::path::Path, SourceVersion, Format),
        tiles_budget: &Budget,
        edge: u32,
        limited: bool,
    ) {
        let wake = Repaint::current(ctx);
        let budget = tiles_budget.clone();
        let (send, result) = mpsc::channel();
        let cancelled = Arc::new(AtomicBool::new(false));
        self.jobs.push(Job {
            key,
            cancelled: cancelled.clone(),
            result,
            parallel: false,
        });
        let path = path.to_owned();
        if std::thread::Builder::new()
            .spawn(move || {
                let clip = std::panic::catch_unwind(|| {
                    if cancelled.load(Ordering::Relaxed)
                        || SourceVersion::read(&path) != Some(version)
                    {
                        return Err(Failure::Invalid);
                    }
                    let clip = Clip::decode(&path, format, &budget, &cancelled, edge, limited)?;
                    (!cancelled.load(Ordering::Relaxed)
                        && SourceVersion::read(&path) == Some(version))
                    .then_some(clip)
                    .ok_or(Failure::Invalid)
                })
                .unwrap_or(Err(Failure::Invalid));
                let _ = send.send(clip);
                wake.request();
            })
            .is_err()
        {
            // Poll the disconnected receiver and keep the ordinary thumbnail.
            ctx.request_repaint();
        }
    }
}

impl Tiles {
    fn keep_previews(&mut self, ctx: &egui::Context, wanted: &HashSet<Target>) {
        for (_, playing) in self
            .previews
            .ready
            .extract_if(|key, _| !wanted.contains(key))
        {
            if let Some(p) = playing {
                self.retired.push((ctx.cumulative_frame_nr(), p.clip.hold));
                ctx.request_repaint();
            }
        }
        if self.previews.ready.is_empty() {
            self.previews.due = None;
        }
        self.previews.retry.retain(|key| wanted.contains(key));
        // A cancelled read still occupies its slot until the worker returns.
        self.previews.jobs.retain(|job| {
            if !wanted.contains(&job.key) {
                job.cancelled.store(true, Ordering::Relaxed);
            }
            let result = match job.result.try_recv() {
                Err(mpsc::TryRecvError::Empty) => return true,
                other => other.unwrap_or(Err(Failure::Invalid)),
            };
            // Recount next frame. A skipped animation leaves room for another tile.
            ctx.request_repaint();
            if job.cancelled.load(Ordering::Relaxed) {
                // Ordinary thumbnails may be waiting on this job's workspace.
                self.releases += 1;
                return false;
            }
            // Another worker's canvas may have occupied the remaining space.
            // Retry once in isolation. File limits and invalid data stay final.
            if job.parallel && matches!(result, Err(Failure::Busy(_))) {
                self.previews.retry.insert(job.key);
                return false;
            }
            self.previews.retry.remove(&job.key);
            let playing = result.ok().map(|clip| Playing {
                texture: ctx.load_texture(
                    "Animated thumbnail",
                    clip.image(0),
                    egui::TextureOptions::LINEAR,
                ),
                clip,
                started: Instant::now(),
                frame: 0,
            });
            self.previews.ready.insert(job.key, playing);
            false
        });
    }

    pub(super) fn stop_previews(&mut self, ctx: &egui::Context) {
        if self.previews.busy()
            || !self.previews.ready.is_empty()
            || !self.previews.retry.is_empty()
        {
            self.keep_previews(ctx, &HashSet::new());
        }
    }
}

impl Gallery {
    #[cfg(test)]
    pub(crate) fn preview_jobs(&self) -> usize {
        self.tiles.previews.jobs.len()
    }

    // Replace a worker result before the next poll, regardless of thread timing.
    #[cfg(test)]
    pub(crate) fn fail_preview_for_memory(&mut self, slot: usize) -> Occurrence {
        let job = &mut self.tiles.previews.jobs[slot];
        let (send, result) = mpsc::channel();
        job.result = result;
        assert!(send.send(Err(Failure::Busy(1))).is_ok());
        job.key.0
    }

    pub fn set_preview_limits(&mut self, ctx: &egui::Context, limited: bool, workers: u32) {
        if self.limit_large_gifs != limited || self.gif_workers != workers {
            // Retry skipped files and discard clips decoded under the old policy.
            self.tiles.stop_previews(ctx);
            self.limit_large_gifs = limited;
            self.gif_workers = workers;
            ctx.request_repaint();
        }
    }

    pub(super) fn update_previews(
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
            self.tiles.stop_previews(ctx);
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
            self.tiles.stop_previews(ctx);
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
        let workers = if self.gif_thumbnails == GifThumbnails::Visible {
            self.gif_workers as usize
        } else {
            1
        };
        let mut next = Vec::new();
        let mut retry = None;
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
            let (Some(format), Some(version)) = (still.animation, still.version) else {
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
            match self.tiles.previews.ready.get(&key) {
                Some(None) => continue,
                None if self.tiles.previews.retry.contains(&key) => {
                    retry.get_or_insert((key, index, version, format));
                }
                None if next.len() < workers
                    && !self.tiles.previews.jobs.iter().any(|job| job.key == key) =>
                {
                    next.push((key, index, version, format));
                }
                _ => {}
            }
            count += 1;
            if Some(count) == self.gif_preview_limit.count() {
                break;
            }
        }
        let releases = self.tiles.releases;
        self.tiles.keep_previews(ctx, &wanted);
        if self.tiles.releases != releases {
            // A cancellation just freed memory after the ordinary jobs
            // were scheduled. Give their retries the next paint first.
            return;
        }
        self.tiles.previews.tick(ctx);
        if self.tiles.retiring() > 0 {
            return;
        }
        let previews = &mut self.tiles.previews;
        let slots = if previews.retry.is_empty() {
            workers.saturating_sub(previews.jobs.len())
        } else {
            // Wait for the parallel batch to drain. Newly failed jobs enter
            // the visible candidate list on the repaint requested above.
            if previews.busy() {
                return;
            }
            next.clear();
            next.extend(retry.filter(|(key, ..)| previews.retry.contains(key)));
            1
        };
        for (key, index, version, format) in next.into_iter().take(slots) {
            previews.start(
                ctx,
                key,
                (session.image(index), version, format),
                &self.tiles.budget,
                self.tiles.edge,
                self.limit_large_gifs,
            );
        }
        if previews.jobs.len() > 1 {
            for job in &mut previews.jobs {
                job.parallel = true;
            }
        }
    }
}

#[test]
fn gif_thumbnail_later_results_can_finish_while_an_earlier_read_is_blocked() {
    let ctx = egui::Context::default();
    let mut tiles = Gallery::new(None, Budget::new(1 << 20)).tiles;
    let mut launch = |index| {
        let (send, result) = mpsc::channel();
        let key = ((1, index), egui::TextureId::Managed(index as u64));
        tiles.previews.jobs.push(Job {
            key,
            cancelled: Arc::new(AtomicBool::new(false)),
            result,
            parallel: true,
        });
        (key, send)
    };
    let (first, slow) = launch(1);
    let (second, fast) = launch(2);
    let wanted = HashSet::from([first, second]);

    // The later skip should leave room for another preview immediately.
    assert!(fast.send(Err(Failure::Large)).is_ok());
    tiles.keep_previews(&ctx, &wanted);
    assert!(tiles.previews.ready.contains_key(&second));
    assert!(tiles.previews.retry.is_empty());
    assert_eq!(tiles.previews.jobs.len(), 1);

    // Cancelled reads still occupy a slot until they return. A late
    // memory failure must not enqueue another read after refocusing.
    tiles.stop_previews(&ctx);
    assert!(tiles.previews.busy());
    assert!(slow.send(Err(Failure::Busy(1))).is_ok());
    tiles.keep_previews(&ctx, &wanted);
    assert!(!tiles.previews.busy());
    assert!(tiles.previews.retry.is_empty());
    assert!(tiles.previews.ready.is_empty());
}
