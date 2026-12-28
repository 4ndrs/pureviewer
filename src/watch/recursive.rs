use super::*;
type Identity = (u64, u64);

#[derive(Clone)]
pub struct Budget {
    limit: usize,
    counts: Arc<Mutex<HashMap<Identity, usize>>>,
}

impl Default for Budget {
    fn default() -> Self {
        static PROCESS: std::sync::LazyLock<Budget> =
            std::sync::LazyLock::new(|| Budget::new(4096));
        PROCESS.clone()
    }
}

impl Budget {
    pub fn new(limit: usize) -> Self {
        Self {
            limit,
            counts: Arc::default(),
        }
    }

    #[cfg(test)]
    fn reserve(&self, id: Identity) -> Option<Reservation> {
        self.renew(id, &mut Vec::new())
    }

    // Keep an existing tree's place during Refresh. A renamed or replaced
    // directory may trade one exclusive retired identity for a new one
    // without briefly offering the slot to another window.
    fn renew(&self, id: Identity, retained: &mut Vec<Reservation>) -> Option<Reservation> {
        let mut counts = self.counts.lock().unwrap();
        if counts.len() == self.limit && !counts.contains_key(&id) {
            let position = retained
                .iter()
                .rposition(|old| counts.get(&old.id) == Some(&1))?;
            let mut slot = retained.swap_remove(position);
            counts.remove(&slot.id);
            slot.id = id;
            counts.insert(id, 1);
            return Some(slot);
        }
        *counts.entry(id).or_default() += 1;
        Some(Reservation {
            budget: self.clone(),
            id,
        })
    }
}

struct Reservation {
    budget: Budget,
    id: Identity,
}

impl Drop for Reservation {
    fn drop(&mut self) {
        let mut counts = self.budget.counts.lock().unwrap();
        let count = counts.get_mut(&self.id).unwrap();
        *count -= 1;
        if *count == 0 {
            counts.remove(&self.id);
        }
    }
}

use crate::opening::Coverage;
use pureviewer::discovery::Depth;
use std::sync::Weak;

const UNSUPPORTED: Coverage = Coverage::Snapshot("Notifications unavailable");
const INCOMPLETE: Coverage = Coverage::Snapshot("Some items could not be checked");

pub struct Scope {
    pub root: Arc<Path>,
    canonical: PathBuf,
    id: Identity,
    active: AtomicBool,
}

impl Scope {
    pub fn active(&self) -> bool {
        self.active.load(Ordering::Acquire)
    }
}

#[derive(Clone)]
struct Route {
    invalid: bool,
    scope: Arc<Scope>,
    id: Identity,
}

#[derive(Default)]
struct Signals {
    dirty: Mutex<HashMap<PathBuf, Arc<Scope>>>,
}

pub(super) struct Inbox {
    #[cfg(target_os = "macos")]
    skip_folder_rescans: Arc<AtomicBool>,
    pending: Arc<Mutex<Pending>>,
    ready: Arc<pool::Ready>,
    send: mpsc::SyncSender<(Change, Arc<Scope>)>,
    depth: Depth,
    signals: Arc<Signals>,
    routes: Mutex<HashMap<PathBuf, Vec<Route>>>,
    repaint: Repaint,
}

impl Inbox {
    fn signal(&self, scope: &Arc<Scope>) {
        let mut dirty = self.signals.dirty.lock().unwrap();
        let wake = scope.active()
            && dirty
                .insert(scope.root.to_path_buf(), scope.clone())
                .is_none();
        drop(dirty);
        if wake {
            self.repaint.request();
        }
    }

    pub(super) fn overflow(&self) {
        let routes = self.routes.lock().unwrap();
        for (path, links) in routes.iter() {
            for route in links.iter().filter(|r| r.scope.canonical == *path) {
                self.signal(&route.scope);
            }
        }
    }

