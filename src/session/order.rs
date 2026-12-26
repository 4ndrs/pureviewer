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
        removed: &Gaps,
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
            dates: pending.dates.clone(),
            names: pending.names.clone(),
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
            let removed = removed.0.clone();
            std::thread::spawn(move || {
                if let Some(mut order) =
                    Order::build_with(&images, sort, &cancelled, read.as_ref(), false, Some(&slot))
                {
                    order.hide_removed(removed.into_iter());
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
    dates: Arc<AtomicUsize>,
    names: Arc<NameCounts>,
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

// A removal must not renumber later occurrences or rebuild a large
// permutation on the UI thread. Store just the holes in each ordering.
#[derive(Default)]
pub(super) struct Gaps(Vec<usize>);

impl Gaps {
    pub fn len(&self) -> usize {
        self.0.len()
    }

    fn insert(&mut self, raw: usize) {
        let at = self.0.partition_point(|&gap| gap < raw);
        self.0.insert(at, raw);
    }

    fn before(&self, raw: usize) -> usize {
        self.0.partition_point(|&gap| gap < raw)
    }

    fn expand(&self, visible: usize) -> usize {
        // gap - index is the number of visible items before each hole.
        let (mut lo, mut hi) = (0, self.len());
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            if self.0[mid] - mid <= visible {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        visible + lo
    }
}

// Initial sources are consecutive within each argument. Track just the
// boundaries and any later runs, so inserting into an earlier folder
// never renumbers occurrences or copies the entire collection.
#[derive(Clone, Copy)]
struct Run {
    segment: usize,
    sequence: usize,
    start: usize,
    first: usize,
    len: usize,
    // Repeated roots append one source per argument for each arriving file.
    // Within each group, adjacent entries are that many source slots apart.
    stride: usize,
}

#[derive(Default)]
pub(super) struct Original {
    runs: Vec<Run>,
    hidden: Gaps,
    next: usize,
}

impl Original {
    pub fn insert(&mut self, segment: usize, source: usize) -> (usize, usize) {
        self.insert_arrival(segment, source, 1)
    }

    pub fn insert_arrival(
        &mut self,
        segment: usize,
        source: usize,
        stride: usize,
    ) -> (usize, usize) {
        let sequence = self.next;
        self.next += 1;
        let at = self.runs.partition_point(|run| run.segment <= segment);
        let start = if at == 0 {
            0
        } else {
            let last = &self.runs[at - 1];
            last.start + last.len
        };
        for later in &mut self.runs[at..] {
            later.start += 1;
        }
        let shifted = self.hidden.before(start);
        for gap in &mut self.hidden.0[shifted..] {
            *gap += 1;
        }
        if at > 0
            && let Some(last) = self.runs.get_mut(at - 1)
            && last.segment == segment
            && last.stride == stride
            && last.first + last.len * stride == source
            && last.sequence + last.len * stride == sequence
        {
            last.len += 1;
        } else {
            self.runs.insert(
                at,
                Run {
                    segment,
                    sequence,
                    start,
                    first: source,
                    len: 1,
                    stride,
                },
            );
        }
        (segment, sequence)
    }

    // A confirmed move between two unambiguous roots keeps its occurrence
    // but enters the destination as a new arrival, including for sort ties.
    pub fn transfer(
        &mut self,
        key: (usize, usize),
        destination: usize,
        source: usize,
    ) -> (usize, usize) {
        let raw = self.position(key);
        let at = self.runs.partition_point(|run| run.start <= raw) - 1;
        let run = self.runs.remove(at);
        let left = raw - run.start;
        for later in &mut self.runs[at..] {
            later.start -= 1;
        }
        let shifted = self.hidden.before(raw);
        for gap in &mut self.hidden.0[shifted..] {
            *gap -= 1;
        }
        if left + 1 < run.len {
            self.runs.insert(
                at,
                Run {
                    start: raw,
                    first: source + run.stride,
                    sequence: key.1 + run.stride,
                    len: run.len - left - 1,
                    ..run
                },
            );
        }
        if left > 0 {
            self.runs.insert(at, Run { len: left, ..run });
        }
        self.insert(destination, source)
    }

    fn source(&self, raw: usize) -> usize {
        let end = self.runs.partition_point(|run| run.start <= raw);
        let run = &self.runs[end - 1];
        run.first + (raw - run.start) * run.stride
    }

    fn position(&self, key: (usize, usize)) -> usize {
        let end = self
            .runs
            .partition_point(|run| (run.segment, run.sequence) <= key);
        let run = &self.runs[end - 1];
        run.start + (key.1 - run.sequence) / run.stride
    }
}

#[derive(Default)]
pub(super) struct Order {
    pub sort: Sort,
    // Date keys seed buffered launches and let a refresh compare offscreen
    // entries without invalidating every occurrence. Changes clear one key.
    pub(super) known_times: Vec<Option<Result<SystemTime, ()>>>,
    // These are inverse permutations. Both stay empty in source order.
    sources: Vec<usize>,
    positions: Vec<usize>,
    hidden: Gaps,
    revision: u64,
}

// A request owns its counters. Only the worker writes them, never from
// the comparator. The UI samples them independently of worker wakeups.
#[derive(Default)]
struct NameCounts {
    sorted: AtomicUsize,
    merged: AtomicUsize,
}

#[derive(Clone, Copy)]
struct Runs<'a> {
    counts: &'a NameCounts,
    offset: usize,
    total: usize,
}

// Keep comparisons consistent during cancellation. Sort bounded runs with the
// standard library and use the inverse index as scratch for stable merges.
fn stable_sort(
    items: &mut [usize],
    scratch: &mut [usize],
    cancelled: &AtomicBool,
    compare: &impl Fn(usize, usize) -> std::cmp::Ordering,
    runs: Option<Runs<'_>>,
) -> Option<()> {
    if cancelled.load(Ordering::Relaxed) {
        return None;
    }
    if items.len() <= 1024 {
        items.sort_by(|&a, &b| compare(a, b));
        if let Some(runs) = runs {
            // Live updates sort changed entries alongside the new suffix.
            // Advancing the raw prefix counts each occurrence only once.
            runs.counts
                .sorted
                .fetch_max(runs.offset + items.len(), Ordering::Relaxed);
        }
        return Some(());
    }
    let scratch = &mut scratch[..items.len()];
    let (left, right) = items.split_at_mut(items.len() / 2);
    stable_sort(left, scratch, cancelled, compare, runs)?;
    stable_sort(
        right,
        scratch,
        cancelled,
        compare,
        runs.map(|r| Runs {
            offset: r.offset + left.len(),
            ..r
        }),
    )?;
    let final_pass = runs
        .filter(|r| r.total == scratch.len())
        .map(|r| &r.counts.merged);
    merge(left, right, scratch, cancelled, compare, final_pass)?;
    items.copy_from_slice(scratch);
    Some(())
}

fn merge(
    left: &[usize],
    right: &[usize],
    output: &mut [usize],
    cancelled: &AtomicBool,
    compare: &impl Fn(usize, usize) -> std::cmp::Ordering,
    progress: Option<&AtomicUsize>,
) -> Option<()> {
    // A trickle of new names need not compare every old filename again.
    if right.len() < left.len() / 16 {
        let mut start = 0;
        let mut reported = 0;
        for (i, &source) in right.iter().enumerate() {
            if cancelled.load(Ordering::Relaxed) {
                return None;
            }
            let end = start + left[start..].partition_point(|&old| compare(old, source).is_le());
            output[start + i..end + i].copy_from_slice(&left[start..end]);
            output[end + i] = source;
            start = end;
            if let Some(progress) = progress
                && end + i + 1 - reported >= 4096
            {
                reported = end + i + 1;
                progress.store(reported, Ordering::Relaxed);
            }
        }
        output[start + right.len()..].copy_from_slice(&left[start..]);
        if let Some(progress) = progress {
            progress.store(output.len(), Ordering::Relaxed);
        }
        return Some(());
    }
    let (mut a, mut b) = (0, 0);
    for (index, chunk) in output.chunks_mut(4096).enumerate() {
        for dest in chunk.iter_mut() {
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
        if let Some(progress) = progress {
            progress.store(index * 4096 + chunk.len(), Ordering::Relaxed);
        }
    }
    Some(())
}

impl Order {
    pub fn build(
        images: &[PathBuf],
        sort: Sort,
        cancelled: &AtomicBool,
        live: bool,
    ) -> Option<Self> {
        Self::build_with(images, sort, cancelled, &modified, live, None)
    }

    fn build_with(
        images: &[PathBuf],
        sort: Sort,
        cancelled: &AtomicBool,
        read: &Modified,
        live: bool,
        slot: Option<&SortSlot>,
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
                if let Some(slot) = slot {
                    slot.dates.store(times.len(), Ordering::Relaxed);
                }
            }
        }
        let mut order = Self::extend(
            sort,
            &[],
            Vec::new(),
            images,
            &times,
            &[],
            (cancelled, slot),
        )?;
        if live {
            order.known_times = times.into_iter().map(Some).collect();
        }
        Some(order)
    }

    fn extend(
        sort: Sort,
        previous: &[usize],
        mut sources: Vec<usize>,
        images: &[PathBuf],
        times: &[Result<SystemTime, ()>],
        segments: &[(usize, usize)],
        (cancelled, slot): (&AtomicBool, Option<&SortSlot>),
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
                .then_with(|| segments.get(a).cmp(&segments.get(b)))
                .then_with(|| a.cmp(&b))
            };
            let runs = slot.filter(|_| sort == Sort::Name).map(|slot| {
                slot.names.merged.store(0, Ordering::Relaxed);
                Runs {
                    counts: &slot.names,
                    offset: previous.len(),
                    total: count,
                }
            });
            stable_sort(&mut sources, &mut positions, cancelled, &compare, runs)?;
            if !previous.is_empty() {
                merge(
                    previous,
                    &sources,
                    &mut positions,
                    cancelled,
                    &compare,
                    runs.map(|r| &r.counts.merged),
                )?;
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
            known_times: Vec::new(),
            sources,
            positions,
            hidden: Default::default(),
            revision: 0,
        })
    }

    pub fn append_shuffled(&mut self, source: usize) {
        if self.sort == Sort::Shuffle {
            self.positions.push(source);
            self.sources.push(source);
        }
    }

    fn hide_removed(&mut self, removed: impl Iterator<Item = usize>) {
        self.hidden
            .0
            .extend(removed.map(|source| self.positions[source]));
        self.hidden.0.sort_unstable();
    }
}

