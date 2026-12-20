use crate::{
    loading::{self, LoadError},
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

type Decoded = Result<(egui::ColorImage, Reservation), LoadError>;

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
) -> Receiver<Decoded> {
    let (tx, rx) = std::sync::mpsc::channel();
    let max_side = ctx.input(|input| input.max_texture_side);
    std::thread::spawn(move || {
        let result = std::panic::catch_unwind(|| {
            let result = match task {
                Some(task) => loading::load_cancelable(
                    &path,
                    max_side,
                    &budget.with_headroom(task.headroom),
                    &task.cancelled,
                ),
                None => loading::load_reserved(&path, max_side, &budget),
            };
            result.map(|(pixels, reservation)| {
                let size = [pixels.width() as usize, pixels.height() as usize];
                (
                    egui::ColorImage::from_rgba_unmultiplied(size, &pixels),
                    reservation,
                )
            })
        })
        .unwrap_or_else(|_| Err(LoadError::new(&path, "Could not decode image")));
        if tx.send(result).is_ok() {
            ctx.request_repaint();
        }
    });
    rx
}

pub enum Content {
    Waiting(Duration),
    Loading,
    Image(egui::TextureHandle),
    Error(LoadError),
}

struct Pixels {
    image: Arc<egui::ColorImage>,
    reservation: Reservation,
    decode_bytes: u64,
}

impl Pixels {
    fn new((image, reservation): (egui::ColorImage, Reservation)) -> Self {
        Self {
            image: Arc::new(image),
            decode_bytes: reservation.bytes(),
            reservation,
        }
    }

    fn keep_in_ram(&mut self) {
        let resized = self.reservation.resize(self.image.pixels.len() as u64 * 4);
        debug_assert!(resized);
    }
}

struct Displayed {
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

struct Request {
    id: u64,
    path: PathBuf,
    deadline: Instant,
    retried: bool,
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

    fn evict_farthest(&mut self) -> bool {
        self.neighbors
            .iter()
            .rev()
            .find_map(|path| self.cached.remove(path))
            .is_some()
    }
}

pub struct Loader {
    start: Box<dyn Fn(PathBuf, Option<PrefetchTask>) -> Receiver<Decoded>>,
    request_id: u64,
    wanted: Option<Request>,
    active: Option<(u64, Job)>,
    content: Content,
    displayed: Option<Displayed>,
    prefetch: Prefetch,
}

impl Loader {
    pub fn showing_image(&self) -> bool {
        matches!(self.content, Content::Image(_))
    }

    pub fn new(ctx: egui::Context, budget: Budget) -> Self {
        Self::with_workers(move |path, task| start_decode(path, ctx.clone(), budget.clone(), task))
    }

    fn with_workers(
        start: impl Fn(PathBuf, Option<PrefetchTask>) -> Receiver<Decoded> + 'static,
    ) -> Self {
        Self {
            start: Box::new(start),
            request_id: 0,
            wanted: None,
            active: None,
            content: Content::Loading,
            displayed: None,
            prefetch: Prefetch::default(),
        }
    }

    pub fn clear(&mut self) {
        self.content = Content::Loading;
        self.displayed = None;
        self.wanted = None;
        self.prefetch.reset();
    }

    #[cfg(test)]
    fn request(&mut self, path: PathBuf, now: Instant) {
        self.request_window(0, path, Vec::new(), now);
    }

    pub fn request_window(
        &mut self,
        order: u64,
        path: PathBuf,
        neighbors: Vec<PathBuf>,
        now: Instant,
    ) {
        self.content = Content::Waiting(DELAY);
        let same_order = self.prefetch.order == order;
        self.prefetch.move_window(order, &path, neighbors);
        if let Some(previous) = self.displayed.take()
            && same_order
            && self.prefetch.neighbors.contains(&previous.path)
            && let Some(image) = previous.image
        {
            let mut pixels = Pixels {
                image,
                reservation: previous.reservation,
                decode_bytes: previous.decode_bytes,
            };
            pixels.keep_in_ram();
            self.prefetch.cached.insert(previous.path, pixels);
        }
        self.request_id = self.request_id.wrapping_add(1);
        self.wanted = Some(Request {
            id: self.request_id,
            path,
            deadline: now + DELAY,
            retried: false,
        });
        self.start_foreground();
    }