    fn record(&self, event: notify::Result<Event>) {
        #[cfg(target_os = "macos")]
        let Some(event) = fsevents::for_delivery(event, &self.skip_folder_rescans, |_| false)
        else {
            return;
        };
        let Ok(event) = event else {
            return self.overflow();
        };
        let root_changed = event.info() == Some("root changed");
        if event.need_rescan()
            || event.info() == Some("mount")
            || root_changed && event.paths.is_empty()
        {
            return self.overflow();
        }
        let mut routes = self.routes.lock().unwrap();
        if matches!(event.kind, EventKind::Access(kind) if kind != AccessKind::Close(AccessMode::Write))
        {
            return;
        }
        let mut aliases = HashMap::new();
        for path in &event.paths {
            if root_changed
                || routes.contains_key(path)
                    && matches!(
                        event.kind,
                        EventKind::Remove(_) | EventKind::Modify(ModifyKind::Name(_))
                    )
            {
                // notify can retire descendant marks when an ancestor moves,
                // including marks shared with independently supplied roots.
                for (directory, links) in routes.iter_mut() {
                    if directory.starts_with(path) {
                        for route in links {
                            route.invalid = true;
                            self.signal(&route.scope);
                        }
                    }
                }
            } else if let Some(known) = routes.get(path) {
                if matches!(
                    event.kind,
                    EventKind::Create(_) | EventKind::Modify(ModifyKind::Metadata(_))
                ) {
                    // FSEvents can report a root's initial creation after the
                    // stream starts. Verify it on a probe worker, even for
                    // explicitly opened dot directories and filesystem roots.
                    let mut queue = self.pending.lock().unwrap();
                    if queue.paths.len() == LIMIT && !queue.paths.contains_key(path) {
                        queue.missed = true;
                    } else {
                        queue.paths.insert(path.clone(), Check::new(Instant::now()));
                    }
                    self.ready.notify_all();
                } else {
                    for route in known {
                        self.signal(&route.scope);
                    }
                }
            } else if let Some(parent) = path.parent()
                && routes.contains_key(parent)
            {
                aliases.insert(parent.to_owned(), vec![parent.to_owned()]);
            }
        }
        drop(routes);
        if !aliases.is_empty() {
            // Different roots need not share an occurrence or a traversal limit.
            // Verify rename endpoints independently, including populated moves.
            let mut queue = self.pending.lock().unwrap();
            let now = Instant::now();
            let mut scheduled = false;
            for path in event.paths {
                scheduled |= queue.record(&aliases, Event::new(event.kind).add_path(path), now);
            }
            if scheduled || queue.missed {
                self.ready.notify_all();
            }
        }
    }

    pub(super) fn deliver(&self, path: PathBuf, check: Check, cancelled: &AtomicBool) {
        let known = self.routes.lock().unwrap().get(&path).cloned();
        if let Some(known) = known {
            let observed = path
                .symlink_metadata()
                .ok()
                .filter(|m| m.is_dir())
                .map(|m| (m.dev(), m.ino()));
            for route in known {
                if observed != Some(route.id)
                    || directory_identity(&route.scope.root) != Some(route.scope.id)
                {
                    self.signal(&route.scope);
                }
            }
            return;
        }
        let Some(parent) = path.parent() else { return };
        let Some(routes) = self.routes.lock().unwrap().get(parent).cloned() else {
            return;
        };
        let metadata = path.metadata();
        let directory = metadata.as_ref().is_ok_and(|m| m.is_dir())
            && path.symlink_metadata().is_ok_and(|m| m.is_dir());
        let present = match metadata {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
            Ok(file) if !file.is_file() || crate::loading::has_appledouble_name(&path) => false,
            #[cfg(target_os = "macos")]
            Ok(file) if obsolete_spelling(&path, &file) => false,
            Ok(file)
                if (file.len() > 0 || check.retries == RETRIES)
                    && crate::loading::is_candidate(&path, cancelled) =>
            {
                true
            }
            Ok(_) if check.retries == RETRIES => false,
            Err(_) if check.retries == RETRIES => {
                for route in &routes {
                    self.signal(&route.scope);
                }
                return;
            }
            _ => {
                self.pending
                    .lock()
                    .unwrap()
                    .retry(path, check, Instant::now());
                return;
            }
        };
        if cancelled.load(Ordering::Relaxed)
            || self.pending.lock().unwrap().paths.contains_key(&path)
        {
            return;
        }
        let observed = directory_identity(parent);
        for Route { scope, id, invalid } in routes {
            if invalid || !scope.active() {
                continue;
            }
            let Ok(relative) = path.strip_prefix(&scope.canonical) else {
                continue;
            };
            if observed != Some(id)
                || directory_identity(&scope.root) != Some(scope.id)
                || parent != scope.canonical && !parent.canonicalize().is_ok_and(|p| p == parent)
                || directory && self.depth.lists_directory(relative.components().count())
            {
                self.signal(&scope);
                continue;
            }
            let logical = scope.root.join(relative);
            let change = if present {
                Change::Upsert(logical)
            } else {
                Change::Remove(logical)
            };
            match self.send.try_send((change, scope)) {
                Ok(()) => self.repaint.request(),
                Err(mpsc::TrySendError::Full((_, scope))) => self.signal(&scope),
                Err(mpsc::TrySendError::Disconnected(_)) => return,
            }
        }
    }
}

