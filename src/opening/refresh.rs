use super::*;
use crate::loading::SourceVersion;
use crate::session::KnownImage;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    ffi::OsString,
    os::unix::fs::MetadataExt,
    path::Path,
};

// A blocked share must not occupy the only worker. Replaced requests keep
// their slots until any outstanding filesystem calls have returned.
const MAX_ACTIVE: usize = 2;
const MAX_WORKERS: usize = 4;
const PAGE: usize = 2048;

#[derive(Default)]
pub(super) struct Cached {
    roots: Roots,
    versions: HashMap<PathBuf, Option<SourceVersion>>,
}

impl Cached {
    pub fn new(
        roots: Roots,
        sources: impl Iterator<Item = (PathBuf, Option<SourceVersion>)>,
    ) -> Self {
        let mut versions = HashMap::new();
        for (path, version) in sources {
            let cached = versions.entry(roots.file_key(&path)).or_insert(version);
            if *cached != version {
                *cached = None;
            }
        }
        Self { roots, versions }
    }

    fn changed(&self, path: &Path) -> bool {
        !self.versions.is_empty()
            && self
                .versions
                .get(&self.roots.file_key(path))
                .is_some_and(|version| version.is_none() || SourceVersion::read(path) != *version)
    }
}

struct Slot {
    active: Arc<AtomicUsize>,
    repaint: crate::window::Repaint,
}

impl Drop for Slot {
    fn drop(&mut self) {
        self.active.fetch_sub(1, Ordering::Relaxed);
        self.repaint.request();
    }
}

enum Output {
    Watch(Watch),
    Changes(Vec<Change>),
    Done(u64),
}

#[derive(Default)]
pub(super) struct Recovery {
    pub replacement: Option<Watch>,
    devices: HashMap<PathBuf, u64>,
    pub attempts: usize,
}

struct Registration {
    roots: Roots,
    previous: crate::watch::Registration,
    workers: WatchWorkers,
    replacing: AtomicBool,
}

impl Registration {
    fn restore(
        &self,
        root: &PathBuf,
        repaint: crate::window::Repaint,
        cancelled: &AtomicBool,
    ) -> Option<Watch> {
        if self.previous.covers(std::slice::from_ref(root))
            || self.replacing.swap(true, Ordering::Relaxed)
        {
            return None;
        }
        self.workers.start(&self.roots.paths(), repaint, cancelled)
    }
}

struct Job {
    root: PathBuf,
    after: Option<OsString>,
    input: Option<mpsc::SyncSender<Vec<KnownImage>>>,
    pending: Option<Vec<KnownImage>>,
    output: mpsc::Receiver<Output>,
}

impl Job {
    // Copy bounded pages of the existing basename index. Never clone the
    // gallery or retain its source vector across a filesystem call.
    fn feed(&mut self, current: Option<&Session>) {
        let Some(input) = &self.input else { return };
        let page = self.pending.take().unwrap_or_else(|| {
            current.map_or_else(Vec::new, |s| {
                s.refresh_names(&self.root, self.after.as_ref(), PAGE)
            })
        });
        let after = page.last().map(|entry| entry.name.clone());
        match input.try_send(page) {
            Ok(()) if after.is_some() => self.after = after,
            Err(mpsc::TrySendError::Full(page)) => self.pending = Some(page),
            _ => self.input = None,
        }
    }
}

pub(super) struct Run {
    registration: Arc<Registration>,
    cached: Arc<Cached>,
    pub started: Instant,
    todo: Vec<PathBuf>,
    jobs: Vec<Job>,
    cancelled: Arc<AtomicBool>,
    ready: VecDeque<Change>,
    touched: HashSet<PathBuf>,
}

impl Drop for Run {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

impl Run {
    pub fn new(
        started: Instant,
        arrivals: &Arrivals,
        workers: WatchWorkers,
        cached: Cached,
    ) -> Self {
        let roots = &arrivals.roots;
        Self {
            registration: Arc::new(Registration {
                roots: roots.clone(),
                previous: arrivals.watch.registration(),
                workers,
                replacing: AtomicBool::new(arrivals.recovery.attempts >= 2),
            }),
            cached: Arc::new(cached),
            started,
            todo: roots.paths(),
            jobs: Vec::new(),
            cancelled: Arc::default(),
            ready: VecDeque::new(),
            touched: HashSet::new(),
        }
    }

