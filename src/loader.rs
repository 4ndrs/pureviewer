use crate::{
    animation::{self, Playback},
    downscale::{Mipmaps, Sampling},
    file_info::FileInfo,
    loading::{self, ImageMetadata, LoadError},
    memory::{Budget, Reservation},
};
use eframe::egui;
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, TryRecvError},
    },
    time::{Duration, Instant},
};

type Decoded = Result<(egui::ColorImage, Reservation, ImageMetadata), LoadError>;

const DELAY: Duration = Duration::from_millis(150);

#[derive(Clone)]
struct PrefetchTask {
    cancelled: Arc<AtomicBool>,
    headroom: u64,
}

fn start_decode(
    path: PathBuf,
    ctx: egui::Context,
    budget: Budget,
    task: Option<PrefetchTask>,
    cancelled: Arc<AtomicBool>,
) -> Receiver<Decoded> {
    let (tx, rx) = std::sync::mpsc::channel();
    let max_side = ctx.input(|input| input.max_texture_side);
    let repaint = crate::window::Repaint::current(&ctx);
    std::thread::spawn(move || {
        let result = std::panic::catch_unwind(|| {
            let result = match task {
                Some(task) => loading::load_cancelable(
                    &path,
                    max_side,
                    &budget.with_headroom(task.headroom),
                    &task.cancelled,
                ),
                None => loading::load_foreground(&path, max_side, &budget, &cancelled),
            };
            result.and_then(|(pixels, reservation, metadata)| {
                let size = [pixels.width() as usize, pixels.height() as usize];
                let image = if metadata.reduced_from.is_some() {
                    let mut colors = Vec::new();
                    colors
                        .try_reserve_exact(pixels.as_raw().len() / 4)
                        .map_err(|_| LoadError::new(&path, "Could not allocate reduced image"))?;
                    for pixel in pixels.pixels() {
                        let [r, g, b, a] = pixel.0;
                        colors.push(egui::Color32::from_rgba_unmultiplied(r, g, b, a));
                    }
                    egui::ColorImage::new(size, colors)
                } else {
                    egui::ColorImage::from_rgba_unmultiplied(size, &pixels)
                };
                Ok((image, reservation, metadata))
            })
        })
        .unwrap_or_else(|_| Err(LoadError::new(&path, "Could not decode image")));
        #[cfg(test)]
        if result.is_ok() {
            crate::gallery_tests::performance::IMAGE.get_or_init(std::time::Instant::now);
        }
        if tx.send(result).is_ok() {
            repaint.request();
        }
    });
    rx
}

pub enum Content {
    Waiting(Duration),
    Idle,
    Loading(Duration),
    Image(egui::TextureHandle),
    Error(LoadError),
}

struct Pixels {
    metadata: ImageMetadata,
    image: Arc<egui::ColorImage>,
    reservation: Reservation,
    decode_bytes: u64,
}

impl Pixels {
    fn new((image, reservation, metadata): (egui::ColorImage, Reservation, ImageMetadata)) -> Self {
        Self {
            metadata,
            image: Arc::new(image),
            decode_bytes: reservation.bytes(),
            reservation,
        }
    }

    fn keep_in_ram(&mut self) {
        let resized = self
            .reservation
            .resize(self.image.pixels().len() as u64 * 4);
        debug_assert!(resized);
    }
}

struct Displayed {
    mipmaps: Option<Mipmaps>,
    metadata: ImageMetadata,
    dimensions: [usize; 2],
    upload_frame: u64,
    path: PathBuf,
    image: Option<Arc<egui::ColorImage>>,
    reservation: Reservation,
    decode_bytes: u64,
}

struct Job {
    path: PathBuf,
    result: Receiver<Decoded>,
}

impl Job {
    fn poll(&self) -> Option<Decoded> {
        match self.result.try_recv() {
            Ok(result) => Some(result),
            Err(TryRecvError::Disconnected) => {
                Some(Err(LoadError::new(&self.path, "Could not decode image")))
            }
            Err(TryRecvError::Empty) => None,
        }
    }
}

struct ForegroundJob {
    cancelled: Arc<AtomicBool>,
    request_id: u64,
    overlaps_retirement: bool,
    job: Job,
}

struct PrefetchJob {
    order: u64,
    task: PrefetchTask,
    job: Job,
}

impl PrefetchJob {
    fn cancel(&self) {
        self.task.cancelled.store(true, Ordering::Relaxed);
    }

    fn cancelled(&self) -> bool {
        self.task.cancelled.load(Ordering::Relaxed)
    }

    fn matches(&self, order: u64, path: &Path) -> bool {
        self.order == order && !self.cancelled() && self.job.path == path
    }
}

enum AwaitedRelease {
    RetiredTexture,
    Prefetch,
}

struct Request {
    id: u64,
    path: PathBuf,
    deadline: Instant,
    ready: Option<Pixels>,
    wait_for_release: Option<AwaitedRelease>,
}

#[derive(Default)]
struct Prefetch {
    order: u64,
    neighbors: Vec<PathBuf>,
    cached: HashMap<PathBuf, Pixels>,
    failed: HashSet<PathBuf>,
    budget_skipped: HashSet<PathBuf>,
    active: Option<PrefetchJob>,
}

impl Prefetch {
    fn reset(&mut self) {
        self.neighbors.clear();
        self.cached.clear();
        self.failed.clear();
        self.budget_skipped.clear();
        if let Some(active) = &self.active {
            active.cancel();
        }
    }

    fn move_window(&mut self, order: u64, current: &Path, neighbors: Vec<PathBuf>) {
        if self.order != order {
            self.reset();
            self.order = order;
        }
        let in_window = neighbors.iter().collect::<HashSet<_>>();
        self.cached
            .retain(|path, _| path == current || in_window.contains(path));
        self.failed.retain(|path| in_window.contains(path));
        self.budget_skipped.clear();
        if let Some(active) = &self.active
            && active.job.path != current
            && !in_window.contains(&active.job.path)
        {
            active.cancel();
        }
        self.neighbors = neighbors;
    }

    fn make_room_for(&mut self, candidate: &Path) {
        let evicted = self
            .neighbors
            .iter()
            .rev()
            .take_while(|path| path.as_path() != candidate)
            .any(|path| self.cached.remove(path).is_some());
        // One retry per displaced entry. A failed admission alone cannot trigger a loop.
        if !evicted {
            self.budget_skipped.insert(candidate.to_owned());
        }
    }

