use super::{NEXT_ORDER, Session};
use eframe::egui;
use pureviewer::discovery::{Sort, compare_names};
use std::{
    cmp::Reverse,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc,
    },
    time::{Instant, SystemTime},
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

    fn start(&self, ctx: &egui::Context, images: Arc<Vec<PathBuf>>, pending: &mut Pending) {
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
        let slot = SortSlot(self.active.clone(), crate::window::Repaint::current(ctx));
        let read = self.modified.clone();
        let (sender, receiver) = mpsc::channel();
        pending.result = Some(receiver);
        let cancelled = pending.cancelled.clone();
        let sort = pending.sort;
        std::thread::spawn(move || {
            let _slot = slot;
            if let Some(order) = Order::build_with(&images, sort, &cancelled, read.as_ref()) {
                let _ = sender.send(order);
            }
        });
    }
}

struct SortSlot(Arc<AtomicUsize>, crate::window::Repaint);

impl Drop for SortSlot {
    fn drop(&mut self) {
        // A superseded worker has no receiver, but its slot may be needed
        // by the latest request. Release capacity before waking that window.
        self.0.fetch_sub(1, Ordering::Relaxed);
        self.1.request();
    }
}

#[derive(Default)]
pub(super) struct Order {
    pub sort: Sort,
    // These are inverse permutations. Both stay empty in source order.
    sources: Vec<usize>,
    positions: Vec<usize>,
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
    let (mut a, mut b) = (0, 0);
    for dest in scratch.iter_mut() {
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
    items.copy_from_slice(scratch);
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
        let mut sources: Vec<_> = (0..images.len()).collect();
        let mut positions = vec![0; sources.len()];
        match sort {
            Sort::Newest | Sort::Oldest => {
                let mut times = Vec::with_capacity(images.len());
                for path in images {
                    if cancelled.load(Ordering::Relaxed) {
                        return None;
                    }
                    times.push(read(path).ok_or(()));
                }
                // Reverse only the available keys. Missing times stay last.
                stable_sort(&mut sources, &mut positions, cancelled, &|a, b| {
                    if sort == Sort::Newest {
                        times[a].map(Reverse).cmp(&times[b].map(Reverse))
                    } else {
                        times[a].cmp(&times[b])
                    }
                })?;
            }
            Sort::Name => stable_sort(&mut sources, &mut positions, cancelled, &|a, b| {
                compare_names(&images[a], &images[b])
            })?,
            Sort::Shuffle => fastrand::shuffle(&mut sources),
            Sort::Original => unreachable!(),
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
        })
    }

    pub fn source(&self, index: usize) -> usize {
        self.sources.get(index).copied().unwrap_or(index)
    }
}

pub(super) struct Pending {
    sort: Sort,
    started: Instant,
    cancelled: Arc<AtomicBool>,
    result: Option<mpsc::Receiver<Order>>,
}

impl Drop for Pending {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

impl Session {
    pub fn sort(&self) -> Sort {
        self.pending.as_ref().map_or(self.order.sort, |p| p.sort)
    }

    pub fn pending_since(&self) -> Option<Instant> {
        self.pending.as_ref().map(|p| p.started)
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

    pub fn request_sort(&mut self, sort: Sort) {
        if sort == self.order.sort && sort != Sort::Shuffle {
            self.pending = None;
            return;
        }
        self.pending = Some(Pending {
            sort,
            started: Instant::now(),
            cancelled: Arc::default(),
            result: None,
        });
    }

    pub fn update_sort(
        &mut self,
        ctx: &egui::Context,
        discovering: bool,
        workers: &SortWorkers,
    ) -> bool {
        self.poll_sort(ctx, discovering, true, workers)
    }

    pub fn poll_initial_sort(&mut self, ctx: &egui::Context, workers: &SortWorkers) -> bool {
        self.poll_sort(ctx, false, false, workers)
    }

    fn poll_sort(
        &mut self,
        ctx: &egui::Context,
        discovering: bool,
        keep_current: bool,
        workers: &SortWorkers,
    ) -> bool {
        let Some(pending) = &mut self.pending else {
            return false;
        };
        let mut order = if pending.sort == Sort::Original {
            Order::default()
        } else if discovering {
            return false;
        } else if let Some(result) = &pending.result {
            match result.try_recv() {
                Ok(order) => order,
                Err(mpsc::TryRecvError::Empty) => return false,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.pending = None;
                    eprintln!("Could not sort images");
                    return false;
                }
            }
        } else {
            workers.start(ctx, self.images.clone(), pending);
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
        self.order = order;
        self.order_id = NEXT_ORDER.fetch_add(1, Ordering::Relaxed);
        self.pending = None;
        true
    }
}