// Linux counts recursive subscriptions conservatively even when tabs
// share a mark. macOS reserves one stream per explicit canonical root.
pub(super) struct NativePermit(Arc<AtomicUsize>);

impl Drop for NativePermit {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

type RetiringPermit = Mutex<Option<NativePermit>>;

#[derive(Default)]
struct Retired {
    owner: Arc<()>,
    directories: Vec<Reservation>,
    permits: Vec<Arc<RetiringPermit>>,
}

#[derive(Default)]
struct Native {
    preferred: HashMap<Identity, (PathBuf, Weak<()>)>,
    retiring: HashMap<PathBuf, Weak<RetiringPermit>>,
    permits: HashMap<PathBuf, (Identity, NativePermit)>,
    paths: HashMap<Identity, PathBuf>,
    #[cfg(target_os = "linux")]
    shared: Arc<inotify::Shared>,
    #[cfg(target_os = "linux")]
    watcher: Option<inotify::Subscription>,
    #[cfg(target_os = "macos")]
    streams: HashMap<PathBuf, fsevents::Stream>,
    #[cfg(target_os = "macos")]
    count: Arc<AtomicUsize>,
}

impl Native {
    fn reserve(&self) -> Result<NativePermit, Coverage> {
        #[cfg(target_os = "linux")]
        static MARKS: std::sync::LazyLock<Arc<AtomicUsize>> =
            std::sync::LazyLock::new(Arc::default);
        #[cfg(target_os = "linux")]
        let (count, limit, reason) = (&*MARKS, 4096, "Folder limit reached");
        #[cfg(target_os = "macos")]
        let (count, limit, reason) = (&self.count, 64, "Folder stream limit reached");
        count
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
                (n < limit).then_some(n + 1)
            })
            .map_err(|_| Coverage::Snapshot(reason))?;
        Ok(NativePermit(count.clone()))
    }

    fn add(
        &mut self,
        path: &Path,
        id: Identity,
        inbox: &Arc<Inbox>,
        retained: &mut Retired,
    ) -> Result<(), Coverage> {
        // A bind mount can have a distinct canonical path to the same
        // inode. inotify would reuse the descriptor and notify would
        // replace its first route. Keep the existing registration intact.
        // Preserve the live route during a concurrent retry. Its own
        // renewal may still discover this inode under a renamed subtree.
        if self.paths.get(&id).is_some_and(|existing| existing != path)
            || self.preferred.get(&id).is_some_and(|(preferred, owner)| {
                preferred != path
                    && owner
                        .upgrade()
                        .is_some_and(|old| !Arc::ptr_eq(&old, &retained.owner))
            })
        {
            return Err(UNSUPPORTED);
        }
        // The last alias to detach retains the permit, but either of two
        // concurrent scans can reach the same directory first.
        let available = self
            .remove(path)
            .or_else(|| {
                self.retiring
                    .remove(path)?
                    .upgrade()?
                    .lock()
                    .unwrap()
                    .take()
            })
            .or_else(|| {
                while let Some(slot) = retained.permits.pop() {
                    if let Some(permit) = slot.lock().unwrap().take() {
                        return Some(permit);
                    }
                }
                None
            });
        let permit = match available {
            Some(permit) => permit,
            None => self.reserve()?,
        };
        let inbox = inbox.clone();
        #[cfg(target_os = "linux")]
        {
            self.watcher
                .get_or_insert_with(|| {
                    inotify::Subscription::new(
                        &self.shared,
                        Box::new(move |event| inbox.record(event)),
                    )
                })
                .watch(path)
                .map_err(|error| {
                    if matches!(error.kind, notify::ErrorKind::MaxFilesWatch) {
                        Coverage::Snapshot("System watch limit reached")
                    } else {
                        UNSUPPORTED
                    }
                })?;
        }
        #[cfg(target_os = "macos")]
        {
            let stream = fsevents::watch(
                &[path.to_owned()],
                Box::new(move |event| inbox.record(event)),
            )
            .ok_or(UNSUPPORTED)?;
            self.streams.insert(path.to_owned(), stream);
        }
        self.preferred.remove(&id);
        self.paths.insert(id, path.to_owned());
        self.permits.insert(path.to_owned(), (id, permit));
        Ok(())
    }

    fn remove(&mut self, path: &Path) -> Option<NativePermit> {
        let (id, permit) = self.permits.remove(path)?;
        self.paths.remove(&id);
        #[cfg(target_os = "linux")]
        {
            self.watcher.as_mut().unwrap().unwatch(path, Some(permit))
        }
        #[cfg(target_os = "macos")]
        {
            self.streams.remove(path);
            Some(permit)
        }
    }
}