    fn evict_farthest(&mut self) -> Option<u64> {
        self.neighbors
            .iter()
            .rev()
            .find_map(|path| self.cached.remove(path))
            .map(|pixels| pixels.reservation.bytes())
    }
}

type StartDecode =
    dyn Fn(PathBuf, Option<PrefetchTask>, Arc<AtomicBool>) -> Receiver<Decoded> + Send;

pub struct Loader {
    pub clip: Option<crate::video::Clip>,
    pub sound: bool,
    pub volume: u8,
    start: Box<StartDecode>,
    request_id: u64,
    wanted: Option<Request>,
    active: Option<ForegroundJob>,
    content: Content,
    displayed: Option<Displayed>,
    retired: Vec<(u64, Reservation)>,
    playback: Option<Playback>,
    stopping: Vec<std::sync::Weak<AtomicBool>>,
    prefetch: Prefetch,
}

impl Loader {
    pub fn playing(&self) -> Option<bool> {
        self.playback.as_ref().map(Playback::playing)
    }
    pub fn command(&mut self, command: animation::Command) {
        if let Some(playback) = &mut self.playback {
            playback.command(command, Instant::now())
        }
    }
    fn retiring(&self) -> bool {
        !self.retired.is_empty() || self.stopping.iter().any(|worker| worker.strong_count() > 0)
    }

    /// After clear, canceled work and the last texture may still hold memory.
    pub fn draining(&self) -> bool {
        self.active.is_some() || self.prefetch.active.is_some() || self.retiring()
    }

    pub fn showing_image(&self) -> bool {
        matches!(self.content, Content::Image(_))
    }

    pub fn showing_error(&self) -> bool {
        matches!(self.content, Content::Error(_))
    }

    pub fn refresh_sources(
        &self,
        current: &Path,
    ) -> Vec<(PathBuf, Option<loading::SourceVersion>)> {
        let mut sources = Vec::new();
        if let Some(clip) = &self.clip {
            sources.push((clip.path.clone(), clip.metadata.version));
        }
        if let Some(displayed) = &self.displayed {
            sources.push((displayed.path.clone(), displayed.metadata.version));
        }
        if self.showing_error() {
            sources.push((current.to_owned(), None));
        }
        if let Some(request) = &self.wanted {
            sources.push((
                request.path.clone(),
                request
                    .ready
                    .as_ref()
                    .and_then(|pixels| pixels.metadata.version),
            ));
        }
        if let Some(active) = &self.prefetch.active {
            sources.push((active.job.path.clone(), None));
        }
        sources.extend(
            self.prefetch
                .cached
                .iter()
                .map(|(path, pixels)| (path.clone(), pixels.metadata.version)),
        );
        sources.extend(
            self.prefetch
                .failed
                .iter()
                .cloned()
                .map(|path| (path, None)),
        );
        sources
    }

    pub fn still_sampling(&mut self, scale: f32) -> Option<Sampling> {
        let displayed = self.displayed.as_mut()?;
        if !matches!(self.content, Content::Image(_))
            || displayed.metadata.animation.is_some()
            || displayed.metadata.reduced_from.is_some()
        {
            return None;
        }
        Sampling::new(
            scale,
            displayed.dimensions,
            displayed.reservation.budget(),
            displayed.decode_bytes,
            &mut displayed.mipmaps,
        )
    }

