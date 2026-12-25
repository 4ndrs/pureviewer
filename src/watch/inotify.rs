use super::*;
use notify::{RecursiveMode, Watcher};
use std::collections::{BTreeMap, HashSet};

type Identity = (u64, u64);
type Handler = Box<dyn FnMut(notify::Result<Event>) + Send>;

#[derive(Default)]
struct Routes {
    next: usize,
    subscribers: BTreeMap<PathBuf, HashSet<usize>>,
    handlers: HashMap<usize, Handler>,
}

impl Routes {
    fn detach(&mut self, path: &Path, id: usize) -> bool {
        if let Some(ids) = self.subscribers.get_mut(path)
            && ids.remove(&id)
            && ids.is_empty()
        {
            self.subscribers.remove(path);
            true
        } else {
            false
        }
    }

    fn record(&mut self, result: notify::Result<Event>) {
        match result {
            Err(_) => {
                for handler in self.handlers.values_mut() {
                    handler(Err(notify::Error::generic(
                        "Folder notifications unavailable",
                    )));
                }
            }
            Ok(event) if event.need_rescan() => {
                for handler in self.handlers.values_mut() {
                    handler(Ok(event.clone()));
                }
            }
            Ok(event) => {
                if matches!(event.kind, EventKind::Access(kind) if kind != AccessKind::Close(AccessMode::Write))
                {
                    return;
                }
                // A move may name two subscribed parents. Preserve the pair,
                // sending it only once to each interested collection.
                let mut ids = HashSet::new();
                for path in &event.paths {
                    for key in [Some(path.as_path()), path.parent()].into_iter().flatten() {
                        if let Some(subscribed) = self.subscribers.get(key) {
                            ids.extend(subscribed.iter().copied());
                        }
                    }
                }
                // A shallow parent may report a move of an unwatched
                // intermediate directory. Descendant subscriptions need
                // the affected path even when no one watches it directly.
                if matches!(
                    event.kind,
                    EventKind::Remove(_) | EventKind::Modify(ModifyKind::Name(RenameMode::From))
                ) && let Some(path) = event.paths.first()
                {
                    let lost = self
                        .subscribers
                        .range(path.clone()..)
                        .take_while(|(root, _)| root.starts_with(path))
                        .filter(|(root, _)| *root != path)
                        .flat_map(|(_, subscribed)| subscribed.iter().copied())
                        .collect::<HashSet<_>>();
                    for id in lost {
                        self.handlers.get_mut(&id).unwrap()(Ok(Event::new(EventKind::Other)
                            .set_info("root changed")
                            .add_path(path.clone())));
                    }
                }
                for id in ids {
                    self.handlers.get_mut(&id).unwrap()(Ok(event.clone()));
                }
            }
        }
    }
}

// The native event loop acknowledges watch and unwatch synchronously.
// Lend it to one caller without holding any routing or admission locks
// across filesystem calls. A blocked mount must leave discovery usable.
#[derive(Default)]
pub(super) struct Shared {
    routes: Arc<Mutex<Routes>>,
    state: Mutex<State>,
    ready: std::sync::Condvar,
}

type Permit = recursive::NativePermit;

struct State {
    native: Option<Native>,
    retired: Vec<(PathBuf, Option<Permit>)>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            native: Some(Native::default()),
            retired: Vec::new(),
        }
    }
}

impl Shared {
    fn acquire(&self, contended: bool) -> Option<Native> {
        // Allow concurrently refreshed roots to finish ordinary registrations.
        // On contention the caller keeps the listing as a Snapshot.
        if contended {
            // A large selection pays the contention timeout once.
            return self.state.lock().unwrap().native.take();
        }
        let (mut state, _) = self
            .ready
            .wait_timeout_while(
                self.state.lock().unwrap(),
                Duration::from_millis(25),
                |state| state.native.is_none(),
            )
            .unwrap();
        state.native.take()
    }

    fn release(&self, mut native: Native) {
        loop {
            let mut state = self.state.lock().unwrap();
            let Some((path, _permit)) = state.retired.pop() else {
                state.native = Some(native);
                self.ready.notify_one();
                return;
            };
            drop(state);
            if !self.routes.lock().unwrap().subscribers.contains_key(&path) {
                native.remove(&path);
            }
        }
    }

    fn unwatch(&self, path: &Path, permit: Option<Permit>) -> Option<Permit> {
        let mut state = self.state.lock().unwrap();
        let Some(mut native) = state.native.take() else {
            // Keep the reservation until the native owner can remove the mark.
            state.retired.push((path.to_owned(), permit));
            return None;
        };
        drop(state);
        if !self.routes.lock().unwrap().subscribers.contains_key(path) {
            native.remove(path);
        }
        self.release(native);
        permit
    }
}

#[derive(Default)]
struct Native {
    watcher: Option<notify::RecommendedWatcher>,
    #[cfg(test)]
    stall: Option<(mpsc::Sender<()>, mpsc::Receiver<()>)>,
    paths: HashMap<Identity, PathBuf>,
    marks: HashMap<PathBuf, Identity>,
}

impl Native {
    fn remove(&mut self, path: &Path) {
        if let Some(id) = self.marks.remove(path) {
            self.paths.remove(&id);
            let _ = self.watcher.as_mut().unwrap().unwatch(path);
        }
    }

