use super::{NEXT_ORDER, Session};
use eframe::egui;
use pureviewer::discovery::{Sort, compare_names};
use std::{
    cmp::Reverse,
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc,
    },
    time::{Duration, Instant, SystemTime},
};

type Modified = dyn Fn(&Path) -> Option<SystemTime> + Send + Sync;

fn modified(path: &Path) -> Option<SystemTime> {
    path.metadata().ok()?.modified().ok()
}

/// A stalled read can be superseded, but even replacing the session must
/// not create an unbounded number of workers for inaccessible mounts.
pub struct SortWorkers {
    active: Arc<AtomicUsize>,
    modified: Arc<Modified>,
}

impl Default for SortWorkers {
    fn default() -> Self {
        Self::new(modified)
    }
}

impl SortWorkers {
    pub fn new(read: impl Fn(&Path) -> Option<SystemTime> + Send + Sync + 'static) -> Self {
        Self {
            active: Arc::default(),
            modified: Arc::new(read),
        }
    }

    fn start(
        &self,
        ctx: &egui::Context,
        images: &Arc<Vec<PathBuf>>,
        pending: &mut Pending,
        discovering: bool,
    ) {
        const LIMIT: usize = 2;
        if self
            .active
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
                (n < LIMIT).then_some(n + 1)
            })
            .is_err()
        {
            return;
        }
        let slot = SortSlot {
            active: self.active.clone(),
            repaint: crate::window::Repaint::current(ctx),
            result: Arc::default(),
        };
        let read = self.modified.clone();
        pending.result = Some(slot.result.clone());
        let cancelled = pending.cancelled.clone();
        let sort = pending.sort;
        if discovering {
            let (send, input) = mpsc::sync_channel(2);
            pending.feed = Some(Feed {
                send,
                sent: 0,
                waiting: None,
                changed: BTreeSet::new(),
                revision: 0,
            });
            std::thread::spawn(move || {
                progressive(sort, &cancelled, read.as_ref(), input, &slot);
            });
        } else {
            let images = images.clone();
            std::thread::spawn(move || {
                if let Some(order) = Order::build_with(&images, sort, &cancelled, read.as_ref()) {
                    slot.publish(order);
                }
            });
        }
    }
}

// One snapshot per request, including while input prevents applying it.
// Only a move of the finished vectors is protected by this lock.
#[derive(Default)]
struct Publication {
    latest: Option<Order>,
    finished: bool,
}

struct SortSlot {
    active: Arc<AtomicUsize>,
    repaint: crate::window::Repaint,
    result: Arc<Mutex<Publication>>,
}

impl SortSlot {
    fn publish(&self, order: Order) {
        self.result.lock().unwrap().latest = Some(order);
        self.repaint.request();
    }
}

impl Drop for SortSlot {
    fn drop(&mut self) {
        // A superseded worker has no receiver, but its slot may be needed
        // by the latest request. Release capacity before waking that window.
        self.active.fetch_sub(1, Ordering::Relaxed);
        self.result.lock().unwrap().finished = true;
        self.repaint.request();
    }
}

#[derive(Default)]
pub(super) struct Order {
    pub sort: Sort,
    // These are inverse permutations. Both stay empty in source order.
    sources: Vec<usize>,
    positions: Vec<usize>,
    revision: u64,
}

// Keep comparisons consistent during cancellation. Sort bounded runs with the
// standard library and use the inverse index as scratch for stable merges.
fn stable_sort(
    items: &mut [usize],
    scratch: &mut [usize],
    cancelled: &AtomicBool,
    compare: &impl Fn(usize, usize) -> std::cmp::Ordering,
) -> Option<()> {
    if cancelled.load(Ordering::Relaxed) {
        return None;
    }
    if items.len() <= 1024 {
        items.sort_by(|&a, &b| compare(a, b));
        return Some(());
    }
    let scratch = &mut scratch[..items.len()];
    let (left, right) = items.split_at_mut(items.len() / 2);
    stable_sort(left, scratch, cancelled, compare)?;
    stable_sort(right, scratch, cancelled, compare)?;
    merge(left, right, scratch, cancelled, compare)?;
    items.copy_from_slice(scratch);
    Some(())
}