    pub fn file_info(&self) -> Option<FileInfo<'_>> {
        if let Some(clip) = &self.clip
            && let Content::Image(texture) = &self.content
        {
            return Some(FileInfo {
                dimensions: texture.resolution(),
                source: &clip.metadata,
            });
        }
        let displayed = self.displayed.as_ref()?;
        Some(FileInfo {
            dimensions: displayed.dimensions,
            source: &displayed.metadata,
        })
    }

    pub fn new(ctx: egui::Context, budget: Budget) -> Self {
        Self::with_workers(move |path, task, cancelled| {
            start_decode(path, ctx.clone(), budget.clone(), task, cancelled)
        })
    }

    fn with_workers(
        start: impl Fn(PathBuf, Option<PrefetchTask>, Arc<AtomicBool>) -> Receiver<Decoded>
        + Send
        + 'static,
    ) -> Self {
        Self {
            start: Box::new(start),
            clip: None,
            sound: false,
            volume: 65,
            request_id: 0,
            wanted: None,
            active: None,
            content: Content::Idle,
            displayed: None,
            retired: Vec::new(),
            playback: None,
            stopping: Vec::new(),
            prefetch: Prefetch::default(),
        }
    }

    fn cancel_foreground(&self) {
        if let Some(active) = &self.active {
            active.cancelled.store(true, Ordering::Relaxed);
        }
    }

    pub fn invalidate(&mut self, path: &Path) {
        // Navigation in this frame could otherwise put the displayed
        // image straight back in the neighbor cache during retirement.
        if let Some(displayed) = &mut self.displayed
            && displayed.path == path
        {
            displayed.image = None;
        }
        self.prefetch.cached.remove(path);
        self.prefetch.failed.remove(path);
        self.prefetch.budget_skipped.remove(path);
        if let Some(active) = &self.prefetch.active
            && active.job.path == path
        {
            active.cancel();
        }
    }

    // Keep an already displayed image usable until its folder is verified.
    // A pending read, however, must never publish pixels from before the shortcut.
    pub fn cancel_pending(&mut self, ctx: &egui::Context) -> bool {
        if self.wanted.is_some() {
            self.clear(ctx);
            true
        } else {
            self.prefetch.reset();
            false
        }
    }

    #[cfg(target_os = "macos")]
    pub fn close_window(&mut self, ctx: &egui::Context) -> impl Iterator<Item = Reservation> {
        self.release_retired(ctx);
        self.clear(ctx);
        self.retired.drain(..).map(|(_, hold)| hold)
    }

    pub fn clear(&mut self, ctx: &egui::Context) {
        self.cancel_foreground();
        self.content = Content::Idle;
        self.retire_display(ctx, false);
        self.wanted = None;
        self.prefetch.reset();
    }

    #[cfg(test)]
    fn request(&mut self, ctx: &egui::Context, path: PathBuf, now: Instant) {
        self.request_window(ctx, 0, path, Vec::new(), now);
    }

    pub fn request_window(
        &mut self,
        ctx: &egui::Context,
        order: u64,
        path: PathBuf,
        neighbors: Vec<PathBuf>,
        now: Instant,
    ) {
        self.cancel_foreground();
        if let Some(format) = crate::video::format(&path) {
            self.clear(ctx);
            self.content = Content::Waiting(DELAY);
            self.clip = Some(crate::video::Clip::new(
                path,
                format,
                self.sound,
                self.volume,
            ));
            return;
        }
        self.content = Content::Waiting(DELAY);
        let same_order = self.prefetch.order == order;
        self.prefetch.move_window(order, &path, neighbors);
        self.retire_display(ctx, same_order);
        self.release_retired(ctx);
        let ready = self.prefetch.cached.remove(&path);
        self.request_id = self.request_id.wrapping_add(1);
        self.wanted = Some(Request {
            id: self.request_id,
            path,
            deadline: now + DELAY,
            ready,
            wait_for_release: None,
        });
        self.start_foreground();
    }

    pub fn update_neighbors(&mut self, order: u64, current: &Path, neighbors: Vec<PathBuf>) {
        if self.prefetch.order != order || self.prefetch.neighbors != neighbors {
            self.prefetch.move_window(order, current, neighbors);
        }
    }

    fn retire_display(&mut self, ctx: &egui::Context, same_order: bool) {
        if let Some(clip) = self.clip.take() {
            self.stopping.push(clip.worker());
        }
        if let Some(playback) = self.playback.take() {
            self.stopping.push(playback.worker());
        }
        let Some(mut previous) = self.displayed.take() else {
            return;
        };
        let frame = ctx.cumulative_frame_nr();
        let texture = if previous.upload_frame != frame
            && same_order
            && self.prefetch.neighbors.contains(&previous.path)
            && let Some(image) = previous.image
        {
            let texture = previous
                .reservation
                .split_off(image.pixels().len() as u64 * 4);
            let pixels = Pixels {
                metadata: previous.metadata,
                image,
                reservation: previous.reservation,
                decode_bytes: previous.decode_bytes,
            };
            self.prefetch.cached.insert(previous.path, pixels);
            texture
        } else {
            previous.reservation
        };
        // The backend applies this frame's texture frees after texture sets and painting.
        self.retired.push((frame, texture));
        if let Some(mipmaps) = previous.mipmaps {
            self.retired.push((frame, mipmaps.hold));
        }
        ctx.request_repaint();
    }

    fn release_retired(&mut self, ctx: &egui::Context) {
        let frame = ctx.cumulative_frame_nr();
        self.stopping.retain(|worker| worker.strong_count() > 0);
        self.retired
            .retain(|(retired_frame, _)| *retired_frame == frame);
    }

    fn start_foreground(&mut self) {
        let overlaps_retirement = self.retiring();
        let Some(wanted) = &mut self.wanted else {
            return;
        };
        let still_waiting = match wanted.wait_for_release {
            Some(AwaitedRelease::RetiredTexture) => overlaps_retirement,
            Some(AwaitedRelease::Prefetch) => self.prefetch.active.is_some(),
            None => false,
        };
        if self.active.is_some()
            || wanted.ready.is_some()
            || still_waiting
            || self
                .prefetch
                .active
                .as_ref()
                .is_some_and(|job| job.matches(self.prefetch.order, &wanted.path))
        {
            return;
        }
        wanted.wait_for_release = None;
        let path = wanted.path.clone();
        let cancelled = Arc::new(AtomicBool::new(false));
        let result = (self.start)(path.clone(), None, cancelled.clone());
        self.active = Some(ForegroundJob {
            cancelled,
            request_id: wanted.id,
            overlaps_retirement,
            job: Job { path, result },
        });
    }

    fn foreground_failed(&mut self, error: LoadError, overlaps_retirement: bool) {
        if let Some(mut remaining) = error.budget_shortfall {
            if overlaps_retirement {
                // A failed attempt can arrive after the next frame released the
                // old texture. The attempt that retries then has no overlap.
                if let Some(wanted) = &mut self.wanted {
                    wanted.wait_for_release = Some(AwaitedRelease::RetiredTexture);
                }
                return;
            }
            while let Some(bytes) = self.prefetch.evict_farthest() {
                remaining = remaining.saturating_sub(bytes);
                if remaining == 0 {
                    return;
                }
            }
            if let Some(active) = &self.prefetch.active {
                active.cancel();
                if let Some(wanted) = &mut self.wanted {
                    wanted.wait_for_release = Some(AwaitedRelease::Prefetch);
                }
                return;
            }
        }
        self.content = Content::Error(error);
        self.wanted = None;
    }

    fn present_ready(
        &mut self,
        ctx: &egui::Context,
        now: Instant,
        release_preview: impl FnOnce(u64) -> bool,
    ) {
        let retiring = self.retiring();
        let Some(wanted) = &mut self.wanted else {
            return;
        };
        let Some(mut pixels) = wanted.ready.take() else {
            return;
        };
        let max_side = ctx.input(|input| input.max_texture_side);
        let playback_bytes = pixels.metadata.animation.map_or(0, |animation| {
            animation.workspace(pixels.image.resolution())
        });
        let bytes = pixels.image.pixels().len() as u64 * 8 + playback_bytes;
        // A first frame can fit even when playback cannot. Check both direct
        // loads and promoted neighbors before waiting or evicting cached pixels.
        if bytes > pixels.reservation.limit()
            || pixels
                .image
                .resolution()
                .iter()
                .any(|&side| side > max_side)
        {
            let error = LoadError::too_large(&wanted.path);
            self.foreground_failed(error, false);
            return;
        }
        pixels.reservation.remove_headroom();
        while let Err(shortfall) = pixels.reservation.try_resize(bytes) {
            // Keep the ready image while a local reservation is about to be released.
            if retiring || self.active.is_some() {
                wanted.ready = Some(pixels);
                return;
            }
            if self.prefetch.evict_farthest().is_some() {
                continue;
            }
            if let Some(active) = &self.prefetch.active {
                active.cancel();
                wanted.ready = Some(pixels);
                return;
            }
            // Playback may need more than the first frame. Keep the decoded
            // pixels and original deadline while the preview texture retires.
            if release_preview(shortfall) {
                wanted.ready = Some(pixels);
                ctx.request_repaint();
                return;
            }
            let error = LoadError::budget(&wanted.path, shortfall);
            self.foreground_failed(error, false);
            return;
        }
        if let Some(animation) = pixels.metadata.animation {
            let cache = pixels.metadata.bytes.unwrap_or(0).min(16 << 20);
            let extra = if pixels.reservation.resize(bytes + cache) {
                cache
            } else {
                0
            };
            let hold = pixels.reservation.split_off(playback_bytes + extra);
            self.playback = Some(Playback::start(
                ctx,
                wanted.path.clone(),
                pixels.image.resolution(),
                animation,
                hold,
                now,
            ));
        }
        let texture = ctx.load_texture(
            "current image",
            pixels.image.clone(),
            egui::TextureOptions::LINEAR,
        );
        let keep_pixels = self.playback.is_none()
            && pixels.metadata.reduced_from.is_none()
            && !self.prefetch.neighbors.is_empty();
        self.displayed = Some(Displayed {
            mipmaps: None,
            metadata: pixels.metadata,
            dimensions: pixels.image.resolution(),
            upload_frame: ctx.cumulative_frame_nr(),
            path: wanted.path.clone(),
            image: keep_pixels.then_some(pixels.image),
            reservation: pixels.reservation,
            decode_bytes: pixels.decode_bytes,
        });
        self.content = Content::Image(texture);
        self.wanted = None;
    }

    fn finish_prefetch(&mut self) {
        let Some(result) = self.prefetch.active.as_ref().and_then(|job| job.job.poll()) else {
            return;
        };
        let active = self.prefetch.active.take().unwrap();
        if active.cancelled() || active.order != self.prefetch.order {
            return;
        }
        if let Some(wanted) = &mut self.wanted
            && wanted.path == active.job.path
        {
            // Speculative failure (including budget pressure) is retried on demand.
            if let Ok(pixels) = result {
                wanted.ready = Some(Pixels::new(pixels));
            }
        } else if self.prefetch.neighbors.contains(&active.job.path) {
            match result {
                Ok(pixels) => {
                    let mut pixels = Pixels::new(pixels);
                    pixels.keep_in_ram();
                    self.prefetch.cached.insert(active.job.path, pixels);
                }
                Err(error) if error.budget_shortfall.is_some() => {
                    self.prefetch.make_room_for(&active.job.path);
                }
                Err(_) => {
                    self.prefetch.failed.insert(active.job.path);
                }
            }
        }
    }

    fn start_prefetch(&mut self, ctx: &egui::Context) {
        let Some(displayed) = &self.displayed else {
            return;
        };
        if self.active.is_some() || self.prefetch.active.is_some() {
            return;
        }
        if !self.retired.is_empty() {
            ctx.request_repaint();
            return;
        }
        let Some(path) = self.prefetch.neighbors.iter().find(|&path| {
            crate::video::format(path).is_none()
                && !self.prefetch.cached.contains_key(path)
                && !self.prefetch.failed.contains(path)
                && !self.prefetch.budget_skipped.contains(path)
        }) else {
            return;
        };
        let path = path.clone();
        // Keep room for another decode in the range of the last displayed image.
        let task = PrefetchTask {
            cancelled: Arc::new(AtomicBool::new(false)),
            headroom: displayed.decode_bytes,
        };
        let result = (self.start)(path.clone(), Some(task.clone()), task.cancelled.clone());
        self.prefetch.active = Some(PrefetchJob {
            order: self.prefetch.order,
            task,
            job: Job { path, result },
        });
    }

    pub fn poll(&mut self, ctx: &egui::Context, now: Instant) -> &Content {
        self.poll_with_preview(ctx, now, |_| false)
    }

    pub fn poll_with_preview(
        &mut self,
        ctx: &egui::Context,
        now: Instant,
        release_preview: impl FnOnce(u64) -> bool,
    ) -> &Content {
        self.release_retired(ctx);
        if let Some(active) = &self.active
            && let Some(result) = active.job.poll()
        {
            let id = active.request_id;
            let overlaps_retirement = active.overlaps_retirement;
            self.active = None;
            if let Some(wanted) = &mut self.wanted
                && wanted.id == id
            {
                match result {
                    Ok(pixels) => wanted.ready = Some(Pixels::new(pixels)),
                    Err(error) => self.foreground_failed(error, overlaps_retirement),
                }
            }
        }
        self.finish_prefetch();
        let retiring = self.retiring();
        if let Some(clip) = &mut self.clip {
            clip.poll(ctx, &mut self.content, retiring);
            return &self.content;
        }
        self.present_ready(ctx, now, release_preview);
        if let Some(playback) = &mut self.playback
            && let Content::Image(texture) = &mut self.content
            && playback.update(ctx, now, texture).is_err()
        {
            let error = LoadError::new(
                &self.displayed.as_ref().unwrap().path,
                "Could not play animation",
            );
            self.retire_display(ctx, false);
            self.content = Content::Error(error);
        }
        self.start_foreground();
        self.start_prefetch(ctx);
        if let Some(wanted) = &self.wanted {
            self.content = match wanted.deadline.checked_duration_since(now) {
                Some(delay) if !delay.is_zero() => Content::Waiting(delay),
                _ => Content::Loading(now.duration_since(wanted.deadline)),
            };
        }
        &self.content
    }
}