struct Tree {
    scope: Arc<Scope>,
    directories: Vec<(PathBuf, Reservation)>,
}

struct Registry {
    native: Mutex<Native>,
    trees: Mutex<HashMap<PathBuf, Tree>>,
    inbox: Arc<Inbox>,
    budget: Budget,
    status: mpsc::Sender<(PathBuf, Coverage)>,
    _slot: Arc<Slot>,
}

// Keep the callback index separate from native mutation. inotify can invoke
// the callback while the registering worker is waiting for watch/unwatch.
impl Registry {
    fn remove(
        &self,
        root: &Path,
        expected: Option<&Arc<Scope>>,
        cancelled: &AtomicBool,
    ) -> Retired {
        let mut trees = self.trees.lock().unwrap();
        if cancelled.load(Ordering::Acquire)
            || expected.is_some_and(|scope| {
                trees
                    .get(root)
                    .is_none_or(|tree| !Arc::ptr_eq(&tree.scope, scope))
            })
        {
            return Retired::default();
        }
        let Some(tree) = trees.remove(root) else {
            return Retired::default();
        };
        tree.scope.active.store(false, Ordering::Release);
        self.inbox.signals.dirty.lock().unwrap().remove(root);
        let mut native = self.native.lock().unwrap();
        drop(trees);
        native.retiring.retain(|_, slot| slot.strong_count() > 0);
        native
            .preferred
            .retain(|_, (_, owner)| owner.strong_count() > 0);
        let mut retained = Retired::default();
        for (path, reservation) in tree.directories {
            let mut routes = self.inbox.routes.lock().unwrap();
            let links = routes.get_mut(&path).unwrap();
            links.retain(|route| !Arc::ptr_eq(&route.scope, &tree.scope));
            let release = cfg!(target_os = "linux") && links.is_empty()
                || cfg!(target_os = "macos")
                    && path == tree.scope.canonical
                    && !links.iter().any(|r| r.scope.canonical == path);
            if links.is_empty() {
                routes.remove(&path);
                Arc::make_mut(&mut self.inbox.pending.lock().unwrap().identities).remove(&path);
            }
            drop(routes);
            if release && let Some(permit) = native.remove(&path) {
                let slot = Arc::new(Mutex::new(Some(permit)));
                native.preferred.insert(
                    reservation.id,
                    (path.clone(), Arc::downgrade(&retained.owner)),
                );
                native.retiring.insert(path, Arc::downgrade(&slot));
                retained.permits.push(slot);
            }
            retained.directories.push(reservation);
        }
        retained
    }