    fn start_foreground(&mut self) {
        let Some(wanted) = &self.wanted else {
            return;
        };
        if self.active.is_some()
            || self.prefetch.cached.contains_key(&wanted.path)
            || self.prefetch.active.as_ref().is_some_and(|job| {
                job.matches(self.prefetch.order, &wanted.path)
                    || (wanted.retried && job.cancelled())
            })
        {
            return;
        }
        let path = wanted.path.clone();
        let result = (self.start)(path.clone(), None);
        self.active = Some((wanted.id, Job { path, result }));
    }

    fn accept_foreground(&mut self, ctx: &egui::Context, result: Result<Pixels, LoadError>) {
        let wanted = self.wanted.as_mut().expect("completion requires a request");
        let result = result.and_then(|mut pixels| {
            let max_side = ctx.input(|input| input.max_texture_side);
            if pixels.image.size.iter().any(|&side| side > max_side) {
                return Err(LoadError::new(&wanted.path, "Image too large"));
            }
            // Account for the CPU image (also used by the queued upload) and the texture.
            pixels.reservation.remove_headroom();
            let bytes = pixels.image.pixels.len() as u64 * 8;
            while !pixels.reservation.resize(bytes) {
                if !self.prefetch.evict_farthest() {
                    return Err(LoadError::new(&wanted.path, loading::BUDGET_IN_USE));
                }
            }
            Ok(pixels)
        });
        if let Err(error) = &result
            && error.reason == loading::BUDGET_IN_USE
            && !wanted.retried
            && (!self.prefetch.cached.is_empty() || self.prefetch.active.is_some())
        {
            self.prefetch.cached.clear();
            if let Some(active) = &self.prefetch.active {
                active.cancel();
            }
            wanted.retried = true;
            return;
        }
        self.content = match result {
            Ok(pixels) => {
                let texture = ctx.load_texture(
                    "current image",
                    pixels.image.clone(),
                    egui::TextureOptions::LINEAR,
                );
                self.displayed = Some(Displayed {
                    path: wanted.path.clone(),
                    image: (!self.prefetch.neighbors.is_empty()).then_some(pixels.image),
                    reservation: pixels.reservation,
                    decode_bytes: pixels.decode_bytes,
                });
                Content::Image(texture)
            }
            Err(error) => Content::Error(error),
        };
        self.wanted = None;
    }

    fn finish_prefetch(&mut self, ctx: &egui::Context) {
        let Some(result) = self.prefetch.active.as_ref().and_then(|job| job.job.poll()) else {
            return;
        };
        let active = self.prefetch.active.take().unwrap();
        if active.cancelled() || active.order != self.prefetch.order {
            return;
        }
        if self
            .wanted
            .as_ref()
            .is_some_and(|wanted| wanted.path == active.job.path)
        {
            // Speculative failure (including budget pressure) is retried on demand.
            if let Ok(pixels) = result {
                self.accept_foreground(ctx, Ok(Pixels::new(pixels)));
            }
        } else if self.prefetch.neighbors.contains(&active.job.path) {
            match result {
                Ok(pixels) => {
                    let mut pixels = Pixels::new(pixels);
                    pixels.keep_in_ram();
                    self.prefetch.cached.insert(active.job.path, pixels);
                }
                Err(error) if error.reason == loading::BUDGET_IN_USE => {
                    self.prefetch.make_room_for(&active.job.path);
                }
                Err(_) => {
                    self.prefetch.failed.insert(active.job.path);
                }
            }
        }
    }