impl Drop for Loader {
    fn drop(&mut self) {
        self.cancel_foreground();
        if let Some(active) = &self.prefetch.active {
            active.cancel();
        }
    }
}

#[cfg(test)]
pub(crate) use tests::{controlled, controlled_neighbors, immediate};

#[cfg(test)]
mod tests {
    pub(crate) fn immediate(result: Decoded) -> Loader {
        let result = std::sync::Mutex::new(Some(result));
        Loader::with_workers(move |_, _, _| {
            let (send, receive) = std::sync::mpsc::channel();
            send.send(result.lock().unwrap().take().unwrap()).unwrap();
            receive
        })
    }

    use super::*;
    use crate::test_ui::TestContext;
    use std::sync::mpsc;

    pub(crate) fn controlled() -> (Loader, Receiver<(PathBuf, mpsc::Sender<Decoded>)>) {
        let (jobs, requests) = mpsc::channel();
        let loader = Loader::with_workers(move |path, task, _| {
            assert!(task.is_none());
            let (tx, rx) = mpsc::channel();
            jobs.send((path, tx)).unwrap();
            rx
        });
        (loader, requests)
    }

    type DecodeRequest = (PathBuf, Arc<AtomicBool>, mpsc::Sender<Decoded>);

    pub(crate) fn controlled_neighbors() -> (Loader, Receiver<DecodeRequest>) {
        let (jobs, requests) = mpsc::channel();
        let loader = Loader::with_workers(move |path, task, cancelled| {
            let (tx, rx) = mpsc::channel();
            jobs.send((path, task.map_or(cancelled, |t| t.cancelled), tx))
                .unwrap();
            rx
        });
        (loader, requests)
    }