    fn add(
        &self,
        scope: &Arc<Scope>,
        path: &Path,
        id: Identity,
        retained: &mut Retired,
    ) -> Result<(), Coverage> {
        let root = scope.root.as_ref();
        let reservation = self
            .budget
            .renew(id, &mut retained.directories)
            .ok_or(Coverage::Snapshot("Folder limit reached"))?;
        let mut trees = self.trees.lock().unwrap();
        let tree = trees
            .get_mut(root)
            .filter(|tree| Arc::ptr_eq(scope, &tree.scope))
            .ok_or(UNSUPPORTED)?;
        let canonical = if path == root {
            tree.scope.canonical.clone()
        } else {
            tree.scope.canonical.join(path.strip_prefix(root).unwrap())
        };
        let mut native = self.native.lock().unwrap();
        let mut routes = self.inbox.routes.lock().unwrap();
        let links = routes.entry(canonical.clone()).or_default();
        let covered = |route: &Route| !route.invalid && route.id == id;
        let install = cfg!(target_os = "linux") && !links.iter().any(covered)
            || cfg!(target_os = "macos")
                && path == root
                && !links
                    .iter()
                    .any(|r| r.scope.canonical == canonical && covered(r));
        Arc::make_mut(&mut self.inbox.pending.lock().unwrap().identities)
            .insert(canonical.clone(), id);
        links.push(Route {
            invalid: false,
            scope: tree.scope.clone(),
            id,
        });
        drop(routes);
        tree.directories.push((canonical.clone(), reservation));
        drop(trees);
        if install && let Err(reason) = native.add(&canonical, id, &self.inbox, retained) {
            if let Some(links) = self.inbox.routes.lock().unwrap().get_mut(&canonical) {
                for link in links
                    .iter_mut()
                    .filter(|link| Arc::ptr_eq(&link.scope, scope))
                {
                    link.invalid = true;
                }
            }
            return Err(reason);
        }
        Ok(())
    }
}

// notify's Linux Drop only queues shutdown. Wait for explicit unwatch
// acknowledgements before making the last reservations available again.
impl Drop for Registry {
    fn drop(&mut self) {
        let roots: Vec<_> = self.trees.get_mut().unwrap().keys().cloned().collect();
        for root in roots {
            self.remove(&root, None, &AtomicBool::new(false));
        }
    }
}

#[derive(Clone)]
pub struct Client {
    registry: Weak<Registry>,
    depth: Depth,
    devices: crate::session::Roots,
}

impl Client {
    #[cfg(test)]
    pub fn inject(&self, event: Event) {
        self.registry.upgrade().unwrap().inbox.record(Ok(event));
    }

    pub fn begin(&self, root: &Path, cancelled: &AtomicBool) -> Pass {
        let mut retained = Retired::default();
        let registered = self
            .registry
            .upgrade()
            .ok_or(UNSUPPORTED)
            .and_then(|registry| {
                retained = registry.remove(root, None, cancelled);
                drop(registry);
                if cancelled.load(Ordering::Acquire) {
                    return Err(UNSUPPORTED);
                }
                let id = directory_identity(root).ok_or(Coverage::Unavailable)?;
                if self
                    .devices
                    .devices
                    .get(root)
                    .is_some_and(|dev| *dev != id.0)
                {
                    return Err(Coverage::Unavailable);
                }
                let scope = Arc::new(Scope {
                    root: root.into(),
                    canonical: root.canonicalize().map_err(|_| Coverage::Unavailable)?,
                    id,
                    active: AtomicBool::new(true),
                });
                let registry = self.registry.upgrade().ok_or(UNSUPPORTED)?;
                let mut trees = registry.trees.lock().unwrap();
                if cancelled.load(Ordering::Acquire) || trees.contains_key(root) {
                    return Err(UNSUPPORTED);
                }
                trees.insert(
                    root.to_owned(),
                    Tree {
                        scope: scope.clone(),
                        directories: Vec::new(),
                    },
                );
                Ok(scope)
            });
        Pass {
            client: self.clone(),
            root: root.into(),
            registered,
            retained,
        }
    }
}

