use super::*;
use crate::loading::SourceVersion;
use crate::session::KnownImage;
use crate::watch::directory_identity;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    ffi::OsString,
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
    Changes(Vec<Change>),
    Done { uncovered: bool },
}

#[derive(Default)]
pub(super) struct Recovery {
    #[cfg(test)]
    pub delay: Option<mpsc::Receiver<Watch>>,
    pub replacement: Option<Watch>,
    pub attempts: usize,
}

pub(super) fn same_devices(roots: &Roots, watch: &Watch) -> bool {
    let registration = watch.registration();
    roots.devices.iter().all(|(path, expected)| {
        registration
            .device(path)
            .is_none_or(|device| device == *expected)
    })
}

struct Registration {
    roots: Roots,
    previous: crate::watch::Registration,
    workers: WatchWorkers,
    pending: Option<mpsc::Receiver<Option<Watch>>>,
    catch_up: Vec<PathBuf>,
    installed: bool,
    attempted: bool,
}

impl Registration {
    // Installing one native stream can touch every mount. It has its own
    // bounded WatchWorkers slots, independent of the listing workers.
    fn restore(
        &mut self,
        ctx: &egui::Context,
        cancelled: &Arc<AtomicBool>,
        recovery: &mut Recovery,
    ) {
        if self.attempted || recovery.attempts >= 2 {
            return;
        }
        self.attempted = true;
        let (send, receive) = mpsc::channel();
        self.pending = Some(receive);
        #[cfg(test)]
        let delay = recovery.delay.take();
        let registered = crate::window::Repaint::current(ctx);
        let changes = crate::window::Repaint::current(ctx);
        let workers = self.workers.clone();
        let roots = self.roots.clone();
        let cancelled = cancelled.clone();
        let _ = std::thread::Builder::new().spawn(move || {
            let register = || {
                #[cfg(test)]
                if let Some(wait) = delay {
                    return wait.recv().ok();
                }
                // A healthy sibling may trigger registration while another
                // mount has exposed a local directory at the same path.
                let mut paths = roots.paths();
                paths.retain(|root| {
                    !cancelled.load(Ordering::Relaxed)
                        && roots.devices.get(root).is_none_or(|&expected| {
                            directory_identity(root).is_some_and(|(device, _)| device == expected)
                        })
                });
                workers
                    .start(&paths, changes, &cancelled)
                    .filter(|watch| same_devices(&roots, watch))
            };
            let _ = send.send(register());
            registered.request();
        });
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
    registration: Registration,
    cached: Arc<Cached>,
    pub started: Instant,
    todo: Vec<PathBuf>,
    jobs: Vec<Job>,
    cancelled: Arc<AtomicBool>,
    ready: VecDeque<Change>,
    pub recovered: Option<PathBuf>,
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
            registration: Registration {
                roots: roots.clone(),
                previous: arrivals.watch.registration(),
                workers,
                pending: None,
                catch_up: Vec::new(),
                installed: false,
                attempted: false,
            },
            cached: Arc::new(cached),
            started,
            todo: roots.paths(),
            jobs: Vec::new(),
            cancelled: Arc::default(),
            ready: VecDeque::new(),
            recovered: None,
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
        if let Some(pending) = &self.registration.pending {
            match pending.try_recv() {
                Ok(Some(watch)) => {
                    self.registration.pending = None;
                    self.registration.installed = true;
                    recovery.replacement = Some(watch);
                    // Cover saves between the first listing and installation.
                    self.todo.append(&mut self.registration.catch_up);
                    ctx.request_repaint();
                }
                Ok(None) | Err(TryRecvError::Disconnected) => self.registration.pending = None,
                Err(TryRecvError::Empty) => {}
            }
        }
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
            let previous = self.registration.previous.clone();
            let installed = self.registration.installed;
            let device = self
                .registration
                .roots
                .devices
                .get(&root)
                .copied()
                .or_else(|| previous.device(&root));
            let _ = std::thread::Builder::new().spawn(move || {
                // Close the channel before the slot wakes the UI on failure.
                let (output, slot) = &(output, slot);
                let Some(before) = directory_identity(&root) else {
                    return;
                };
                if device.is_some_and(|old| old != before.0) {
                    return;
                }
                let uncovered = !installed && !previous.covers(std::slice::from_ref(&root));
                let Some(changes) = reconcile(&root, &cancelled, input, slot, &cached, before)
                else {
                    return;
                };
                let mut changes = changes.into_iter();
                while changes.len() != 0 {
                    let page = changes.by_ref().take(CHANGE_LIMIT).collect();
                    if output.send(Output::Changes(page)).is_err() {
                        return;
                    }
                    slot.repaint.request();
                }
                let _ = output.send(Output::Done { uncovered });
            });
        }
        self.jobs.retain_mut(|job| {
            job.feed(session);
            if !self.ready.is_empty() || self.recovered.is_some() || recovery.replacement.is_some()
            {
                return true;
            }
            match job.output.try_recv() {
                Ok(Output::Changes(page)) => {
                    self.ready.extend(page);
                    ctx.request_repaint();
                    true
                }
                Ok(Output::Done { uncovered }) => {
                    if session.is_none_or(Session::has_directory_errors) {
                        self.recovered = Some(job.root.clone());
                    }
                    if uncovered {
                        if self.registration.installed {
                            self.todo.push(job.root.clone());
                        } else {
                            self.registration.catch_up.push(job.root.clone());
                            self.registration.restore(ctx, &self.cancelled, recovery);
                        }
                    }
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
        self.jobs.is_empty()
            && self.todo.is_empty()
            && self.ready.is_empty()
            && self.registration.pending.is_none()
            && recovery.replacement.is_none()
            && self.recovered.is_none()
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

fn reconcile(
    root: &Path,
    cancelled: &AtomicBool,
    input: mpsc::Receiver<Vec<KnownImage>>,
    slot: &Slot,
    cached: &Cached,
    before: (u64, u64),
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
    let mut changes = Vec::new();
    pureviewer::discovery::visit_directory_images(
        root,
        pureviewer::discovery::Depth::Shallow,
        cancelled,
        |path| crate::loading::is_candidate(path, cancelled),
        |path| {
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
    if directory_identity(root)? != before || cancelled.load(Ordering::Relaxed) {
        return None;
    }
    // Choose a surviving neighbor in the previous order before appending
    // new files, even when the selection was the last image.
    let upserts = changes.len();
    changes.extend(
        previous
            .into_keys()
            .map(|name| Change::Remove(root.join(name))),
    );
    changes.rotate_left(upserts);
    Some(changes)
}