    type PrefetchJob = (PathBuf, Option<PrefetchTask>, mpsc::Sender<Decoded>);

    fn controlled_prefetch() -> (Loader, Receiver<PrefetchJob>) {
        let (jobs, requests) = mpsc::channel();
        let loader = Loader::with_workers(move |path, task, _| {
            let (tx, rx) = mpsc::channel();
            jobs.send((path, task, tx)).unwrap();
            rx
        });
        (loader, requests)
    }

    #[test]
    fn obsolete_foreground_workers_are_cancelled_on_navigation_clear_and_drop() {
        let ctx = egui::Context::default();
        let now = Instant::now();
        let (jobs, requests) = mpsc::channel();
        let mut loader = Loader::with_workers(move |path, _, cancelled| {
            let (tx, rx) = mpsc::channel();
            jobs.send((path, cancelled, tx)).unwrap();
            rx
        });

        loader.request(&ctx, "one.png".into(), now);
        let (_, first, one) = requests.try_recv().unwrap();
        assert!(!first.load(Ordering::Relaxed));
        loader.request(&ctx, "two.png".into(), now);
        assert!(first.load(Ordering::Relaxed));
        // Even a late successful result must never replace the requested image.
        one.send(pixels()).unwrap();
        assert!(matches!(loader.poll(&ctx, now), Content::Waiting(_)));
        let (path, second, two) = requests.try_recv().unwrap();
        assert_eq!(path, PathBuf::from("two.png"));
        assert!(!second.load(Ordering::Relaxed));
        loader.clear(&ctx);
        assert!(second.load(Ordering::Relaxed));
        drop(two);
        loader.poll(&ctx, now);
        loader.request(&ctx, "three.png".into(), now);
        let (_, third, _three) = requests.try_recv().unwrap();
        assert!(!third.load(Ordering::Relaxed));
        drop(loader);
        assert!(third.load(Ordering::Relaxed));
    }

    fn window(paths: &[&str]) -> Vec<PathBuf> {
        paths.iter().map(PathBuf::from).collect()
    }

    fn pool_pixels(budget: &Budget) -> Decoded {
        Ok((
            egui::ColorImage::filled([3, 2], egui::Color32::RED),
            budget.reserve(96).unwrap(),
            ImageMetadata::default(),
        ))
    }

    #[test]
    fn ready_hit_waits_for_obsolete_foreground_then_reuses_pixels() {
        let ctx = egui::Context::default();
        let now = Instant::now();
        let (mut loader, jobs) = controlled_prefetch();
        let budget = Budget::new(144);
        loader.request_window(&ctx, 1, "a.png".into(), window(&["b.png"]), now);
        jobs.try_recv()
            .unwrap()
            .2
            .send(pool_pixels(&budget))
            .unwrap();
        loader.poll(&ctx, now);
        jobs.try_recv()
            .unwrap()
            .2
            .send(pool_pixels(&budget))
            .unwrap();
        loader.poll(&ctx, now);

        loader.request_window(&ctx, 1, "skip.png".into(), window(&["b.png"]), now);
        let (_, _, obsolete) = jobs.try_recv().unwrap();
        let _ = ctx.test_pass(Default::default(), |ctx| {
            loader.poll(ctx, now);
        });
        let _ = ctx.test_pass(Default::default(), |ctx| {
            loader.poll(ctx, now);
        });
        let stale_pixels = pool_pixels(&budget);
        let _other = budget.reserve(8).unwrap();

        loader.request_window(&ctx, 1, "b.png".into(), vec![], now);
        assert!(matches!(loader.poll(&ctx, now), Content::Waiting(_)));
        assert!(jobs.try_recv().is_err());
        obsolete.send(stale_pixels).unwrap();
        assert!(matches!(loader.poll(&ctx, now), Content::Image(_)));
        assert!(jobs.try_recv().is_err());
    }

    #[test]
    fn foreground_budget_retry_reclaims_only_the_farthest_neighbor() {
        let ctx = egui::Context::default();
        let now = Instant::now();
        let budget = Budget::new(136);
        let (mut loader, jobs) = controlled_prefetch();
        loader.request_window(
            &ctx,
            1,
            "a.png".into(),
            window(&["near.png", "far.png"]),
            now,
        );
        jobs.try_recv()
            .unwrap()
            .2
            .send(pool_pixels(&budget))
            .unwrap();
        loader.poll(&ctx, now);
        let neighbor = |budget: &Budget| {
            Ok((
                egui::ColorImage::filled([3, 2], egui::Color32::RED),
                budget.reserve(40).unwrap(),
                ImageMetadata::default(),
            ))
        };
        jobs.try_recv().unwrap().2.send(neighbor(&budget)).unwrap();
        loader.poll(&ctx, now);
        jobs.try_recv().unwrap().2.send(neighbor(&budget)).unwrap();
        loader.poll(&ctx, now);
        let _ = ctx.test_pass(Default::default(), |_| {});

        loader.request_window(
            &ctx,
            1,
            "current.png".into(),
            window(&["near.png", "far.png"]),
            now,
        );
        let (path, _, tx) = jobs.try_recv().unwrap();
        let _ = ctx.test_pass(Default::default(), |_| {});
        assert!(budget.reserve(96).is_none());
        tx.send(Err(LoadError::budget(&path, 56))).unwrap();
        assert!(matches!(loader.poll(&ctx, now), Content::Waiting(_)));
        let (_, _, after_retirement) = jobs.try_recv().unwrap();
        let shortfall = budget.try_reserve(96).err().unwrap();
        after_retirement
            .send(Err(LoadError::budget(&path, shortfall)))
            .unwrap();
        assert!(matches!(loader.poll(&ctx, now), Content::Waiting(_)));
        let (_, _, retry) = jobs.try_recv().unwrap();
        retry.send(pool_pixels(&budget)).unwrap();
        assert!(matches!(loader.poll(&ctx, now), Content::Image(_)));
        assert!(budget.reserve(65).is_none());
        loader.request_window(&ctx, 1, "near.png".into(), vec![], now);
        assert!(matches!(loader.poll(&ctx, now), Content::Image(_)));
    }