pub struct Pass {
    retained: Retired,
    client: Client,
    root: PathBuf,
    registered: Result<Arc<Scope>, Coverage>,
}

impl Pass {
    pub fn before(&mut self, path: &Path, identity: Option<Identity>) {
        let Ok(scope) = &self.registered else { return };
        let Some(registry) = self.client.registry.upgrade() else {
            return;
        };
        let id = identity.unwrap_or(scope.id);
        if let Err(reason) = registry.add(scope, path, id, &mut self.retained) {
            registry.remove(&self.root, Some(scope), &AtomicBool::new(false));
            self.retained = Retired::default();
            self.registered = Err(reason);
        }
    }

    pub fn discovered(self, complete: Option<bool>) {
        let registry = self.client.registry.clone();
        let root = self.root.clone();
        let status = self.finish(complete);
        if let Some(registry) = registry.upgrade() {
            let _ = registry.status.send((root, status));
        }
    }

    pub fn finish(self, complete: Option<bool>) -> Coverage {
        let status = match (complete, &self.registered) {
            (None, _) => Coverage::Unavailable,
            (Some(false), _) => INCOMPLETE,
            (_, Err(reason)) => *reason,
            (_, Ok(scope))
                if scope.active() && directory_identity(&self.root) == Some(scope.id) =>
            {
                Coverage::Watching(self.client.depth)
            }
            _ => Coverage::Unavailable,
        };
        if !matches!(status, Coverage::Watching(_))
            && let Ok(scope) = &self.registered
            && let Some(registry) = self.client.registry.upgrade()
        {
            registry.remove(&self.root, Some(scope), &AtomicBool::new(false));
        }
        status
    }
}

pub struct Updates {
    pub arrivals: mpsc::Receiver<(Change, Arc<Scope>)>,
    signals: Arc<Signals>,
    pub status: mpsc::Receiver<(PathBuf, Coverage)>,
}

impl Updates {
    pub fn take_dirty(&self) -> HashMap<PathBuf, Arc<Scope>> {
        std::mem::take(&mut *self.signals.dirty.lock().unwrap())
    }
}

