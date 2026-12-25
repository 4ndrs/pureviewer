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

    fn reserve(&self, id: Identity) -> Option<Reservation> {
        let mut counts = self.counts.lock().unwrap();
        if counts.len() == self.limit && !counts.contains_key(&id) {
            return None;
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
use std::{collections::HashSet, sync::Weak};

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
    scope: Arc<Scope>,
    id: Identity,
}

#[derive(Default)]
struct Signals {
    dirty: Mutex<HashSet<PathBuf>>,
}

pub(super) struct Inbox {
    pending: Arc<Mutex<Pending>>,
    ready: Arc<Condvar>,
    send: mpsc::SyncSender<(Change, Arc<Scope>)>,
    depth: Depth,
    signals: Arc<Signals>,
    routes: Mutex<HashMap<PathBuf, Vec<Route>>>,
    repaint: Repaint,
}

impl Inbox {
    fn signal(&self, scope: &Scope) {
        if scope.active()
            && self
                .signals
                .dirty
                .lock()
                .unwrap()
                .insert(scope.root.to_path_buf())
        {
            self.repaint.request();
        }
    }

    fn record(&self, event: notify::Result<Event>) {
        let routes = self.routes.lock().unwrap();
        let Ok(event) = event else {
            for route in routes.values().flatten() {
                self.signal(&route.scope);
            }
            return;
        };
        if event.need_rescan() || matches!(event.info(), Some("mount" | "root changed")) {
            for route in routes.values().flatten() {
                self.signal(&route.scope);
            }
            return;
        }
        if matches!(event.kind, EventKind::Access(kind) if kind != AccessKind::Close(AccessMode::Write))
        {
            return;
        }
        let mut aliases = HashMap::new();
        for path in &event.paths {
            if let Some(known) = routes.get(path) {
                for route in known {
                    self.signal(&route.scope);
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
        let Some(parent) = path.parent() else { return };
        let Some(routes) = self.routes.lock().unwrap().get(parent).cloned() else {
            return;
        };
        let metadata = path.metadata();
        let directory = metadata.as_ref().is_ok_and(|m| m.is_dir())
            && path.symlink_metadata().is_ok_and(|m| m.is_dir());
        let present = match metadata {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
            Ok(file) if !file.is_file() => false,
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
        for Route { scope, id } in routes {
            if !scope.active() {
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
            if self.send.send((change, scope)).is_ok() {
                self.repaint.request();
            }
        }
    }
}

#[derive(Default)]
struct Native {
    #[cfg(target_os = "linux")]
    watcher: Option<notify::RecommendedWatcher>,
    #[cfg(target_os = "macos")]
    streams: HashMap<PathBuf, notify::RecommendedWatcher>,
}

impl Native {
    fn add(&mut self, path: &Path, inbox: &Arc<Inbox>) -> notify::Result<()> {
        let inbox = inbox.clone();
        let start = || notify::recommended_watcher(move |event| inbox.record(event));
        #[cfg(target_os = "linux")]
        {
            if self.watcher.is_none() {
                self.watcher = Some(start()?);
            }
            self.watcher
                .as_mut()
                .unwrap()
                .watch(path, RecursiveMode::NonRecursive)?;
        }
        #[cfg(target_os = "macos")]
        {
            let mut stream = start()?;
            stream.watch(path, RecursiveMode::Recursive)?;
            self.streams.insert(path.to_owned(), stream);
        }
        Ok(())
    }

    fn remove(&mut self, path: &Path) {
        #[cfg(target_os = "linux")]
        if let Some(watcher) = &mut self.watcher {
            let _ = watcher.unwatch(path);
        }
        #[cfg(target_os = "macos")]
        self.streams.remove(path);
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
    fn remove(&self, root: &Path, expected: Option<&Arc<Scope>>, cancelled: &AtomicBool) {
        let mut trees = self.trees.lock().unwrap();
        if cancelled.load(Ordering::Acquire)
            || expected.is_some_and(|scope| {
                trees
                    .get(root)
                    .is_none_or(|tree| !Arc::ptr_eq(&tree.scope, scope))
            })
        {
            return;
        }
        let Some(tree) = trees.remove(root) else {
            return;
        };
        tree.scope.active.store(false, Ordering::Release);
        self.inbox.signals.dirty.lock().unwrap().remove(root);
        let mut native = self.native.lock().unwrap();
        drop(trees);
        for (path, _reservation) in tree.directories {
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
            if release {
                native.remove(&path);
            }
        }
    }

    fn add(&self, scope: &Arc<Scope>, path: &Path, id: Identity) -> Result<(), Coverage> {
        let root = scope.root.as_ref();
        let reservation = self
            .budget
            .reserve(id)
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
        let install = cfg!(target_os = "linux") && links.is_empty()
            || cfg!(target_os = "macos")
                && path == root
                && !links.iter().any(|r| r.scope.canonical == canonical);
        Arc::make_mut(&mut self.inbox.pending.lock().unwrap().identities)
            .insert(canonical.clone(), id);
        links.push(Route {
            scope: tree.scope.clone(),
            id,
        });
        drop(routes);
        tree.directories.push((canonical.clone(), reservation));
        drop(trees);
        if install {
            native.add(&canonical, &self.inbox).map_err(|error| {
                if matches!(error.kind, notify::ErrorKind::MaxFilesWatch) {
                    Coverage::Snapshot("System watch limit reached")
                } else {
                    UNSUPPORTED
                }
            })?;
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
        let registered = self
            .registry
            .upgrade()
            .ok_or(UNSUPPORTED)
            .and_then(|registry| {
                registry.remove(root, None, cancelled);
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
        }
    }
}

pub struct Pass {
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
        if let Err(reason) = registry.add(scope, path, id) {
            registry.remove(&self.root, Some(scope), &AtomicBool::new(false));
            self.registered = Err(reason);
        }
    }

    pub fn discovered(self, complete: Option<bool>) {
        if let Some(registry) = self.client.registry.upgrade() {
            let root = self.root.clone();
            let status = self.finish(complete);
            let _ = registry.status.send((root, status));
        }
    }

    pub fn finish(self, complete: Option<bool>) -> Coverage {
        let Some(registry) = self.client.registry.upgrade() else {
            return UNSUPPORTED;
        };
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
    pub fn take_dirty(&self) -> HashSet<PathBuf> {
        std::mem::take(&mut *self.signals.dirty.lock().unwrap())
    }
}

impl WatchWorkers {
    pub fn recursive(&self, roots: crate::session::Roots, repaint: Repaint) -> Option<Watch> {
        let slot = self.slot()?;
        let (stop, closed) = mpsc::channel();
        let (mut watch, send) = Watch::channel(stop);
        let (emit, arrivals) = mpsc::sync_channel(256);
        let pending = Arc::new(Mutex::new(Pending::default()));
        let ready = Arc::new(Condvar::new());
        let (status, received) = mpsc::channel();
        let signals = Arc::new(Signals::default());
        let registry = Arc::new(Registry {
            native: Mutex::default(),
            trees: Mutex::default(),
            budget: self.1.clone(),
            inbox: Arc::new(Inbox {
                pending: pending.clone(),
                ready: ready.clone(),
                send: emit,
                depth: roots.depth,
                signals: signals.clone(),
                routes: Mutex::default(),
                repaint: repaint.clone(),
            }),
            status,
            _slot: slot.clone(),
        });
        watch.registration.recursive = Some(Client {
            registry: Arc::downgrade(&registry),
            depth: roots.depth,
            devices: roots,
        });
        watch.trees = Some(Updates {
            arrivals,
            signals,
            status: received,
        });
        let delivery = Arc::new(Delivery {
            recursive: Some(registry.inbox.clone()),
            rescan: watch.rescan.clone(),
            pending: pending.clone(),
            ready: ready.clone(),
            cancelled: watch.cancelled.clone(),
            send,
            repaint: Arc::new(repaint),
            metadata: Path::metadata,
            identities: Arc::default(),
        });
        std::thread::Builder::new()
            .spawn(move || {
                let _ = closed.recv();
                drop(pending.lock().unwrap());
                ready.notify_all();
                drop(registry);
            })
            .ok()?;
        for _ in 0..2 {
            let delivery = delivery.clone();
            let slot = slot.clone();
            std::thread::Builder::new()
                .spawn(move || {
                    delivery.run();
                    drop(slot);
                })
                .ok()?;
        }
        Some(watch)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cancelled_walk_finishing_late_cannot_detach_a_replacement() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let mut roots = crate::session::RootSet::from([(0, root.to_owned())]);
        roots.depth = Depth::Recursive;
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
        assert!(watch.trees.as_ref().unwrap().take_dirty().contains(root));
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