    fn start_prefetch(&mut self) {
        let Some(displayed) = &self.displayed else {
            return;
        };
        if self.active.is_some() || self.prefetch.active.is_some() {
            return;
        }
        let Some(path) = self.prefetch.neighbors.iter().find(|&path| {
            !self.prefetch.cached.contains_key(path)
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
        let result = (self.start)(path.clone(), Some(task.clone()));
        self.prefetch.active = Some(PrefetchJob {
            order: self.prefetch.order,
            task,
            job: Job { path, result },
        });
    }

    pub fn poll(&mut self, ctx: &egui::Context, now: Instant) -> &Content {
        if let Some(wanted) = &self.wanted
            && let Some(pixels) = self.prefetch.cached.remove(&wanted.path)
        {
            self.accept_foreground(ctx, Ok(pixels));
        }
        if let Some((id, job)) = &self.active
            && let Some(result) = job.poll()
        {
            let id = *id;
            self.active = None;
            if self.wanted.as_ref().is_some_and(|wanted| wanted.id == id) {
                self.accept_foreground(ctx, result.map(Pixels::new));
            }
        }
        self.finish_prefetch(ctx);
        self.start_foreground();
        self.start_prefetch();
        if let Some(wanted) = &self.wanted {
            self.content = match wanted.deadline.checked_duration_since(now) {
                Some(delay) if !delay.is_zero() => Content::Waiting(delay),
                _ => Content::Loading,
            };
        }
        &self.content
    }
}

impl Drop for Loader {
    fn drop(&mut self) {
        if let Some(active) = &self.prefetch.active {
            active.cancel();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    fn controlled() -> (Loader, Receiver<(PathBuf, mpsc::Sender<Decoded>)>) {
        let (jobs, requests) = mpsc::channel();
        let loader = Loader::with_workers(move |path, task| {
            assert!(task.is_none());
            let (tx, rx) = mpsc::channel();
            jobs.send((path, tx)).unwrap();
            rx
        });
        (loader, requests)
    }

    type PrefetchJob = (PathBuf, Option<PrefetchTask>, mpsc::Sender<Decoded>);

    fn controlled_prefetch() -> (Loader, Receiver<PrefetchJob>) {
        let (jobs, requests) = mpsc::channel();
        let loader = Loader::with_workers(move |path, task| {
            let (tx, rx) = mpsc::channel();
            jobs.send((path, task, tx)).unwrap();
            rx
        });
        (loader, requests)
    }

    fn window(paths: &[&str]) -> Vec<PathBuf> {
        paths.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn prefetch_serves_a_ready_hit_and_retains_the_previous_image() {
        let ctx = egui::Context::default();
        let now = Instant::now();
        let (mut loader, jobs) = controlled_prefetch();
        loader.request_window(1, "a.png".into(), window(&["b.png"]), now);
        let (a, task, tx) = jobs.try_recv().unwrap();
        assert_eq!(a, PathBuf::from("a.png"));
        assert!(task.is_none());
        assert!(jobs.try_recv().is_err());
        tx.send(pixels()).unwrap();
        assert!(matches!(loader.poll(&ctx, now), Content::Image(_)));
        let (b, task, tx) = jobs.try_recv().unwrap();
        assert_eq!(b, PathBuf::from("b.png"));
        assert!(task.is_some());
        tx.send(pixels()).unwrap();
        assert!(matches!(loader.poll(&ctx, now), Content::Image(_)));
        loader.request_window(1, b, window(&["a.png"]), now);
        assert!(matches!(loader.poll(&ctx, now), Content::Image(_)));
        loader.request_window(1, a, window(&["b.png"]), now);
        assert!(matches!(loader.poll(&ctx, now), Content::Image(_)));
        assert!(jobs.try_recv().is_err());
    }

    #[test]
    fn nearer_job_retries_after_releasing_the_farthest_retained_neighbor() {
        let ctx = egui::Context::default();
        let now = Instant::now();
        let (mut loader, jobs) = controlled_prefetch();
        let far_budget = Budget::new(96);
        loader.request_window(1, "a.png".into(), window(&["b.png", "far.png"]), now);
        jobs.try_recv().unwrap().2.send(pixels()).unwrap();
        loader.poll(&ctx, now);
        jobs.try_recv().unwrap().2.send(pixels()).unwrap();
        loader.poll(&ctx, now);
        let (far, _, tx) = jobs.try_recv().unwrap();
        assert_eq!(far, PathBuf::from("far.png"));
        tx.send(Ok((
            egui::ColorImage::filled([3, 2], egui::Color32::RED),
            far_budget.reserve(96).unwrap(),
        )))
        .unwrap();
        loader.poll(&ctx, now);
        assert!(far_budget.reserve(96).is_none());
        loader.request_window(
            1,
            "b.png".into(),
            window(&["near.png", "a.png", "far.png"]),
            now,
        );
        assert!(matches!(loader.poll(&ctx, now), Content::Image(_)));
        let (near, task, tx) = jobs.try_recv().unwrap();
        assert!(task.is_some());
        assert_eq!(near, PathBuf::from("near.png"));
        tx.send(Err(LoadError::new(&near, loading::BUDGET_IN_USE)))
            .unwrap();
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
        tx.send(Err(LoadError::new(&far, loading::BUDGET_IN_USE)))
            .unwrap();
        loader.poll(&ctx, now);
        assert!(jobs.try_recv().is_err());
    }

    #[test]
    fn replacement_starts_foreground_while_same_path_from_old_order_drains() {
        let ctx = egui::Context::default();
        let now = Instant::now();
        let (mut loader, jobs) = controlled_prefetch();
        loader.request_window(1, "a.png".into(), window(&["b.png"]), now);
        jobs.try_recv().unwrap().2.send(pixels()).unwrap();
        assert!(matches!(loader.poll(&ctx, now), Content::Image(_)));
        let (b, task, obsolete) = jobs.try_recv().unwrap();
        loader.request_window(2, b.clone(), vec![], now);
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
        loader.request_window(1, "a.png".into(), window(&["b.png"]), now);
        jobs.try_recv().unwrap().2.send(pixels()).unwrap();
        loader.poll(&ctx, now);
        let (b, _, tx) = jobs.try_recv().unwrap();
        loader.request_window(1, b.clone(), window(&["a.png"]), now);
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
        loader.request("slow.png".into(), now);
        let (_, _tx) = jobs.try_recv().unwrap();
        assert!(
            matches!(loader.poll(&ctx, now + Duration::from_millis(149)),
            Content::Waiting(delay) if *delay == Duration::from_millis(1))
        );
        assert!(matches!(
            loader.poll(&ctx, now + Duration::from_millis(150)),
            Content::Loading
        ));
    }

    fn decoded(image: egui::ColorImage) -> Decoded {
        let bytes = image.pixels.len() as u64 * 16;
        Ok((image, Budget::new(bytes).reserve(bytes).unwrap()))
    }

    fn pixels() -> Decoded {
        decoded(egui::ColorImage::filled([3, 2], egui::Color32::RED))
    }

    #[test]
    fn fast_image_stays_visible_past_the_deadline() {
        let ctx = egui::Context::default();
        let now = Instant::now();
        let (mut loader, jobs) = controlled();
        loader.request("fast.png".into(), now);
        let (_, tx) = jobs.try_recv().unwrap();
        tx.send(pixels()).unwrap();
        assert!(
            matches!(loader.poll(&ctx, now + Duration::from_millis(30)), Content::Image(t) if t.size() == [3, 2])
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
        loader.request("bad.png".into(), now);
        let (_, tx) = jobs.try_recv().unwrap();
        let later = now + Duration::from_secs(1);
        assert!(matches!(loader.poll(&ctx, later), Content::Loading));
        tx.send(Err(LoadError {
            filename: "bad.png".into(),
            reason: "Invalid or corrupt image",
        }))
        .unwrap();
        assert!(matches!(loader.poll(&ctx, later), Content::Error(e) if e.filename == "bad.png"));
    }

    #[test]
    fn only_latest_request_runs_after_an_obsolete_decode() {
        let ctx = egui::Context::default();
        let now = Instant::now();
        let (mut loader, jobs) = controlled();
        loader.request("first.png".into(), now);
        let (_, first_tx) = jobs.try_recv().unwrap();
        let later = now + Duration::from_secs(1);
        loader.request("skipped.png".into(), later);
        loader.request("latest.png".into(), later);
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
        loader.request("first.png".into(), now);
        let (_, tx) = jobs.try_recv().unwrap();
        let budget = Budget::new(96);
        let reservation = budget.reserve(96).unwrap();
        tx.send(Ok((
            egui::ColorImage::filled([3, 2], egui::Color32::RED),
            reservation,
        )))
        .unwrap();
        let Content::Image(texture) = loader.poll(&ctx, now) else {
            panic!()
        };
        let id = texture.id();
        assert!(budget.reserve(49).is_none());
        assert!(budget.reserve(48).is_some());
        loader.request("next.png".into(), now);
        assert!(ctx.tex_manager().read().meta(id).is_none());
        assert!(budget.reserve(96).is_some());
    }

    #[test]
    fn fast_result_ready_before_first_frame_skips_loading() {
        let ctx = egui::Context::default();
        let now = Instant::now();
        let (mut loader, jobs) = controlled();
        loader.request("fast.png".into(), now);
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
        loader.request("folder/wide.png".into(), now);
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
        loader.request("old.png".into(), now);
        let (_, tx) = jobs.try_recv().unwrap();
        loader.request("queued.png".into(), now);
        loader.clear();
        tx.send(pixels()).unwrap();
        assert!(matches!(loader.poll(&ctx, now), Content::Loading));
        assert!(jobs.try_recv().is_err());
        loader.request("new.png".into(), now);
        assert_eq!(jobs.try_recv().unwrap().0, PathBuf::from("new.png"));
    }
}