impl WatchWorkers {
    pub fn recursive(&self, roots: crate::session::Roots, repaint: Repaint) -> Option<Watch> {
        let slot = self.slot()?;
        let workers = self.pool.workers()?;
        let (mut watch, send) = Watch::channel();
        let (emit, arrivals) = mpsc::sync_channel(256);
        let pending = Arc::new(Mutex::new(Pending {
            options: roots.options,
            ..Default::default()
        }));
        let ready = workers.ready(self.paused);
        let (status, received) = mpsc::channel();
        let signals = Arc::new(Signals::default());
        let registry = Arc::new(Registry {
            native: Mutex::new(Native {
                #[cfg(target_os = "linux")]
                shared: self.pool.native.clone(),
                #[cfg(target_os = "macos")]
                count: self.streams.clone(),
                ..Default::default()
            }),
            trees: Mutex::default(),
            budget: self.budget.clone(),
            inbox: Arc::new(Inbox {
                #[cfg(target_os = "macos")]
                skip_folder_rescans: self.skip_folder_rescans.clone(),
                pending: pending.clone(),
                ready: ready.clone(),
                send: emit,
                depth: roots.options.depth,
                signals: signals.clone(),
                routes: Mutex::default(),
                repaint: repaint.clone(),
            }),
            status,
            _slot: slot.clone(),
        });
        watch.registration.recursive = Some(Client {
            registry: Arc::downgrade(&registry),
            depth: roots.options.depth,
            devices: roots,
        });
        watch.trees = Some(Updates {
            arrivals,
            signals,
            status: received,
        });
        let delivery = Delivery {
            slot,
            recursive: Some(registry.inbox.clone()),
            rescan: watch.rescan.clone(),
            pending: pending.clone(),
            ready: ready.clone(),
            cancelled: watch.cancelled.clone(),
            send,
            repaint: Arc::new(repaint),
            metadata: Box::new(Path::metadata),
            identities: Arc::default(),
        };
        watch.lease = Some(workers.install(registry, delivery));
        Some(watch)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_second_canonical_path_for_one_native_identity_cannot_displace_the_first() {
        let first = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let mut roots =
            crate::session::RootSet::from([(0, first.path().into()), (1, other.path().into())]);
        roots.options.depth = Depth::Recursive;
        let watch = WatchWorkers::default()
            .recursive(Arc::new(roots), Repaint::current(&Default::default()))
            .unwrap();
        let client = watch.registration().recursive.unwrap();
        let cancelled = AtomicBool::new(false);
        let mut initial = client.begin(first.path(), &cancelled);
        initial.before(first.path(), None);
        assert!(matches!(initial.finish(Some(true)), Coverage::Watching(_)));
        // Simulate a bind mount without touching system mounts.
        let mut alias = client.begin(other.path(), &cancelled);
        alias.before(other.path(), directory_identity(first.path()));
        assert!(matches!(alias.finish(Some(true)), Coverage::Snapshot(_)));
        // F5 starts both walks. The snapshot can reach its listing first
        // while the original registration is detached for renewal.
        let mut renewing = client.begin(first.path(), &cancelled);
        let mut retry = client.begin(other.path(), &cancelled);
        retry.before(other.path(), directory_identity(first.path()));
        renewing.before(first.path(), None);
        assert!(matches!(retry.finish(Some(true)), Coverage::Snapshot(_)));
        assert!(matches!(renewing.finish(Some(true)), Coverage::Watching(_)));
        client.inject(Event::new(EventKind::Other).set_flag(notify::event::Flag::Rescan));
        let dirty = watch.trees.as_ref().unwrap().take_dirty();
        assert_eq!(dirty.len(), 1);
        assert!(dirty.contains_key(first.path()));
        // A failed renewal releases the preference along with its permit.
        client.begin(first.path(), &cancelled).finish(None);
        let mut retry = client.begin(other.path(), &cancelled);
        retry.before(other.path(), directory_identity(first.path()));
        assert!(matches!(retry.finish(Some(true)), Coverage::Watching(_)));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn concurrent_alias_refresh_reuses_the_last_retiring_stream_slot() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let alias = root.join("alias");
        std::os::unix::fs::symlink(root, &alias).unwrap();
        let mut roots = crate::session::RootSet::from([(0, root.to_owned()), (1, alias.clone())]);
        roots.options.depth = Depth::Recursive;
        let watch = WatchWorkers::default()
            .recursive(Arc::new(roots), Repaint::current(&Default::default()))
            .unwrap();
        let client = watch.registration().recursive.unwrap();
        // Simulate 63 unrelated streams while both aliases compete for the last one.
        client
            .registry
            .upgrade()
            .unwrap()
            .native
            .lock()
            .unwrap()
            .count
            .store(63, Ordering::Relaxed);
        let cancelled = AtomicBool::new(false);
        for path in [root, &alias] {
            let mut initial = client.begin(path, &cancelled);
            initial.before(path, None);
            assert!(matches!(initial.finish(Some(true)), Coverage::Watching(_)));
        }
        let mut first = client.begin(root, &cancelled);
        let mut second = client.begin(&alias, &cancelled);
        first.before(root, None);
        second.before(&alias, None);
        assert!(matches!(first.finish(Some(true)), Coverage::Watching(_)));
        assert!(matches!(second.finish(Some(true)), Coverage::Watching(_)));
    }

    #[test]
    fn moving_a_watched_ancestor_rechecks_nested_inputs_but_ignores_unrelated_roots() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let child = root.join("child");
        let nested = child.join("nested");
        std::fs::create_dir_all(&nested).unwrap();
        let other = tempfile::tempdir().unwrap();
        let mut roots = crate::session::RootSet::from([
            (0, root.to_owned()),
            (1, nested.clone()),
            (2, other.path().to_owned()),
        ]);
        roots.options.depth = Depth::Recursive;
        let watch = WatchWorkers::default()
            .recursive(Arc::new(roots), Repaint::current(&Default::default()))
            .unwrap();
        let client = watch.registration().recursive.unwrap();
        for path in [root, &nested, other.path()] {
            let mut pass = client.begin(path, &AtomicBool::new(false));
            pass.before(path, None);
            if path == root {
                pass.before(&child, directory_identity(&child));
                pass.before(&nested, directory_identity(&nested));
            }
            assert!(matches!(pass.finish(Some(true)), Coverage::Watching(_)));
        }
        for event in [
            Event::new(EventKind::Other).set_info("root changed"),
            Event::new(EventKind::Modify(ModifyKind::Name(RenameMode::From))),
        ] {
            client.inject(event.add_path(child.canonicalize().unwrap()));
            assert_eq!(
                watch
                    .trees
                    .as_ref()
                    .unwrap()
                    .take_dirty()
                    .into_keys()
                    .collect::<std::collections::HashSet<_>>(),
                std::collections::HashSet::from([root.to_owned(), nested.clone()])
            );
        }
    }