    pub fn poll(
        &mut self,
        ctx: &egui::Context,
        session: Option<&Session>,
        slots: &Arc<AtomicUsize>,
        failed: &mut bool,
        recovery: &mut Recovery,
    ) -> bool {
        while self.jobs.len() < MAX_ACTIVE && !self.todo.is_empty() {
            if slots
                .try_update(Ordering::Relaxed, Ordering::Relaxed, |count| {
                    (count < MAX_WORKERS).then_some(count + 1)
                })
                .is_err()
            {
                break;
            }
            let slot = Slot {
                active: slots.clone(),
                repaint: crate::window::Repaint::current(ctx),
            };
            let root = self.todo.pop().unwrap();
            let (send, input) = mpsc::sync_channel(2);
            let (output, result) = mpsc::sync_channel(2);
            self.jobs.push(Job {
                root: root.clone(),
                after: None,
                pending: None,
                input: Some(send),
                output: result,
            });
            let cancelled = self.cancelled.clone();
            let cached = self.cached.clone();
            let registration = self.registration.clone();
            let repaint = crate::window::Repaint::current(ctx);
            let device = recovery
                .devices
                .get(&root)
                .copied()
                .or_else(|| registration.previous.device(&root));
            if let Some(device) = device {
                recovery.devices.insert(root.clone(), device);
            }
            let _ = std::thread::Builder::new().spawn(move || {
                let Some(before) = identity(&root) else {
                    return;
                };
                let watch = registration.restore(&root, repaint, &cancelled);
                let Some(changes) =
                    reconcile(&root, &cancelled, input, &slot, &cached, before, device)
                else {
                    return;
                };
                if let Some(watch) = watch {
                    if output.send(Output::Watch(watch)).is_err() {
                        return;
                    }
                    slot.repaint.request();
                }
                let mut changes = changes.into_iter();
                while changes.len() != 0 {
                    let page = changes.by_ref().take(CHANGE_LIMIT).collect();
                    if output.send(Output::Changes(page)).is_err() {
                        return;
                    }
                    slot.repaint.request();
                }
                let _ = output.send(Output::Done(before.0));
            });
        }
        self.jobs.retain_mut(|job| {
            job.feed(session);
            if !self.ready.is_empty() || recovery.replacement.is_some() {
                return true;
            }
            match job.output.try_recv() {
                Ok(Output::Changes(page)) => {
                    self.ready.extend(page);
                    ctx.request_repaint();
                    true
                }
                Ok(Output::Watch(watch)) => {
                    recovery.replacement = Some(watch);
                    ctx.request_repaint();
                    true
                }
                Ok(Output::Done(device)) => {
                    recovery.devices.insert(job.root.clone(), device);
                    false
                }
                Err(TryRecvError::Disconnected) => {
                    *failed = true;
                    false
                }
                Err(TryRecvError::Empty) => true,
            }
        });
        if self.jobs.len() < MAX_ACTIVE
            && !self.todo.is_empty()
            && slots.load(Ordering::Relaxed) < MAX_WORKERS
        {
            ctx.request_repaint();
        }
        self.jobs.is_empty() && self.todo.is_empty() && self.ready.is_empty()
    }

    pub fn observe(&mut self, change: &Change) {
        match change {
            Change::Upsert(path) | Change::Remove(path) => {
                self.touched.insert(path.clone());
            }
            Change::Rename { from, to } => {
                self.touched.insert(from.clone());
                self.touched.insert(to.clone());
            }
        }
    }

    pub fn changes(&self) -> impl Iterator<Item = &Change> {
        self.ready.iter()
    }

    pub fn full(&self) -> bool {
        self.ready.len() == CHANGE_LIMIT
    }

    pub fn next(&mut self) -> Option<Change> {
        std::iter::from_fn(|| self.ready.pop_front()).find(|change| match change {
            Change::Upsert(path) | Change::Remove(path) => !self.touched.contains(path),
            Change::Rename { .. } => unreachable!(),
        })
    }
}

fn identity(root: &Path) -> Option<(u64, u64)> {
    let dir = root.metadata().ok()?;
    dir.is_dir().then(|| (dir.dev(), dir.ino()))
}

fn reconcile(
    root: &Path,
    cancelled: &AtomicBool,
    input: mpsc::Receiver<Vec<KnownImage>>,
    slot: &Slot,
    cached: &Cached,
    before: (u64, u64),
    device: Option<u64>,
) -> Option<Vec<Change>> {
    let mut previous = HashMap::new();
    loop {
        let page = input.recv().ok()?;
        if page.is_empty() {
            break;
        }
        previous.extend(page.into_iter().map(|entry| (entry.name, entry.time)));
        slot.repaint.request();
    }
    let mut found = false;
    let mut changes = Vec::new();
    pureviewer::discovery::visit_directory_images(
        root,
        pureviewer::discovery::Depth::Shallow,
        cancelled,
        |path| crate::loading::is_candidate(path, cancelled),
        |path| {
            found = true;
            let old = previous.remove(path.file_name().unwrap());
            if old.is_none()
                || cached.changed(&path)
                || old.flatten().is_some_and(|time| {
                    path.metadata().and_then(|m| m.modified()).map_err(|_| ()) != time
                })
            {
                changes.push(Change::Upsert(path));
            }
        },
    )
    .ok()?;
    // An unmounted share can reveal an empty local mount point instead
    // of failing read_dir. Never report that as a mass deletion.
    if (!found && device.is_some_and(|old| old != before.0))
        || identity(root)? != before
        || cancelled.load(Ordering::Relaxed)
    {
        return None;
    }
    changes.extend(
        previous
            .into_keys()
            .map(|name| Change::Remove(root.join(name))),
    );
    Some(changes)
}