// Only the worker reads sort keys. Send a bounded prefix of new paths each
// frame so the source vector remains appendable during discovery.
struct Entry {
    path: PathBuf,
    segment: Option<(usize, usize)>,
    deleted: bool,
    time: Option<Result<SystemTime, ()>>,
}

#[derive(Default)]
struct Batch {
    live: bool,
    paths: Vec<Entry>,
    changed: Vec<(usize, Entry)>,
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
    fn push(
        &mut self,
        images: &[PathBuf],
        segments: &[(usize, usize)],
        removed: &Gaps,
        order: &Order,
        live: bool,
    ) {
        if self.sent == images.len() && self.changed.is_empty() {
            return;
        }
        let batch = self.waiting.take().unwrap_or_else(|| {
            let end = images.len().min(self.sent + super::SORTED_PATHS_PER_FRAME);
            let entry = |i: usize| Entry {
                path: images[i].clone(),
                segment: segments.get(i).copied(),
                deleted: removed.0.binary_search(&i).is_ok(),
                time: order.known_times.get(i).copied().flatten(),
            };
            Batch {
                live,
                paths: (self.sent..end).map(entry).collect(),
                changed: self.changed.iter().map(|&i| (i, entry(i))).collect(),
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
    let mut segments = Vec::new();
    let mut times = Vec::new();
    let mut previous = Vec::new();
    let mut changed = BTreeSet::new();
    let mut revision = 0;
    let mut live = false;
    let mut removed = Vec::new();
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
        live |= batch.live;
        if !batch.paths.is_empty() || !batch.changed.is_empty() {
            slot.repaint.request();
            revision = batch.revision;
        }
        for (
            source,
            Entry {
                path,
                segment,
                deleted,
                time,
            },
        ) in batch.changed
        {
            if cancelled.load(Ordering::Relaxed) {
                return None;
            }
            if let Some(segment) = segment {
                if segments.is_empty() {
                    segments.extend((0..count).map(|i| (0, i)));
                }
                segments[source] = segment;
            }
            if deleted {
                removed.push(source);
            }
            if sort == Sort::Name {
                names[source] = path;
            } else {
                times[source] = if deleted {
                    Err(())
                } else {
                    time.unwrap_or_else(|| read(&path).ok_or(()))
                };
            }
            if source < previous.len() {
                changed.insert(source);
            }
        }
        let mut paths = batch.paths.into_iter();
        loop {
            let next = paths.next();
            if let Some(Entry {
                path,
                segment,
                deleted,
                time,
            }) = next
            {
                if cancelled.load(Ordering::Relaxed) {
                    return None;
                }
                if let Some(segment) = segment {
                    if segments.is_empty() {
                        segments.extend((0..names.len().max(times.len())).map(|i| (0, i)));
                    }
                    segments.push(segment);
                }
                if deleted {
                    removed.push(names.len().max(times.len()));
                }
                if sort == Sort::Name {
                    names.push(path);
                } else {
                    times.push(if deleted {
                        Err(())
                    } else {
                        time.unwrap_or_else(|| read(&path).ok_or(()))
                    });
                    slot.dates.store(times.len(), Ordering::Relaxed);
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
                let mut order = Order::extend(
                    sort,
                    &previous,
                    updates,
                    &names,
                    &times,
                    &segments,
                    (cancelled, Some(slot)),
                )?;
                order.revision = revision;
                if live {
                    order.known_times = times.iter().copied().map(Some).collect();
                }
                order.hide_removed(removed.iter().copied());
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

pub enum SortProgress {
    ReadingDates(usize, usize),
    SortingNames(usize, usize),
    Merging(usize, usize),
    Sorting,
    Shuffling(usize),
}

pub enum SortUpdate {
    Changed,
    Reordered,
    Extended,
}

pub(super) struct Pending {
    sort: Sort,
    visible_at_request: usize,
    // A feed may outlive the manual request that started it.
    started: Option<Instant>,
    dates: Arc<AtomicUsize>,
    names: Arc<NameCounts>,
    sample: Option<(f64, usize, usize)>,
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
    pub(super) fn keys_backlogged(&self) -> bool {
        // Bound path cloning and let a continuous stream of rewrites
        // yield to an up-to-date publication before accepting more.
        self.pending
            .as_ref()
            .and_then(|pending| pending.feed.as_ref())
            .is_some_and(|feed| {
                feed.changed.len() >= super::SORTED_PATHS_PER_FRAME
                    || feed.revision.saturating_sub(self.order.revision)
                        >= super::SORTED_PATHS_PER_FRAME as u64
            })
    }

    pub(super) fn refresh_key(&mut self, source: usize) {
        if let Some(time) = self.order.known_times.get_mut(source) {
            *time = None;
        }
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

    pub(super) fn segmented_original(&self, sort: Sort) -> bool {
        sort == Sort::Original && !self.segments.is_empty()
    }

    fn gaps(&self) -> &Gaps {
        if self.segmented_original(self.order.sort) {
            &self.original.hidden
        } else if self.order.sort == Sort::Original {
            &self.removed
        } else {
            &self.order.hidden
        }
    }

    pub(super) fn source(&self, index: usize) -> usize {
        let raw = self.gaps().expand(index);
        if self.segmented_original(self.order.sort) {
            self.original.source(raw)
        } else {
            self.order.sources.get(raw).copied().unwrap_or(raw)
        }
    }

    pub fn position_of(&self, (session, source): (u64, usize)) -> Option<usize> {
        if session != self.session_id
            || source >= self.raw_len()
            || self.removed.0.binary_search(&source).is_ok()
        {
            return None;
        }
        let raw = if self.segmented_original(self.order.sort) {
            self.original.position(self.segments[source])
        } else {
            self.order.positions.get(source).copied().unwrap_or(source)
        };
        Some(raw - self.gaps().before(raw))
    }

    pub(super) fn hide(&mut self, source: usize) {
        self.removed.insert(source);
        if let Some(&segment) = self.segments.get(source) {
            self.original.hidden.insert(self.original.position(segment));
        }
        if let Some(&raw) = self.order.positions.get(source) {
            self.order.hidden.insert(raw);
        }
        self.refresh_key(source);
        if self.len() == 0 && self.images.len() > self.removed.len() {
            // The only published item vanished while another sort key is
            // blocked. Keep the remaining paths usable in source order.
            self.order = Order::default();
            if let Some(pending) = &mut self.pending {
                pending.visible_at_request = self.images.len();
            }
        }
    }

    pub fn sort(&self) -> Sort {
        self.pending.as_ref().map_or(self.order.sort, |p| p.sort)
    }

    pub fn pending_since(&self) -> Option<Instant> {
        self.pending.as_ref().and_then(|p| p.started)
    }

    pub fn sort_progress(&mut self, ctx: &egui::Context) -> Option<SortProgress> {
        let total = self.discovered_len();
        let pending = self.pending.as_mut()?;
        if pending.sort == Sort::Shuffle {
            return Some(SortProgress::Shuffling(total));
        }
        // Sample on the UI clock even when input is driving faster repaints.
        let now = ctx.input(|i| i.time);
        let (next, end, merged) = match pending.sample {
            Some(sample) if now < sample.0 => sample,
            _ => {
                let sample = match pending.sort {
                    Sort::Name => (
                        now + 0.1,
                        pending.names.sorted.load(Ordering::Relaxed),
                        pending.names.merged.load(Ordering::Relaxed),
                    ),
                    Sort::Newest | Sort::Oldest => {
                        (now + 0.1, pending.dates.load(Ordering::Relaxed), 0)
                    }
                    _ => return None,
                };
                pending.sample = Some(sample);
                sample
            }
        };
        // Both workers count raw slots, including retired paths and errors.
        let done = end
            - self.removed.before(end)
            - self
                .unreadable_directories
                .partition_point(|(source, _)| *source < end);
        ctx.request_repaint_after(Duration::from_secs_f64(next - now));
        Some(if done < total {
            if pending.sort == Sort::Name {
                SortProgress::SortingNames(done, total)
            } else {
                SortProgress::ReadingDates(done, total)
            }
        } else if merged > 0 && merged < total && total == self.images.len() {
            // Merge offsets refer to output positions. With retired slots or
            // directory errors they no longer describe visible image counts.
            SortProgress::Merging(merged, total)
        } else {
            SortProgress::Sorting
        })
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
        self.queue_sort(sort, (sort == Sort::Shuffle).then(Instant::now));
        self.order = Order {
            sort,
            known_times: Vec::new(),
            sources: vec![0],
            positions: vec![0],
            hidden: Default::default(),
            revision: 0,
        };
    }

    // A live feed waits indefinitely for the next arrival. Release that
    // worker while retaining the published order and any manual request.
    pub fn suspend_sort(&mut self) {
        if let Some(pending) = &self.pending
            && pending.feed.is_some()
        {
            self.queue_sort(pending.sort, pending.started);
        }
    }

    pub fn request_sort(&mut self, sort: Sort) {
        // Returning to a progressive order can require a new worker even if
        // the last published prefix still uses that method.
        if sort == self.order.sort
            && sort != Sort::Shuffle
            && (sort == Sort::Original || self.pending.is_none() && self.live.is_none())
        {
            self.pending = None;
            return;
        }
        self.queue_sort(sort, Some(Instant::now()));
    }

    pub(super) fn queue_sort(&mut self, sort: Sort, started: Option<Instant>) {
        self.pending = Some(Pending {
            sort,
            visible_at_request: self.raw_len(),
            started,
            dates: Arc::default(),
            names: Arc::default(),
            sample: None,
            cancelled: Arc::default(),
            result: None,
            feed: None,
        });
    }

    pub fn len(&self) -> usize {
        let end = self.raw_len();
        end - self.gaps().before(end)
    }

    pub(super) fn raw_len(&self) -> usize {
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
        self.len() < self.images.len() - self.removed.len()
    }

    pub fn poll_order(
        &mut self,
        ctx: &egui::Context,
        discovering: bool,
        workers: &SortWorkers,
        hold: bool,
    ) -> Option<SortUpdate> {
        let previous = self.order_id;
        let count = self.len();
        self.poll_sort(ctx, discovering, true, workers, hold)
            .then_some(if self.order_id != previous {
                SortUpdate::Changed
            } else if self.len() > count {
                SortUpdate::Extended
            } else {
                SortUpdate::Reordered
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
        let visible = self.raw_len();
        let live = self.live.is_some() && self.sort() != Sort::Shuffle;
        let Some(pending) = &mut self.pending else {
            return false;
        };
        if let Some(feed) = &mut pending.feed {
            feed.push(
                &self.images,
                &self.segments,
                &self.removed,
                &self.order,
                live,
            );
            if !discovering && !live && feed.sent == self.images.len() {
                pending.feed = None;
                if visible == self.images.len()
                    && pending.sort == self.order.sort
                    && pending.started.is_none()
                {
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
                || pending.started.is_some()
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
                &self.removed,
            );
            if let Some(feed) = &mut pending.feed {
                feed.push(
                    &self.images,
                    &self.segments,
                    &self.removed,
                    &self.order,
                    live,
                );
            }
            return false;
        };
        // The user may have moved to another occurrence while the worker was sorting.
        if keep_current {
            let source = self.source(self.index);
            let raw = order.positions.get(source).copied().unwrap_or(source);
            if order.sort == Sort::Shuffle {
                let first = order.hidden.expand(0);
                order.positions.swap(source, order.sources[first]);
                order.sources.swap(first, raw);
                self.index = 0;
            } else if self.segmented_original(order.sort) {
                let position = self.original.position(self.segments[source]);
                self.index = position - self.original.hidden.before(position);
            } else if order.sort == Sort::Original {
                self.index = raw - self.removed.before(raw);
            } else {
                self.index = raw - order.hidden.before(raw);
            }
        }
        // Returning to the displayed method can still change dates and pixels.
        // Only the first publication of a manual request resets the grid.
        if self.pending_since().is_some() || order.sort != self.order.sort {
            self.order_id = NEXT_ORDER.fetch_add(1, Ordering::Relaxed);
        }
        if order.sort == Sort::Original
            || !discovering && !live && order.sources.len() == self.images.len()
        {
            self.pending = None;
        } else if let Some(pending) = &mut self.pending {
            pending.started = None;
        }
        self.order = order;
        self.reorder_matches();
        true
    }
}