    fn invalidate(&mut self, routes: &Mutex<Routes>, path: &Path) {
        let mut routes = routes.lock().unwrap();
        for id in routes.subscribers.remove(path).into_iter().flatten() {
            routes.handlers.get_mut(&id).unwrap()(Ok(Event::new(EventKind::Other)
                .set_info("root changed")
                .add_path(path.to_owned())));
        }
        drop(routes);
        self.remove(path);
    }

    fn add(
        &mut self,
        routes: &Arc<Mutex<Routes>>,
        id: usize,
        path: &Path,
        identity: Identity,
    ) -> notify::Result<()> {
        if let Some(previous) = self.paths.get(&identity).cloned()
            && previous != path
        {
            // A second spelling of a live inode would redirect the first
            // descriptor. Only retire it if the directory actually moved.
            if directory_identity(&previous) == Some(identity) {
                return Err(notify::Error::generic(
                    "Directory already registered under another path",
                ));
            }
            self.invalidate(routes, &previous);
        }
        if self.marks.get(path).is_some_and(|old| *old != identity) {
            self.invalidate(routes, path);
        }
        #[cfg(test)]
        if let Some((started, stall)) = self.stall.take() {
            started.send(()).unwrap();
            let _ = stall.recv();
        }
        if self.watcher.is_none() {
            let routes = routes.clone();
            self.watcher = Some(notify::recommended_watcher(move |event| {
                routes.lock().unwrap().record(event)
            })?);
        }
        routes
            .lock()
            .unwrap()
            .subscribers
            .entry(path.to_owned())
            .or_default()
            .insert(id);
        // Reinstall even an existing mark. A move can retire it in notify
        // before any other subscriber has had a chance to refresh.
        let result = self
            .watcher
            .as_mut()
            .unwrap()
            .watch(path, RecursiveMode::NonRecursive);
        if result.is_ok() {
            self.paths.insert(identity, path.to_owned());
            self.marks.insert(path.to_owned(), identity);
        } else {
            routes.lock().unwrap().detach(path, id);
        }
        result
    }
}

pub(super) struct Subscription {
    shared: Arc<Shared>,
    id: usize,
    paths: HashSet<PathBuf>,
    contended: bool,
}

impl Subscription {
    pub(super) fn new(shared: &Arc<Shared>, handler: Handler) -> Self {
        let mut routes = shared.routes.lock().unwrap();
        let id = routes.next;
        routes.next += 1;
        routes.handlers.insert(id, handler);
        Self {
            shared: shared.clone(),
            id,
            paths: HashSet::new(),
            contended: false,
        }
    }

    pub(super) fn watch(&mut self, path: &Path) -> notify::Result<()> {
        let identity = directory_identity(path).ok_or_else(notify::Error::path_not_found)?;
        let Some(mut native) = self.shared.acquire(self.contended) else {
            self.contended = true;
            return Err(notify::Error::generic("Folder registration busy"));
        };
        self.contended = false;
        let result = native.add(&self.shared.routes, self.id, path, identity);
        self.shared.release(native);
        if result.is_ok() {
            self.paths.insert(path.to_owned());
        }
        result
    }

    pub(super) fn unwatch(&mut self, path: &Path, permit: Option<Permit>) -> Option<Permit> {
        self.paths.remove(path);
        if self.shared.routes.lock().unwrap().detach(path, self.id) {
            self.shared.unwatch(path, permit)
        } else {
            permit
        }
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        for path in std::mem::take(&mut self.paths) {
            self.unwatch(&path, None);
        }
        self.shared.routes.lock().unwrap().handlers.remove(&self.id);
    }
}

// Exercise contention at the notify boundary with the platform's real
// watcher. Only the first registration is stalled.
#[cfg(test)]
#[test]
fn a_stalled_native_registration_does_not_hold_other_tabs() {
    let first = tempfile::tempdir().unwrap();
    let second = tempfile::tempdir().unwrap();
    let shared = Arc::new(Shared::default());
    let (release, stalled) = mpsc::channel();
    let (started, entered) = mpsc::channel();
    shared.state.lock().unwrap().native.as_mut().unwrap().stall = Some((started, stalled));
    let blocked = shared.clone();
    let stalled = std::thread::spawn(move || {
        let mut subscription = Subscription::new(&blocked, Box::new(|_| {}));
        subscription.watch(first.path()).unwrap();
    });
    entered.recv_timeout(Duration::from_secs(2)).unwrap();
    let (send, receive) = mpsc::channel();
    let other = shared.clone();
    let path = second.path().to_owned();
    let tab = std::thread::spawn(move || {
        let mut subscription = Subscription::new(&other, Box::new(|_| {}));
        let unavailable = subscription.watch(&path).is_err();
        drop(subscription);
        let _ = send.send(unavailable);
    });
    let outcome = receive.recv_timeout(Duration::from_secs(1));
    release.send(()).unwrap();
    stalled.join().unwrap();
    tab.join().unwrap();
    assert_eq!(outcome, Ok(true));
    let mut retry = Subscription::new(&shared, Box::new(|_| {}));
    retry.watch(second.path()).unwrap();
}
