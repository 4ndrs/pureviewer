use super::*;
use crate::loading::SourceVersion;
use crate::session::{KnownDate, KnownImage, Traversal};
use crate::watch::directory_identity;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    ffi::OsString,
    path::Path,
};

// A blocked share must not occupy the only worker. Replaced requests keep
// their slots until any outstanding filesystem calls have returned.
const MAX_ACTIVE: usize = 2;
pub(super) const MAX_WORKERS: usize = 4;
const PAGE: usize = 2048;
pub(super) const MAX_TOUCHED: usize = 16_384;

#[derive(Default)]
pub(super) struct Cached {
    pub restore_original: bool,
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
        Self {
            roots,
            versions,
            restore_original: false,
        }
    }

    fn changed(&self, path: &Path, force: bool) -> bool {
        !self.versions.is_empty()
            && self
                .versions
                .get(&self.roots.file_key(path))
                .is_some_and(|version| {
                    force || version.is_none() || SourceVersion::read(path) != *version
                })
    }
}

enum ListingChange {
    Removed,
    Changed,
    New,
}

enum Output {
    Changes(Vec<(PathBuf, ListingChange)>),
    Done {
        traversal: Option<Traversal>,
        uncovered: bool,
        partial: bool,
        coverage: Coverage,
    },
}

#[derive(Default)]
pub(super) struct Recovery {
    pub failed_roots: HashSet<PathBuf>,
    #[cfg(test)]
    pub delay: Option<mpsc::Receiver<Watch>>,
    #[cfg(test)]
    pub delay_listing: Option<(PathBuf, mpsc::Receiver<()>)>,
    pub replacement: Option<Watch>,
    pub attempts: usize,
}

impl Recovery {
    pub fn retry_needed(&self, running: Option<&Run>) -> bool {
        // Show progress while a failed root is being checked. Only a
        // successful listing of that root can clear the failure.
        let Some(run) = running else {
            return !self.failed_roots.is_empty();
        };
        self.failed_roots
            .iter()
            .any(|root| run.jobs.iter().all(|job| job.root != *root))
    }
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
                workers.start(&roots, changes, &cancelled)
            };
            let _ = send.send(register());
            registered.request();
        });
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Listing {
    Initial,
    CatchUp,
}

struct Job {
    listing: Listing,
    root: PathBuf,
    after: Option<OsString>,
    input: Option<mpsc::SyncSender<Vec<KnownImage>>>,
    pending: Option<Vec<KnownImage>>,
    output: mpsc::Receiver<Output>,
}

impl Job {
    // Copy bounded pages of the existing relative path index. Never clone the
    // gallery or retain its source vector across a filesystem call.
    fn feed(&mut self, ctx: &egui::Context, current: Option<&Session>, roots: &Roots) {
        let Some(input) = &self.input else { return };
        let page = self.pending.take().or_else(|| {
            current.map_or_else(
                || Some(Vec::new()),
                |s| s.refresh_names_in_group(&self.root, self.after.as_ref(), PAGE, roots),
            )
        });
        let Some(page) = page else {
            // A sort is updating a key. Retry this page without waiting on the UI.
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
            return;
        };
        let after = page.last().map(|entry| entry.name.clone());
        match input.try_send(page) {
            Ok(()) if after.is_some() => self.after = after,
            Err(mpsc::TrySendError::Full(page)) => self.pending = Some(page),
            _ => self.input = None,
        }
    }
}

type TouchedPaths = HashMap<PathBuf, Option<Arc<crate::watch::recursive::Scope>>>;