    #[test]
    fn foreground_budget_failure_during_texture_retirement_retries_after_rollover() {
        for error_arrives_before_rollover in [true, false] {
            let ctx = egui::Context::default();
            let now = Instant::now();
            let budget = Budget::new(100);
            let (mut loader, jobs) = controlled();
            let _ = ctx.test_pass(Default::default(), |ctx| {
                loader.request(ctx, "previous.png".into(), now);
                jobs.try_recv()
                    .unwrap()
                    .1
                    .send(pool_pixels(&budget))
                    .unwrap();
                assert!(matches!(loader.poll(ctx, now), Content::Image(_)));
            });
            let mut failed = None;
            let _ = ctx.test_pass(Default::default(), |ctx| {
                loader.request(ctx, "next.png".into(), now);
                let (path, tx) = jobs.try_recv().unwrap();
                let shortfall = budget.try_reserve(80).err().unwrap();
                let error = Err(LoadError::budget(&path, shortfall));
                if error_arrives_before_rollover {
                    tx.send(error).unwrap();
                } else {
                    failed = Some((tx, error));
                }
            });
            let _ = ctx.test_pass(Default::default(), |ctx| {
                if let Some((tx, error)) = failed.take() {
                    assert!(matches!(loader.poll(ctx, now), Content::Waiting(_)));
                    assert!(budget.reserve(80).is_some());
                    tx.send(error).unwrap();
                }
                let later = now + Duration::from_millis(151);
                assert!(matches!(loader.poll(ctx, later), Content::Loading(_)));
                let (path, retry) = jobs.try_recv().unwrap();
                assert_eq!(path, PathBuf::from("next.png"));
                retry
                    .send(Ok((
                        egui::ColorImage::filled([3, 2], egui::Color32::RED),
                        budget.reserve(80).unwrap(),
                        ImageMetadata::default(),
                    )))
                    .unwrap();
                assert!(matches!(loader.poll(ctx, later), Content::Image(_)));
                assert!(jobs.try_recv().is_err());
            });
        }
    }

    #[test]
    fn persistent_pressure_after_retirement_exhausts_the_one_retry() {
        let ctx = egui::Context::default();
        let now = Instant::now();
        let budget = Budget::new(100);
        let (mut loader, jobs) = controlled();
        let _ = ctx.test_pass(Default::default(), |ctx| {
            loader.request(ctx, "previous.png".into(), now);
            jobs.try_recv()
                .unwrap()
                .1
                .send(pool_pixels(&budget))
                .unwrap();
            loader.poll(ctx, now);
        });
        let _ = ctx.test_pass(Default::default(), |ctx| {
            loader.request(ctx, "next.png".into(), now);
            let (path, tx) = jobs.try_recv().unwrap();
            tx.send(Err(LoadError::budget(
                &path,
                budget.try_reserve(80).err().unwrap(),
            )))
            .unwrap();
        });
        let _other = budget.reserve(32).unwrap();
        let _ = ctx.test_pass(Default::default(), |ctx| {
            assert!(matches!(loader.poll(ctx, now), Content::Waiting(_)));
            let (path, retry) = jobs.try_recv().unwrap();
            retry.send(Err(LoadError::budget(&path, budget.try_reserve(80).err().unwrap()))).unwrap();
            assert!(matches!(loader.poll(ctx, now), Content::Error(error) if error.filename == "next.png"));
            assert!(jobs.try_recv().is_err());
        });
    }

    #[test]
    fn a_narrow_still_can_use_freed_budget_without_reloading() {
        let ctx = egui::Context::default();
        let now = Instant::now();
        // 7 × 3 → 3 × 1 → 1 × 1. Only the last four texels are extra.
        let decode = 7 * 3 * 16;
        let display = 7 * 3 * 8;
        let budget = Budget::new(decode + display + 16);
        let competing = budget.reserve(1).unwrap();
        let (mut loader, jobs) = controlled();
        loader.request(&ctx, "narrow.png".into(), now);
        jobs.try_recv()
            .unwrap()
            .1
            .send(Ok((
                egui::ColorImage::filled([7, 3], egui::Color32::BLUE),
                budget.reserve(decode).unwrap(),
                ImageMetadata::default(),
            )))
            .unwrap();
        assert!(matches!(loader.poll(&ctx, now), Content::Image(_)));
        assert!(loader.still_sampling(0.25).is_none());
        drop(competing);
        assert!(loader.still_sampling(0.5).is_some());
        assert!(budget.reserve(decode + 16).is_some());
        assert!(loader.still_sampling(0.25).is_some());
        assert!(budget.reserve(decode).is_some());
        assert!(budget.reserve(decode + 1).is_none());
        // This smaller pass was discarded before rendering.
        assert!(loader.still_sampling(1.).is_none());
        assert!(budget.reserve(decode + 16).is_some());
        assert!(jobs.try_recv().is_err());
    }

    #[test]
    fn retired_texture_reservation_outlives_the_renderer_delta() {
        let ctx = egui::Context::default();
        let now = Instant::now();
        let (mut loader, jobs) = controlled();
        let budget = Budget::new(144);
        let mut texture_id = None;
        let _ = ctx.test_pass(Default::default(), |ctx| {
            loader.request(ctx, "previous.png".into(), now);
            jobs.try_recv()
                .unwrap()
                .1
                .send(pool_pixels(&budget))
                .unwrap();
            let Content::Image(texture) = loader.poll(ctx, now) else {
                panic!()
            };
            texture_id = Some(texture.id());
        });
        let output = ctx.test_pass(Default::default(), |ctx| {
            loader.request(ctx, "next.png".into(), now);
            assert!(budget.reserve(97).is_none());
            loader.poll(ctx, now);
            assert!(budget.reserve(97).is_none());
        });
        assert!(output.textures_delta.free.contains(&texture_id.unwrap()));
        assert!(budget.reserve(97).is_none());
        let _ = ctx.test_pass(Default::default(), |ctx| {
            loader.poll(ctx, now);
            assert!(budget.reserve(144).is_some());
        });
    }