fn merge(
    left: &[usize],
    right: &[usize],
    output: &mut [usize],
    cancelled: &AtomicBool,
    compare: &impl Fn(usize, usize) -> std::cmp::Ordering,
) -> Option<()> {
    // A trickle of new names need not compare every old filename again.
    if right.len() < left.len() / 16 {
        let mut start = 0;
        for (i, &source) in right.iter().enumerate() {
            if cancelled.load(Ordering::Relaxed) {
                return None;
            }
            let end = start + left[start..].partition_point(|&old| compare(old, source).is_le());
            output[start + i..end + i].copy_from_slice(&left[start..end]);
            output[end + i] = source;
            start = end;
        }
        output[start + right.len()..].copy_from_slice(&left[start..]);
        return Some(());
    }
    let (mut a, mut b) = (0, 0);
    for dest in output.iter_mut() {
        if cancelled.load(Ordering::Relaxed) {
            return None;
        }
        if b == right.len() || a < left.len() && compare(left[a], right[b]).is_le() {
            *dest = left[a];
            a += 1;
        } else {
            *dest = right[b];
            b += 1;
        }
    }
    Some(())
}

impl Order {
    pub fn build(images: &[PathBuf], sort: Sort, cancelled: &AtomicBool) -> Option<Self> {
        Self::build_with(images, sort, cancelled, &modified)
    }

    fn build_with(
        images: &[PathBuf],
        sort: Sort,
        cancelled: &AtomicBool,
        read: &Modified,
    ) -> Option<Self> {
        if sort == Sort::Original {
            return Some(Self::default());
        }
        let mut times = Vec::new();
        if matches!(sort, Sort::Newest | Sort::Oldest) {
            for path in images {
                if cancelled.load(Ordering::Relaxed) {
                    return None;
                }
                times.push(read(path).ok_or(()));
            }
        }
        Self::extend(sort, &[], Vec::new(), images, &times, cancelled)
    }

    fn extend(
        sort: Sort,
        previous: &[usize],
        mut sources: Vec<usize>,
        images: &[PathBuf],
        times: &[Result<SystemTime, ()>],
        cancelled: &AtomicBool,
    ) -> Option<Self> {
        let count = images.len().max(times.len());
        sources.extend(previous.len() + sources.len()..count);
        let mut positions = vec![0; count];
        if sort == Sort::Shuffle {
            fastrand::shuffle(&mut sources);
        } else {
            // Reverse only the available keys. Missing times stay last.
            let compare = |a: usize, b: usize| {
                match sort {
                    Sort::Newest => times[a].map(Reverse).cmp(&times[b].map(Reverse)),
                    Sort::Oldest => times[a].cmp(&times[b]),
                    Sort::Name => compare_names(&images[a], &images[b]),
                    _ => unreachable!(),
                }
                .then_with(|| a.cmp(&b))
            };
            stable_sort(&mut sources, &mut positions, cancelled, &compare)?;
            if !previous.is_empty() {
                merge(previous, &sources, &mut positions, cancelled, &compare)?;
                std::mem::swap(&mut sources, &mut positions);
                positions.resize(count, 0);
            }
        }
        for (index, &source) in sources.iter().enumerate() {
            if cancelled.load(Ordering::Relaxed) {
                return None;
            }
            positions[source] = index;
        }
        Some(Self {
            sort,
            sources,
            positions,
            revision: 0,
        })
    }

    pub fn append_shuffled(&mut self, source: usize) {
        if self.sort == Sort::Shuffle {
            self.positions.push(source);
            self.sources.push(source);
        }
    }

    pub fn source(&self, index: usize) -> usize {
        self.sources.get(index).copied().unwrap_or(index)
    }
}

// Only the worker owns the sort keys. Send a bounded prefix of new paths each
// frame so the source vector remains appendable during discovery.
#[derive(Default)]
struct Batch {
    paths: Vec<PathBuf>,
    changed: Vec<(usize, PathBuf)>,
    revision: u64,
}

struct Feed {
    send: mpsc::SyncSender<Batch>,
    sent: usize,
    waiting: Option<Batch>,
    changed: BTreeSet<usize>,
    revision: u64,
}

impl Feed {
    fn push(&mut self, images: &[PathBuf]) {
        if self.sent == images.len() && self.changed.is_empty() {
            return;
        }
        let batch = self.waiting.take().unwrap_or_else(|| {
            let end = images.len().min(self.sent + super::SORTED_PATHS_PER_FRAME);
            Batch {
                paths: images[self.sent..end].to_vec(),
                changed: self
                    .changed
                    .iter()
                    .map(|&i| (i, images[i].clone()))
                    .collect(),
                revision: self.revision,
            }
        });
        let len = batch.paths.len();
        match self.send.try_send(batch) {
            Ok(()) => {
                self.sent += len;
                self.changed.clear();
            }
            Err(mpsc::TrySendError::Full(batch)) => self.waiting = Some(batch),
            Err(mpsc::TrySendError::Disconnected(_)) => {}
        }
    }
}