pub(super) struct Run {
    pub traversal: Option<Traversal>,
    registration: Registration,
    pub cached: Arc<Cached>,
    pub started: Instant,
    pub hard_refresh: bool,
    pub requested: Option<Vec<PathBuf>>,
    todo: Vec<(PathBuf, Listing)>,
    checked: Arc<AtomicUsize>,
    rechecked: Arc<AtomicUsize>,
    jobs: Vec<Job>,
    cancelled: Arc<AtomicBool>,
    // A page belongs to one scan, even when two roots share a subtree.
    ready_root: Option<Arc<Path>>,
    ready: VecDeque<Change>,
    pub recovered: Option<PathBuf>,
    touched: HashMap<Option<Arc<Path>>, TouchedPaths>,
    touched_count: usize,
    pub touch_limit: usize,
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
        let mut todo = roots.paths();
        let requested = if !arrivals.all_roots
            && (!arrivals.dirty.is_empty() || !arrivals.interrupted.is_empty())
        {
            todo.retain(|root| {
                arrivals.interrupted.contains(root)
                    || arrivals.dirty.get(root).is_some_and(|scope| scope.active())
            });
            Some(todo.clone())
        } else {
            None
        };
        todo.reverse();
        let mut ready = VecDeque::new();
        if arrivals.hard_refresh {
            // Invalidate folder images only after a successful listing. Explicit
            // files outside those roots have no listing to wait for.
            let parents: HashSet<_> = todo.iter().map(|root| roots.file_key(root)).collect();
            for path in cached.versions.keys() {
                if !path
                    .ancestors()
                    .skip(1)
                    .enumerate()
                    .take_while(|(level, _)| roots.options.depth.lists_directory(*level))
                    .any(|(_, p)| parents.contains(p))
                {
                    ready.push_back(Change::Upsert(path.clone()));
                }
            }
        }
        Self {
            traversal: None,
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
            hard_refresh: arrivals.hard_refresh,
            requested,
            // Registration can finish while other roots still await their
            // first listing. Only catch-up listings may reuse unchanged pixels.
            todo: todo
                .into_iter()
                .map(|root| (root, Listing::Initial))
                .collect(),
            checked: Arc::default(),
            rechecked: Arc::default(),
            jobs: Vec::new(),
            cancelled: Arc::default(),
            ready_root: None,
            ready,
            recovered: None,
            touched: HashMap::new(),
            touched_count: 0,
            touch_limit: MAX_TOUCHED,
        }
    }

    pub fn progress(&self) -> RefreshProgress {
        // Catch-up jobs go on top of the original stack. A stalled initial
        // listing must leave a sibling's second pass visible and vice versa.
        let initial = self.jobs.iter().any(|job| job.listing == Listing::Initial)
            || matches!(self.todo.first(), Some((_, Listing::Initial)));
        let checked = self.checked.load(Ordering::Relaxed);
        let rechecked = self.rechecked.load(Ordering::Relaxed);
        if !initial && self.registration.installed {
            RefreshProgress::CatchUp(rechecked)
        } else if self.jobs.iter().any(|job| job.listing == Listing::CatchUp) {
            RefreshProgress::Both(checked, rechecked)
        } else {
            RefreshProgress::Initial(checked)
        }
    }

    pub fn poll(
        &mut self,
        ctx: &egui::Context,
        session: Option<&Session>,
        slots: &Arc<AtomicUsize>,
        recovery: &mut Recovery,
        status: &mut FolderStatus,
        paused: bool,
    ) -> bool {
        if let Some(pending) = &self.registration.pending {
            match pending.try_recv() {
                Ok(Some(watch)) => {
                    self.registration.pending = None;
                    self.registration.installed = true;
                    self.registration.previous = watch.registration();
                    // A partial retry can also lose a previously covered
                    // sibling. Report that gap even if its listing was skipped.
                    for (input, root) in self.registration.roots.folder_inputs() {
                        if !self.registration.previous.registered(root)
                            && matches!(status.inputs.get(&input), Some(Coverage::Watching(_)))
                        {
                            status.set(input, Coverage::Snapshot("Notifications unavailable"));
                        }
                    }
                    recovery.replacement = Some(watch);
                    // Cover saves between the first listing and installation.
                    self.todo.extend(
                        self.registration
                            .catch_up
                            .drain(..)
                            .map(|root| (root, Listing::CatchUp)),
                    );
                    ctx.request_repaint();
                }
                Ok(None) | Err(TryRecvError::Disconnected) => self.registration.pending = None,
                Err(TryRecvError::Empty) => {}
            }
        }
        // The next frame snapshots images opened during registration and
        // drains both receivers before starting the catch-up listings.
        if recovery.replacement.is_some() {
            return false;
        }
        while self.jobs.len() < MAX_ACTIVE && !self.todo.is_empty() {
            let Some(slot) =
                Slot::acquire(slots, MAX_WORKERS, crate::window::Repaint::current(ctx))
            else {
                break;
            };
            let (root, listing) = self.todo.pop().unwrap();
            let force = self.hard_refresh && listing == Listing::Initial;
            let checked = match listing {
                Listing::Initial => self.checked.clone(),
                Listing::CatchUp => self.rechecked.clone(),
            };
            let (send, input) = mpsc::sync_channel(2);
            let (output, result) = mpsc::sync_channel(2);
            self.jobs.push(Job {
                listing,
                root: root.clone(),
                after: None,
                pending: None,
                input: Some(send),
                output: result,
            });
            let cancelled = self.cancelled.clone();
            let cached = self.cached.clone();
            let previous = self.registration.previous.clone();
            let options = self.registration.roots.options;
            let installed = self.registration.installed;
            let device = self
                .registration
                .roots
                .devices
                .get(&root)
                .copied()
                .or_else(|| previous.device(&root));
            #[cfg(test)]
            let delay = recovery.delay_listing.take_if(|(path, _)| path == &root);
            let _ = std::thread::Builder::new().spawn(move || {
                #[cfg(test)]
                if let Some((_, wait)) = delay {
                    let _ = wait.recv();
                }
                // Close the channel before the slot wakes the UI on failure.
                let (output, slot) = &(output, slot);
                let mut pass = previous
                    .recursive
                    .as_ref()
                    .map(|client| client.begin(&root, &cancelled));
                let Some(before) =
                    directory_identity(&root).filter(|id| device.is_none_or(|old| old == id.0))
                else {
                    if let Some(pass) = pass {
                        pass.finish(None);
                    }
                    return;
                };
                let uncovered = !paused
                    && options.depth == pureviewer::discovery::Depth::Shallow
                    && !installed
                    && (force || !previous.covers(std::slice::from_ref(&root)));
                let scan = reconcile(
                    &root,
                    &cancelled,
                    input,
                    slot,
                    &cached,
                    (before, options, pass.as_mut(), &checked),
                    force,
                );
                let coverage = pass
                    .map_or(Coverage::Snapshot("Notifications unavailable"), |pass| {
                        pass.finish(scan.as_ref().map(|scan| scan.incomplete.is_empty()))
                    });
                let Some(mut scan) = scan else {
                    return;
                };
                let partial = !scan.incomplete.is_empty();
                let traversal = scan.traversal.take();
                let mut changes = scan.changes(&root, &cancelled);
                loop {
                    let page: Vec<_> = changes.by_ref().take(CHANGE_LIMIT).collect();
                    if page.is_empty() {
                        break;
                    }
                    if output.send(Output::Changes(page)).is_err() {
                        return;
                    }
                    slot.repaint.request();
                }
                let _ = output.send(Output::Done {
                    traversal,
                    uncovered,
                    partial,
                    coverage,
                });
            });
        }
        self.jobs.retain_mut(|job| {
            job.feed(ctx, session, &self.registration.roots);
            if !self.ready.is_empty() || self.recovered.is_some() {
                return true;
            }
            match job.output.try_recv() {
                Ok(Output::Changes(page)) => {
                    self.ready_root = Some(Arc::from(job.root.as_path()));
                    self.ready
                        .extend(page.into_iter().filter_map(|(path, change)| {
                            // An overlap has no row in this group's index. An unchanged
                            // listing must not restart its owning group's image or sort.
                            match change {
                                ListingChange::New
                                    if session.is_some_and(|s| {
                                        s.skipped_overlap(
                                            &path,
                                            &job.root,
                                            &self.registration.roots,
                                        )
                                    }) =>
                                {
                                    None
                                }
                                ListingChange::Removed => Some(Change::Remove(path)),
                                ListingChange::New | ListingChange::Changed => {
                                    Some(Change::Upsert(path))
                                }
                            }
                        }));
                    ctx.request_repaint();
                    true
                }
                Ok(Output::Done {
                    traversal,
                    uncovered,
                    partial,
                    coverage,
                }) => {
                    if !partial && self.traversal.is_none() {
                        self.traversal = traversal;
                    }
                    status.scanned(
                        &self.registration.roots,
                        &job.root,
                        if partial {
                            Coverage::Snapshot("Some items could not be checked")
                        } else if paused {
                            Coverage::Paused
                        } else if self.registration.roots.options.depth
                            == pureviewer::discovery::Depth::Shallow
                            && (!uncovered || self.registration.installed)
                            && self.registration.previous.registered(&job.root)
                        {
                            Coverage::Watching(self.registration.roots.options.depth)
                        } else {
                            coverage
                        },
                    );
                    if partial {
                        recovery.failed_roots.insert(job.root.clone());
                    } else {
                        recovery.failed_roots.remove(&job.root);
                    }
                    if session.is_none_or(Session::has_directory_errors) {
                        self.recovered = Some(job.root.clone());
                    }
                    if uncovered {
                        if self.registration.installed {
                            self.todo.push((job.root.clone(), Listing::CatchUp));
                        } else {
                            self.registration.catch_up.push(job.root.clone());
                            self.registration.restore(ctx, &self.cancelled, recovery);
                        }
                    }
                    false
                }
                Err(TryRecvError::Disconnected) => {
                    status.scanned(&self.registration.roots, &job.root, Coverage::Unavailable);
                    recovery.failed_roots.insert(job.root.clone());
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
            && self.recovered.is_none()
    }

    // A stalled folder must not retain an unbounded history of live paths.
    pub fn saturated_by(
        &mut self,
        change: &Change,
        scope: Option<&Arc<crate::watch::recursive::Scope>>,
    ) -> bool {
        let touched = self
            .touched
            .entry(scope.map(|scope| scope.root.clone()))
            .or_default();
        let paths = match change {
            Change::Upsert(path) | Change::Remove(path) => [Some(path), None],
            Change::Rename { from, to } => [Some(from), Some(to)],
        };
        for path in paths.into_iter().flatten() {
            if touched.insert(path.clone(), scope.cloned()).is_none() {
                self.touched_count += 1;
            }
            if self.touched_count == self.touch_limit {
                return true;
            }
        }
        false
    }

    pub fn changes(&self) -> impl Iterator<Item = &Change> {
        self.ready.iter()
    }

    pub fn full(&self) -> bool {
        self.ready.len() >= CHANGE_LIMIT
    }

    pub fn next(&mut self) -> Option<(Change, Option<Arc<Path>>)> {
        let key = if self.registration.roots.options.depth == pureviewer::discovery::Depth::Shallow
        {
            None
        } else {
            self.ready_root.clone()
        };
        let touched = self.touched.get(&key);
        std::iter::from_fn(|| self.ready.pop_front())
            .find(|change| match change {
                Change::Upsert(path) | Change::Remove(path) => !touched
                    .and_then(|names| names.get(path))
                    .is_some_and(|scope| scope.as_ref().is_none_or(|scope| scope.active())),
                Change::Rename { .. } => unreachable!(),
            })
            .map(|change| (change, self.ready_root.clone()))
    }
}

struct Scan {
    traversal: Option<Traversal>,
    removals: Vec<(usize, OsString)>,
    upserts: Vec<(PathBuf, ListingChange)>,
    incomplete: HashSet<PathBuf>,
}

impl Scan {
    fn changes(
        self,
        root: &Path,
        cancelled: &AtomicBool,
    ) -> impl Iterator<Item = (PathBuf, ListingChange)> {
        // Remove first to choose a surviving neighbor before admitting new images.
        // Expand relative paths only as the UI drains each page.
        let verified = move |path: &Path| {
            self.incomplete.is_empty()
                || !path
                    .ancestors()
                    .any(|ancestor| self.incomplete.contains(ancestor))
        };
        self.removals
            .into_iter()
            .map(|(_, name)| (root.join(name), ListingChange::Removed))
            .chain(self.upserts)
            .take_while(|_| !cancelled.load(Ordering::Relaxed))
            .filter(move |(path, _)| verified(path))
    }
}

fn reconcile(
    root: &Path,
    cancelled: &AtomicBool,
    input: mpsc::Receiver<Vec<KnownImage>>,
    slot: &Slot,
    cached: &Cached,
    (before, options, mut pass, checked): (
        (u64, u64),
        pureviewer::discovery::FolderOptions,
        Option<&mut crate::watch::recursive::Pass>,
        &AtomicUsize,
    ),
    force: bool,
) -> Option<Scan> {
    let mut previous = HashMap::new();
    loop {
        let page = input.recv().ok()?;
        if page.is_empty() {
            break;
        }
        previous.extend(
            page.into_iter()
                .map(|entry| (entry.name, (entry.source, entry.time))),
        );
        slot.repaint.request();
    }
    if force {
        // Explicit files can be absent from the folder index (e.g. dotfiles).
        // If the listing skips one, Remove refreshes its fixed occurrences
        // without ever adding an occurrence to the folder.
        let parent = cached.roots.file_key(root);
        for path in cached.versions.keys() {
            if let Ok(relative) = path.strip_prefix(&parent)
                && let Some(directory) = relative.parent()
                && options
                    .depth
                    .lists_directory(directory.components().count())
            {
                previous
                    .entry(relative.as_os_str().to_owned())
                    .or_insert((usize::MAX, KnownDate::Unread));
            }
        }
    }
    let mut traversal = (cached.restore_original && !force).then(|| {
        Traversal::new(
            previous
                .values()
                .map(|(i, _)| i + 1)
                .max()
                .unwrap_or_default(),
        )
    });
    let mut upserts = Vec::new();
    let incomplete = pureviewer::discovery::visit_listings(
        root,
        options,
        cancelled,
        |path| {
            let result = crate::loading::check_candidate(path, cancelled);
            checked.fetch_add(1, Ordering::Relaxed);
            result
        },
        |path| {
            let old = previous.remove(path.strip_prefix(root).unwrap().as_os_str());
            if let Some(order) = &mut traversal {
                order.visit(old.as_ref().map(|(i, _)| *i));
            }
            if cached.changed(&path, force)
                || old.as_ref().is_some_and(|(_, time)| match time {
                    KnownDate::Unread => false,
                    // The pending call could return a version from before this scan.
                    KnownDate::Reading => true,
                    KnownDate::Read(time) => {
                        path.metadata().and_then(|m| m.modified()).map_err(|_| ()) != *time
                    }
                })
            {
                upserts.push((path, ListingChange::Changed));
            } else if old.is_none() {
                upserts.push((path, ListingChange::New));
            }
        },
        |path, id| {
            if let Some(pass) = &mut pass {
                pass.before(path, id);
            }
        },
        true,
    )
    .ok()?;
    if directory_identity(root)? != before || cancelled.load(Ordering::Relaxed) {
        return None;
    }
    // The session keeps a sorted vector of removed source slots. Emit
    // ascending slots so deleting a large subtree usually appends to it.
    let mut removals = Vec::with_capacity(previous.len());
    for (name, (source, _)) in previous {
        if cancelled.load(Ordering::Relaxed) {
            return None;
        }
        removals.push((source, name));
    }
    removals.sort_unstable_by_key(|(source, _)| *source);
    Some(Scan {
        traversal,
        removals,
        upserts,
        incomplete,
    })
}