    #[test]
    fn concurrent_retry_does_not_take_a_healthy_roots_reservation() {
        let root = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let budget = Budget::new(1);
        let window = |path: &Path| {
            let mut roots = crate::session::RootSet::from([(0, path.to_owned())]);
            roots.options.depth = Depth::Recursive;
            WatchWorkers {
                budget: budget.clone(),
                ..Default::default()
            }
            .recursive(Arc::new(roots), Repaint::current(&Default::default()))
            .unwrap()
        };
        let first = window(root.path());
        let second = window(other.path());
        let cancelled = AtomicBool::new(false);
        let client = first.registration().recursive.unwrap();
        let mut initial = client.begin(root.path(), &cancelled);
        initial.before(root.path(), None);
        assert!(matches!(initial.finish(Some(true)), Coverage::Watching(_)));
        let mut refreshing = client.begin(root.path(), &cancelled);
        let mut retry = second
            .registration()
            .recursive
            .unwrap()
            .begin(other.path(), &cancelled);
        retry.before(other.path(), None);
        assert!(matches!(
            retry.finish(Some(true)),
            Coverage::Snapshot("Folder limit reached")
        ));
        refreshing.before(root.path(), None);
        assert!(matches!(
            refreshing.finish(Some(true)),
            Coverage::Watching(_)
        ));
    }

    #[test]
    fn cancelled_walk_finishing_late_cannot_detach_a_replacement() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let mut roots = crate::session::RootSet::from([(0, root.to_owned())]);
        roots.options.depth = Depth::Recursive;
        let watch = WatchWorkers::default()
            .recursive(Arc::new(roots), Repaint::current(&Default::default()))
            .unwrap();
        let client = watch.registration().recursive.unwrap();
        let mut old = client.begin(root, &AtomicBool::new(false));
        old.before(root, None);
        let mut current = client.begin(root, &AtomicBool::new(false));
        current.before(root, None);
        old.before(root, None);
        old.finish(None);
        assert!(matches!(current.finish(Some(true)), Coverage::Watching(_)));
        client.inject(Event::new(EventKind::Other).set_flag(notify::event::Flag::Rescan));
        assert!(
            watch
                .trees
                .as_ref()
                .unwrap()
                .take_dirty()
                .contains_key(root)
        );
    }

    #[test]
    fn concurrent_windows_share_distinct_directories_until_the_last_subscription_retires() {
        let budget = Budget::new(2);
        let first = budget.reserve((1, 10)).unwrap();
        let other = budget.clone();
        let second = std::thread::spawn(move || {
            let shared = other.reserve((1, 10)).unwrap();
            let child = other.reserve((1, 11)).unwrap();
            (shared, child)
        })
        .join()
        .unwrap();
        drop(first);
        assert!(budget.reserve((2, 10)).is_none());
        drop(second.0);
        let third = budget.reserve((2, 10)).unwrap();
        assert!(budget.reserve((1, 10)).is_none());
        drop((third, second.1));
        assert!(budget.reserve((1, 10)).is_some());
    }
}