fn progressive(
    sort: Sort,
    cancelled: &AtomicBool,
    read: &Modified,
    input: mpsc::Receiver<Batch>,
    slot: &SortSlot,
) -> Option<()> {
    // Double the prefix on fast sources, flush sparse arrivals even when a
    // producer pauses before EOF, and never wait for the next path to repaint.
    const INTERVAL: Duration = Duration::from_millis(100);
    let mut names = Vec::new();
    let mut times = Vec::new();
    let mut previous = Vec::new();
    let mut changed = BTreeSet::new();
    let mut revision = 0;
    let mut last = Instant::now();
    loop {
        let count = names.len().max(times.len());
        let batch = if count == previous.len() && changed.is_empty() {
            Ok(input.recv().ok()?)
        } else {
            input.recv_timeout(INTERVAL.saturating_sub(last.elapsed()))
        };
        let finished = matches!(batch, Err(mpsc::RecvTimeoutError::Disconnected));
        let batch = batch.unwrap_or_default();
        if !batch.paths.is_empty() || !batch.changed.is_empty() {
            slot.repaint.request();
            revision = batch.revision;
        }
        for (source, path) in batch.changed {
            if cancelled.load(Ordering::Relaxed) {
                return None;
            }
            if sort == Sort::Name {
                names[source] = path;
            } else {
                times[source] = read(&path).ok_or(());
            }
            if source < previous.len() {
                changed.insert(source);
            }
        }
        let mut paths = batch.paths.into_iter();
        loop {
            let next = paths.next();
            if let Some(path) = next {
                if cancelled.load(Ordering::Relaxed) {
                    return None;
                }
                if sort == Sort::Name {
                    names.push(path);
                } else {
                    times.push(read(&path).ok_or(()));
                }
            }
            let count = names.len().max(times.len());
            if (count > previous.len() || !changed.is_empty())
                && (finished || count >= 2 * previous.len().max(1) || last.elapsed() >= INTERVAL)
            {
                // Merge changed sources alongside the new suffix. Keep the
                // original source index as the tie-breaker for equal keys.
                if !changed.is_empty() {
                    previous.retain(|source| !changed.contains(source));
                }
                let updates = std::mem::take(&mut changed).into_iter().collect();
                let mut order = Order::extend(sort, &previous, updates, &names, &times, cancelled)?;
                order.revision = revision;
                previous.clone_from(&order.sources);
                slot.publish(order);
                last = Instant::now();
            }
            if paths.len() == 0 {
                break;
            }
        }
        if finished {
            return Some(());
        }
    }
}

pub enum SortUpdate {
    Changed,
    Extended,
}

pub(super) struct Pending {
    sort: Sort,
    visible_at_request: usize,
    started: Instant,
    cancelled: Arc<AtomicBool>,
    result: Option<Arc<Mutex<Publication>>>,
    feed: Option<Feed>,
}

impl Drop for Pending {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

impl Session {
    pub(super) fn refresh_key(&mut self, source: usize) {
        if let Some(feed) = self
            .pending
            .as_mut()
            .and_then(|pending| pending.feed.as_mut())
        {
            feed.waiting = None;
            if source < feed.sent && feed.changed.insert(source) {
                feed.revision += 1;
            }
        }
    }

    pub fn position_of(&self, (session, source): (u64, usize)) -> Option<usize> {
        (session == self.session_id && source < self.len())
            .then(|| self.order.positions.get(source).copied().unwrap_or(source))
    }

    pub fn sort(&self) -> Sort {
        self.pending.as_ref().map_or(self.order.sort, |p| p.sort)
    }

    pub fn pending_since(&self) -> Option<Instant> {
        self.pending
            .as_ref()
            .filter(|p| p.sort != self.order.sort || p.sort == Sort::Shuffle)
            .map(|p| p.started)
    }

    pub fn choose_sort(
        &mut self,
        sort: Sort,
        writer: &mut crate::preference_writer::PreferenceWriter<Sort>,
    ) {
        // An explicit choice also saves a launch-only override, even when it is already checked.
        if self.directory {
            writer.save(sort);
        }
        if self.sort() != sort {
            self.request_sort(sort);
        }
    }

    pub fn start_progressive(&mut self, sort: Sort) {
        // A singleton is already ordered, even if its metadata or the next
        // directory entry stalls. Include it when computing subsequent ranks.
        self.request_sort(sort);
        self.order = Order {
            sort,
            sources: vec![0],
            positions: vec![0],
            revision: 0,
        };
    }

