use super::{NEXT_ORDER, Session};
use eframe::egui;
use pureviewer::discovery::{Sort, compare_names};
use std::{
    cmp::Reverse,
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
};
use std::{
    sync::{Arc, mpsc},
    time::Instant,
};

#[derive(Default)]
pub(super) struct Order {
    pub sort: Sort,
    // These are inverse permutations. Both stay empty in source order.
    sources: Vec<usize>,
    positions: Vec<usize>,
}

impl Order {
    pub fn build(images: &[PathBuf], sort: Sort, cancelled: &AtomicBool) -> Self {
        let modified = |&index: &usize| {
            if cancelled.load(Ordering::Relaxed) {
                return Err(());
            }
            images[index]
                .metadata()
                .and_then(|m| m.modified())
                .map_err(|_| ())
        };
        if sort == Sort::Original {
            return Self::default();
        }
        let mut sources: Vec<_> = (0..images.len()).collect();
        match sort {
            Sort::Newest => sources.sort_by_cached_key(|index| modified(index).map(Reverse)),
            Sort::Oldest => sources.sort_by_cached_key(modified),
            Sort::Name => sources.sort_by(|&a, &b| compare_names(&images[a], &images[b])),
            Sort::Shuffle => fastrand::shuffle(&mut sources),
            Sort::Original => unreachable!(),
        }
        let mut positions = vec![0; sources.len()];
        for (index, &source) in sources.iter().enumerate() {
            positions[source] = index;
        }
        Self {
            sort,
            sources,
            positions,
        }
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

    pub fn choose_sort(&mut self, sort: Sort) {
        // An explicit choice also saves a launch-only override, even when it is already checked.
        if let Some(store) = &self.directory_store
            && let Err(error) = store.set_directory_sort(sort)
        {
            eprintln!("Cannot save directory order: {error}");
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

    pub fn update_sort(&mut self, ctx: &egui::Context, discovering: bool) -> bool {
        self.poll_sort(ctx, discovering, true)
    }

    pub fn poll_initial_sort(&mut self, ctx: &egui::Context) -> bool {
        self.poll_sort(ctx, false, false)
    }

    fn poll_sort(&mut self, ctx: &egui::Context, discovering: bool, keep_current: bool) -> bool {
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
            let (sender, receiver) = mpsc::channel();
            pending.result = Some(receiver);
            let repaint = crate::window::Repaint::current(ctx);
            let cancelled = pending.cancelled.clone();
            let sort = pending.sort;
            let images = self.images.clone();
            std::thread::spawn(move || {
                let order = Order::build(&images, sort, &cancelled);
                if sender.send(order).is_ok() {
                    repaint.request();
                }
            });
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