    #[test]
    fn prefetch_serves_a_ready_hit_and_retains_the_previous_image() {
        let ctx = egui::Context::default();
        let now = Instant::now();
        let (mut loader, jobs) = controlled_prefetch();
        loader.request_window(&ctx, 1, "a.png".into(), window(&["b.png"]), now);
        let (a, task, tx) = jobs.try_recv().unwrap();
        assert_eq!(a, PathBuf::from("a.png"));
        assert!(task.is_none());
        assert!(jobs.try_recv().is_err());
        let image = |path| {
            let (image, reservation, _) = pixels().unwrap();
            Ok((
                image,
                reservation,
                ImageMetadata {
                    absolute_path: Some(PathBuf::from(path)),
                    ..Default::default()
                },
            ))
        };
        tx.send(image("/images/a.png")).unwrap();
        assert!(matches!(loader.poll(&ctx, now), Content::Image(_)));
        let (b, task, tx) = jobs.try_recv().unwrap();
        assert_eq!(b, PathBuf::from("b.png"));
        assert!(task.is_some());
        tx.send(image("/other/b.png")).unwrap();
        assert!(matches!(loader.poll(&ctx, now), Content::Image(_)));
        let file_path = |loader: &Loader| {
            loader
                .file_info()
                .unwrap()
                .source
                .absolute_path
                .clone()
                .unwrap()
        };
        assert_eq!(file_path(&loader), Path::new("/images/a.png"));
        let _ = ctx.test_pass(Default::default(), |_| {});
        loader.request_window(&ctx, 1, b, window(&["a.png"]), now);
        assert!(loader.file_info().is_none());
        assert!(matches!(loader.poll(&ctx, now), Content::Image(_)));
        assert_eq!(file_path(&loader), Path::new("/other/b.png"));
        let _ = ctx.test_pass(Default::default(), |_| {});
        loader.request_window(&ctx, 1, a, window(&["b.png"]), now);
        assert!(matches!(loader.poll(&ctx, now), Content::Image(_)));
        assert_eq!(file_path(&loader), Path::new("/images/a.png"));
        assert!(jobs.try_recv().is_err());
    }

    #[test]
    fn nearer_job_retries_after_releasing_the_farthest_retained_neighbor() {
        let ctx = egui::Context::default();
        let now = Instant::now();
        let (mut loader, jobs) = controlled_prefetch();
        let far_budget = Budget::new(96);
        loader.request_window(&ctx, 1, "a.png".into(), window(&["b.png", "far.png"]), now);
        jobs.try_recv().unwrap().2.send(pixels()).unwrap();
        loader.poll(&ctx, now);
        jobs.try_recv().unwrap().2.send(pixels()).unwrap();
        loader.poll(&ctx, now);
        let (far, _, tx) = jobs.try_recv().unwrap();
        assert_eq!(far, PathBuf::from("far.png"));
        tx.send(Ok((
            egui::ColorImage::filled([3, 2], egui::Color32::RED),
            far_budget.reserve(96).unwrap(),
            ImageMetadata::default(),
        )))
        .unwrap();
        loader.poll(&ctx, now);
        assert!(far_budget.reserve(96).is_none());
        let _ = ctx.test_pass(Default::default(), |_| {});
        loader.request_window(
            &ctx,
            1,
            "b.png".into(),
            window(&["near.png", "a.png", "far.png"]),
            now,
        );
        assert!(matches!(loader.poll(&ctx, now), Content::Image(_)));
        let _ = ctx.test_pass(Default::default(), |_| {});
        loader.poll(&ctx, now);
        let (near, task, tx) = jobs.try_recv().unwrap();
        assert!(task.is_some());
        assert_eq!(near, PathBuf::from("near.png"));
        tx.send(Err(LoadError::budget(&near, 8))).unwrap();
        assert!(matches!(loader.poll(&ctx, now), Content::Image(_)));
        assert!(far_budget.reserve(96).is_some());
        let (retried, task, tx) = jobs.try_recv().unwrap();
        assert_eq!(retried, near);
        assert!(task.is_some());
        tx.send(Err(LoadError::new(&near, "Invalid or corrupt image")))
            .unwrap();
        assert!(matches!(loader.poll(&ctx, now), Content::Image(_)));
        let (remaining, _, tx) = jobs.try_recv().unwrap();
        assert_eq!(remaining, far);
        tx.send(Err(LoadError::budget(&far, 8))).unwrap();
        loader.poll(&ctx, now);
        assert!(jobs.try_recv().is_err());
    }

    #[test]
    fn replacement_starts_foreground_while_same_path_from_old_order_drains() {
        let ctx = egui::Context::default();
        let now = Instant::now();
        let (mut loader, jobs) = controlled_prefetch();
        loader.request_window(&ctx, 1, "a.png".into(), window(&["b.png"]), now);
        jobs.try_recv().unwrap().2.send(pixels()).unwrap();
        assert!(matches!(loader.poll(&ctx, now), Content::Image(_)));
        let (b, task, obsolete) = jobs.try_recv().unwrap();
        loader.request_window(&ctx, 2, b.clone(), vec![], now);
        assert!(task.unwrap().cancelled.load(Ordering::Relaxed));
        let (current, task, wanted) = jobs.try_recv().unwrap();
        assert_eq!(current, b);
        assert!(task.is_none());
        obsolete.send(pixels()).unwrap();
        assert!(matches!(loader.poll(&ctx, now), Content::Waiting(_)));
        wanted.send(pixels()).unwrap();
        assert!(matches!(loader.poll(&ctx, now), Content::Image(_)));
    }

    #[test]
    fn promoted_background_failure_is_retried_as_foreground() {
        let ctx = egui::Context::default();
        let now = Instant::now();
        let (mut loader, jobs) = controlled_prefetch();
        loader.request_window(&ctx, 1, "a.png".into(), window(&["b.png"]), now);
        jobs.try_recv().unwrap().2.send(pixels()).unwrap();
        loader.poll(&ctx, now);
        let (b, _, tx) = jobs.try_recv().unwrap();
        loader.request_window(&ctx, 1, b.clone(), window(&["a.png"]), now);
        assert!(jobs.try_recv().is_err());
        tx.send(Err(LoadError::new(&b, "Invalid or corrupt image")))
            .unwrap();
        assert!(matches!(loader.poll(&ctx, now), Content::Waiting(_)));
        let (current, task, tx) = jobs.try_recv().unwrap();
        assert_eq!(current, b);
        assert!(task.is_none());
        tx.send(Err(LoadError::new(&b, "Invalid or corrupt image")))
            .unwrap();
        assert!(
            matches!(loader.poll(&ctx, now), Content::Error(error) if error.filename == "b.png")
        );
    }