    pub fn request_sort(&mut self, sort: Sort) {
        // Returning to a progressive order can require a new worker even if
        // the last published prefix still uses that method.
        if sort == self.order.sort
            && sort != Sort::Shuffle
            && (sort == Sort::Original || self.pending.is_none())
        {
            self.pending = None;
            return;
        }
        self.pending = Some(Pending {
            sort,
            visible_at_request: self.len(),
            started: Instant::now(),
            cancelled: Arc::default(),
            result: None,
            feed: None,
        });
    }

    pub fn len(&self) -> usize {
        if self.order.sort != Sort::Original {
            return self.order.sources.len();
        }
        // Keep newly arrived paths in the source vector until the first
        // sorted prefix covers what was on screen at the menu choice. Otherwise
        // a continuous producer can move the target ahead of every result.
        match &self.pending {
            Some(p) if p.sort != Sort::Shuffle => p.visible_at_request,
            _ => self.images.len(),
        }
    }

    pub fn extending(&self) -> bool {
        self.len() < self.images.len()
    }

    pub fn poll_order(
        &mut self,
        ctx: &egui::Context,
        discovering: bool,
        workers: &SortWorkers,
        hold: bool,
    ) -> Option<SortUpdate> {
        let previous = self.order_id;
        self.poll_sort(ctx, discovering, true, workers, hold)
            .then_some({
                if self.order_id == previous {
                    SortUpdate::Extended
                } else {
                    SortUpdate::Changed
                }
            })
    }

    #[cfg(test)]
    pub fn update_sort(
        &mut self,
        ctx: &egui::Context,
        discovering: bool,
        workers: &SortWorkers,
    ) -> bool {
        self.poll_sort(ctx, discovering, true, workers, false)
    }

    pub fn poll_initial_sort(&mut self, ctx: &egui::Context, workers: &SortWorkers) -> bool {
        self.poll_sort(ctx, false, false, workers, false)
    }

    fn poll_sort(
        &mut self,
        ctx: &egui::Context,
        discovering: bool,
        keep_current: bool,
        workers: &SortWorkers,
        hold: bool,
    ) -> bool {
        let visible = self.len();
        let live = self.live_names.is_some() && self.sort() != Sort::Shuffle;
        let Some(pending) = &mut self.pending else {
            return false;
        };
        if let Some(feed) = &mut pending.feed {
            feed.push(&self.images);
            if !discovering && !live && feed.sent == self.images.len() {
                pending.feed = None;
                if visible == self.images.len() && pending.sort == self.order.sort {
                    self.pending = None;
                    return false;
                }
            }
        }
        if hold {
            // A live feed stays open even when the displayed order is complete.
            // The watcher will wake the viewer for the next arrival.
            if !live
                || pending.sort != self.order.sort
                || visible < self.images.len()
                || pending
                    .feed
                    .as_ref()
                    .is_some_and(|feed| self.order.revision < feed.revision)
            {
                ctx.request_repaint_after(Duration::from_millis(80));
            }
            return false;
        }
        let mut order = if pending.sort == Sort::Original {
            Order::default()
        } else if discovering && pending.sort == Sort::Shuffle {
            return false;
        } else if let Some(result) = &pending.result {
            let (latest, finished) = {
                let Ok(mut result) = result.try_lock() else {
                    return false;
                };
                (result.latest.take(), result.finished)
            };
            match latest {
                Some(order)
                    if order.sources.len() < visible
                        || pending
                            .feed
                            .as_ref()
                            .is_some_and(|feed| order.revision < feed.revision) =>
                {
                    return false;
                }
                Some(order) => order,
                None if !finished => return false,
                None => {
                    self.pending = None;
                    eprintln!("Could not sort images");
                    return false;
                }
            }
        } else {
            workers.start(
                ctx,
                &self.images,
                pending,
                discovering
                    || live
                    || (visible < self.images.len() && pending.sort != Sort::Shuffle),
            );
            if let Some(feed) = &mut pending.feed {
                feed.push(&self.images);
            }
            return false;
        };
        // The user may have moved to another occurrence while the worker was sorting.
        if keep_current {
            let source = self.order.source(self.index);
            self.index = order.positions.get(source).copied().unwrap_or(source);
            if order.sort == Sort::Shuffle {
                order.sources.swap(0, self.index);
                order.positions.swap(source, order.sources[self.index]);
                self.index = 0;
            }
        }
        if order.sort != self.order.sort || order.sort == Sort::Shuffle {
            self.order_id = NEXT_ORDER.fetch_add(1, Ordering::Relaxed);
        }
        if order.sort == Sort::Original
            || !discovering && !live && order.sources.len() == self.images.len()
        {
            self.pending = None;
        }
        self.order = order;
        true
    }
}
