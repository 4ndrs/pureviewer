use super::*;
use notify::{RecursiveMode, Watcher};
use std::collections::HashSet;

type Identity = (u64, u64);
type Handler = Box<dyn FnMut(notify::Result<Event>) + Send>;

#[derive(Default)]
struct Routes {
    subscribers: HashMap<PathBuf, HashSet<usize>>,
    handlers: HashMap<usize, Handler>,
}

impl Routes {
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
                // notify also removes descendant marks after a watched
                // ancestor moves. Tabs watching only a descendant would
                // otherwise receive no event and retain a dead route.
                if matches!(
                    event.kind,
                    EventKind::Remove(_) | EventKind::Modify(ModifyKind::Name(RenameMode::From))
                ) && let Some(path) = event.paths.first()
                    && let Some(direct) = self.subscribers.get(path)
                {
                    let lost = self
                        .subscribers
                        .iter()
                        .filter(|(root, _)| root.starts_with(path))
                        .flat_map(|(_, subscribed)| subscribed.difference(direct).copied())
                        .collect::<HashSet<_>>();
                    for id in lost {
                        self.handlers.get_mut(&id).unwrap()(Ok(
                            Event::new(EventKind::Other).set_info("root changed")
                        ));
                    }
                }
                for id in ids {
                    self.handlers.get_mut(&id).unwrap()(Ok(event.clone()));
                }
            }
        }
    }
}

// One inotify instance per window. Keep routing separate because notify can
// call back while watch/unwatch waits for its acknowledgement.
#[derive(Default)]
pub(super) struct Shared {
    watcher: Option<notify::RecommendedWatcher>,
    routes: Arc<Mutex<Routes>>,
    next: usize,
    paths: HashMap<Identity, PathBuf>,
    marks: HashMap<PathBuf, Identity>,
}

impl Shared {
    fn remove(&mut self, path: &Path) {
        if let Some(id) = self.marks.remove(path) {
            self.paths.remove(&id);
            let _ = self.watcher.as_mut().unwrap().unwatch(path);
        }
    }

    fn invalidate(&mut self, path: &Path) {
        let mut routes = self.routes.lock().unwrap();
        for id in routes.subscribers.remove(path).into_iter().flatten() {
            routes.handlers.get_mut(&id).unwrap()(Err(notify::Error::path_not_found()));
        }
        drop(routes);
        self.remove(path);
    }
}

pub(super) struct Subscription {
    shared: Arc<Mutex<Shared>>,
    id: usize,
    paths: HashSet<PathBuf>,
}

impl Subscription {
    pub(super) fn new(shared: &Arc<Mutex<Shared>>, handler: Handler) -> Self {
        let mut state = shared.lock().unwrap();
        let id = state.next;
        state.next += 1;
        state.routes.lock().unwrap().handlers.insert(id, handler);
        Self {
            shared: shared.clone(),
            id,
            paths: HashSet::new(),
        }
    }

    pub(super) fn watch(&mut self, path: &Path) -> notify::Result<()> {
        let identity = directory_identity(path).ok_or_else(notify::Error::path_not_found)?;
        let mut state = self.shared.lock().unwrap();
        if let Some(previous) = state.paths.get(&identity).cloned()
            && previous != path
        {
            // A second spelling of a live inode would redirect the first
            // descriptor. Only retire it if the directory actually moved.
            if directory_identity(&previous) == Some(identity) {
                return Err(notify::Error::generic(
                    "Directory already registered under another path",
                ));
            }
            state.invalidate(&previous);
        }
        if state.marks.get(path).is_some_and(|old| *old != identity) {
            state.invalidate(path);
        }
        if state.watcher.is_none() {
            let routes = state.routes.clone();
            state.watcher = Some(notify::recommended_watcher(move |event| {
                routes.lock().unwrap().record(event)
            })?);
        }
        state
            .routes
            .lock()
            .unwrap()
            .subscribers
            .entry(path.to_owned())
            .or_default()
            .insert(self.id);
        // Reinstall even an existing mark. A move can retire it in notify
        // before any other subscriber has had a chance to refresh.
        let result = state
            .watcher
            .as_mut()
            .unwrap()
            .watch(path, RecursiveMode::NonRecursive);
        if result.is_ok() {
            state.paths.insert(identity, path.to_owned());
            state.marks.insert(path.to_owned(), identity);
            self.paths.insert(path.to_owned());
        } else {
            let mut routes = state.routes.lock().unwrap();
            let ids = routes.subscribers.get_mut(path).unwrap();
            ids.remove(&self.id);
            if ids.is_empty() {
                routes.subscribers.remove(path);
            }
        }
        result
    }

    pub(super) fn unwatch(&mut self, path: &Path) {
        self.paths.remove(path);
        let mut state = self.shared.lock().unwrap();
        let mut routes = state.routes.lock().unwrap();
        if let Some(ids) = routes.subscribers.get_mut(path)
            && ids.remove(&self.id)
            && ids.is_empty()
        {
            routes.subscribers.remove(path);
            drop(routes);
            state.remove(path);
        }
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        for path in std::mem::take(&mut self.paths) {
            self.unwatch(&path);
        }
        self.shared
            .lock()
            .unwrap()
            .routes
            .lock()
            .unwrap()
            .handlers
            .remove(&self.id);
    }
}