    #[test]
    fn slow_image_shows_loading_only_after_150_ms() {
        let ctx = egui::Context::default();
        let now = Instant::now();
        let (mut loader, jobs) = controlled();
        loader.request(&ctx, "slow.png".into(), now);
        let (_, _tx) = jobs.try_recv().unwrap();
        assert!(
            matches!(loader.poll(&ctx, now + Duration::from_millis(149)),
            Content::Waiting(delay) if *delay == Duration::from_millis(1))
        );
        assert!(matches!(
            loader.poll(&ctx, now + Duration::from_millis(150)),
            Content::Loading(Duration::ZERO)
        ));
    }

    fn decoded(image: egui::ColorImage) -> Decoded {
        let bytes = image.pixels().len() as u64 * 16;
        Ok((
            image,
            Budget::new(bytes).reserve(bytes).unwrap(),
            ImageMetadata::default(),
        ))
    }

    fn pixels() -> Decoded {
        decoded(egui::ColorImage::filled([3, 2], egui::Color32::RED))
    }

    #[test]
    fn fast_image_stays_visible_past_the_deadline() {
        let ctx = egui::Context::default();
        let now = Instant::now();
        let (mut loader, jobs) = controlled();
        loader.request(&ctx, "fast.png".into(), now);
        let (_, tx) = jobs.try_recv().unwrap();
        tx.send(pixels()).unwrap();
        assert!(
            matches!(loader.poll(&ctx, now + Duration::from_millis(30)), Content::Image(t) if t.resolution() == [3, 2])
        );
        assert!(matches!(
            loader.poll(&ctx, now + Duration::from_secs(1)),
            Content::Image(_)
        ));
    }

    #[test]
    fn delayed_failure_replaces_loading_with_the_error() {
        let ctx = egui::Context::default();
        let now = Instant::now();
        let (mut loader, jobs) = controlled();
        loader.request(&ctx, "bad.png".into(), now);
        let (_, tx) = jobs.try_recv().unwrap();
        let later = now + Duration::from_secs(1);
        assert!(matches!(loader.poll(&ctx, later), Content::Loading(_)));
        tx.send(Err(LoadError::new(
            Path::new("bad.png"),
            "Invalid or corrupt image",
        )))
        .unwrap();
        assert!(matches!(loader.poll(&ctx, later), Content::Error(e) if e.filename == "bad.png"));
    }

    #[test]
    fn only_latest_request_runs_after_an_obsolete_decode() {
        let ctx = egui::Context::default();
        let now = Instant::now();
        let (mut loader, jobs) = controlled();
        loader.request(&ctx, "first.png".into(), now);
        let (_, first_tx) = jobs.try_recv().unwrap();
        let later = now + Duration::from_secs(1);
        loader.request(&ctx, "skipped.png".into(), later);
        loader.request(&ctx, "latest.png".into(), later);
        assert!(matches!(loader.poll(&ctx, later), Content::Waiting(_)));
        first_tx.send(pixels()).unwrap();
        assert!(jobs.try_recv().is_err());
        assert!(matches!(loader.poll(&ctx, later), Content::Waiting(_)));
        let (path, tx) = jobs.try_recv().unwrap();
        assert_eq!(path, PathBuf::from("latest.png"));
        tx.send(pixels()).unwrap();
        assert!(matches!(loader.poll(&ctx, later), Content::Image(_)));
    }

    #[test]
    fn new_request_releases_the_previous_texture() {
        let ctx = egui::Context::default();
        let now = Instant::now();
        let (mut loader, jobs) = controlled();
        loader.request(&ctx, "first.png".into(), now);
        let (_, tx) = jobs.try_recv().unwrap();
        let budget = Budget::new(96);
        let reservation = budget.reserve(96).unwrap();
        tx.send(Ok((
            egui::ColorImage::filled([3, 2], egui::Color32::RED),
            reservation,
            ImageMetadata::default(),
        )))
        .unwrap();
        let Content::Image(texture) = loader.poll(&ctx, now) else {
            panic!()
        };
        let id = texture.id();
        assert!(budget.reserve(49).is_none());
        assert!(budget.reserve(48).is_some());
        loader.request(&ctx, "next.png".into(), now);
        assert!(ctx.tex_manager().read().meta(id).is_none());
        assert!(budget.reserve(96).is_none());
        let _ = ctx.test_pass(Default::default(), |_| {});
        let _ = ctx.test_pass(Default::default(), |ctx| {
            loader.poll(ctx, now);
            assert!(budget.reserve(96).is_some());
        });
    }

    #[test]
    fn fast_result_ready_before_first_frame_skips_loading() {
        let ctx = egui::Context::default();
        let now = Instant::now();
        let (mut loader, jobs) = controlled();
        loader.request(&ctx, "fast.png".into(), now);
        let (_, tx) = jobs.try_recv().unwrap();
        tx.send(pixels()).unwrap();
        assert!(matches!(
            loader.poll(&ctx, now + Duration::from_secs(1)),
            Content::Image(_)
        ));
    }

    #[test]
    fn upload_rechecks_the_current_texture_limit() {
        let ctx = egui::Context::default();
        let now = Instant::now();
        let (mut loader, jobs) = controlled();
        loader.request(&ctx, "folder/wide.png".into(), now);
        let (_, tx) = jobs.try_recv().unwrap();
        let width = ctx.input(|i| i.max_texture_side) + 1;
        tx.send(decoded(egui::ColorImage::filled(
            [width, 1],
            egui::Color32::RED,
        )))
        .unwrap();
        assert!(
            matches!(loader.poll(&ctx, now), Content::Error(e) if e.filename == "wide.png" && e.reason == "Image too large")
        );
    }

    #[test]
    fn dropping_an_empty_directory_supersedes_pending_and_queued_images() {
        let ctx = egui::Context::default();
        let now = Instant::now();
        let (mut loader, jobs) = controlled();
        loader.request(&ctx, "old.png".into(), now);
        let (_, tx) = jobs.try_recv().unwrap();
        loader.request(&ctx, "queued.png".into(), now);
        loader.clear(&ctx);
        tx.send(pixels()).unwrap();
        assert!(matches!(loader.poll(&ctx, now), Content::Idle));
        assert!(jobs.try_recv().is_err());
        loader.request(&ctx, "new.png".into(), now);
        assert_eq!(jobs.try_recv().unwrap().0, PathBuf::from("new.png"));
    }
}
