#[cfg(target_os = "macos")]
mod fsevents;
mod pool;
pub mod recursive;
use crate::window::Repaint;
use notify::{
    Event, EventKind,
    event::{AccessKind, AccessMode, ModifyKind, RenameMode},
};
#[cfg(any(test, target_os = "linux"))]
mod inotify;
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

const LIMIT: usize = 1024;
const RETRIES: u8 = 4;
const QUIET: Duration = Duration::from_millis(200);

#[derive(Clone)]
struct Check {
    replaced: bool,
    observed: Instant,
    from: Option<PathBuf>,
    to: Option<PathBuf>,
    due: Instant,
    deadline: Instant,
    retries: u8,
}

impl Check {
    fn new(now: Instant) -> Self {
        Check {
            replaced: false,
            observed: now,
            from: None,
            to: None,
            due: now,
            deadline: now + Duration::from_secs(1),
            retries: 0,
        }
    }
}

#[derive(Default)]
struct Pending {
    options: pureviewer::discovery::FolderOptions,
    paths: HashMap<PathBuf, Check>,
    probing: HashMap<PathBuf, Check>,
    identities: Arc<HashMap<PathBuf, (u64, u64)>>,
    busy: BTreeSet<(u64, u64)>,
    detached: HashMap<PathBuf, Option<(u64, u64)>>,
    invalid: Arc<AtomicBool>,
    // Reclaim a retry slot without scanning a full queue in the callback.
    retrying: BTreeSet<PathBuf>,
    missed: bool,
    changed_roots: HashSet<PathBuf>,
}

impl Pending {
    fn take_missed(&mut self) -> bool {
        std::mem::take(&mut self.missed)
    }

    fn record(
        &mut self,
        aliases: &HashMap<PathBuf, Vec<PathBuf>>,
        event: Event,
        now: Instant,
    ) -> bool {
        self.missed |= event.need_rescan();
        // Native self-removal / move and FSEvents mount notifications may
        // invalidate the stream even if an inode is reused on reconnection.
        if event.info() == Some("root changed") && !event.paths.is_empty() {
            self.invalid.store(true, Ordering::Release);
            for (directory, roots) in aliases {
                if event.paths.iter().any(|path| directory.starts_with(path)) {
                    self.changed_roots.extend(roots.iter().cloned());
                }
            }
        } else if matches!(event.info(), Some("mount" | "root changed")) {
            self.invalid.store(true, Ordering::Release);
            self.missed = true;
        }
        let immediate = match event.kind {
            EventKind::Access(AccessKind::Close(AccessMode::Write)) => true,
            EventKind::Remove(_) => false,
            EventKind::Create(_) | EventKind::Modify(_) | EventKind::Any => false,
            _ => return false,
        };
        // Both lists the source first. FSEvents instead reports each end as Any.
        let paired = matches!(
            event.kind,
            EventKind::Modify(ModifyKind::Name(RenameMode::Both))
        ) && event.paths.len() == 2;
        let mut scheduled = false;
        let mut sources = HashMap::new();
        let same_directory = paired && event.paths[0].parent() == event.paths[1].parent();
        for (index, path) in event.paths.iter().enumerate() {
            if let Some(roots) = aliases.get(path) {
                let removed = matches!(
                    event.kind,
                    EventKind::Remove(_) | EventKind::Modify(ModifyKind::Name(RenameMode::From))
                ) || (paired && index == 0);
                let created = matches!(
                    event.kind,
                    EventKind::Create(_) | EventKind::Modify(ModifyKind::Name(RenameMode::To))
                ) || (paired && index == 1);
                for root in roots {
                    if removed {
                        self.invalid.store(true, Ordering::Release);
                        if self.detached.insert(root.clone(), None) != Some(None) {
                            self.changed_roots.insert(root.clone());
                        }
                    } else if created {
                        // FSEvents can report the initial creation too.
                        if self.detached.remove(root).is_some() {
                            self.changed_roots.insert(root.clone());
                        }
                    }
                }
            }
            let Some(name) = path.file_name() else {
                continue;
            };
            let Some(roots) = path.parent().and_then(|directory| aliases.get(directory)) else {
                continue;
            };
            if !self.options.includes(name) {
                continue;
            }
            // Within one folder, pair each spelling with itself. Across
            // folders there is no unique pairing if either has aliases.
            let pairable = paired && (same_directory || roots.len() == 1);
            for (slot, root) in roots.iter().enumerate() {
                let path = root.join(name);
                if self.paths.len() == LIMIT && !self.paths.contains_key(&path) {
                    self.missed = true;
                    let Some(retry) = self.retrying.pop_first() else {
                        continue;
                    };
                    self.paths.remove(&retry);
                }
                self.retrying.remove(&path);
                scheduled = true;
                // Keep the source queued for independent verification if the
                // destination is hidden, superseded or ineligible.
                let destination = paired && index == 1;
                // The delivery worker may already be probing an earlier move
                // when the next event for this name arrives.
                if let Some((active, check)) = self.probing.remove_entry(&path) {
                    self.paths.entry(active).or_insert(check);
                }
                let check = self
                    .paths
                    .entry(path.clone())
                    .or_insert_with(|| Check::new(now));
                // A → B → C displaced the old B. Following B → C would
                // redirect the old B occurrence to an unrelated image.
                if pairable && index == 0 && !check.replaced {
                    sources.insert(slot, path.clone());
                }
                check.replaced |= destination
                    || matches!(
                        event.kind,
                        EventKind::Modify(ModifyKind::Name(RenameMode::To))
                            | EventKind::Remove(_)
                            | EventKind::Create(_)
                    );
                if check.retries > 0 {
                    check.deadline = now + Duration::from_secs(1);
                    check.retries = 0;
                }
                // Writes through a still-open file don't break a move pair.
                let writing = immediate
                    || matches!(
                        event.kind,
                        EventKind::Modify(ModifyKind::Data(_) | ModifyKind::Metadata(_))
                    );
                if !writing || check.from.is_none() {
                    check.observed = now;
                    check.from = if destination && pairable {
                        sources.remove(&slot)
                    } else {
                        None
                    };
                }
                check.due = if immediate || destination || check.from.is_some() {
                    now
                } else {
                    (now + QUIET).min(check.deadline)
                };
                if destination
                    && let Some(from) = check.from.clone()
                    && let Some(source) = self.paths.get_mut(&from)
                {
                    source.to = Some(path);
                }
            }
        }
        scheduled
    }

    fn retry(&mut self, path: PathBuf, mut check: Check, now: Instant) {
        if check.retries == RETRIES || self.paths.contains_key(&path) {
            return;
        }
        if self.paths.len() == LIMIT {
            self.missed = true;
            return;
        }
        check.due = now + QUIET * (1 << check.retries);
        check.retries += 1;
        self.retrying.insert(path.clone());
        self.paths.insert(path, check);
    }

    // Serialize by physical folder, including aliases and both ends of a move.
    fn folders(&self, path: &Path, check: &Check) -> [Option<(u64, u64)>; 2] {
        [Some(path), check.from.as_deref()]
            .map(|path| self.identities.get(path?.parent()?).copied())
    }

    fn next(&self) -> Option<(&PathBuf, Instant)> {
        self.paths
            .iter()
            .filter(|(path, check)| {
                // Don't retire the source while the earlier destination
                // check is waiting for its folder to become available.
                if let Some(to) = check.to.as_ref().and_then(|to| self.paths.get(to))
                    && to.from.as_ref() == Some(path)
                    && to.observed == check.observed
                    && to.due < check.due
                {
                    return false;
                }
                self.busy.is_empty()
                    || self
                        .folders(path, check)
                        .into_iter()
                        .flatten()
                        .all(|id| !self.busy.contains(&id))
            })
            .map(|(path, check)| (path, check.due))
            .min_by_key(|(_, due)| *due)
    }

    fn take_due(&mut self, now: Instant) -> Option<(PathBuf, Check)> {
        let (path, due) = self.next()?;
        if due > now {
            return None;
        }
        let entry = self.paths.remove_entry(&path.clone())?;
        self.retrying.remove(&entry.0);
        Some(entry)
    }
}

#[derive(Clone, Default)]
pub struct WatchWorkers {
    pool: Arc<pool::Pool>,
    pub budget: recursive::Budget,
    #[cfg(target_os = "macos")]
    streams: Arc<AtomicUsize>,
    #[cfg(target_os = "macos")]
    skip_folder_rescans: Arc<AtomicBool>,
    paused: bool,
}

struct Slot(Arc<AtomicUsize>);

impl Drop for Slot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Change {
    Upsert(PathBuf),
    Remove(PathBuf),
    Rename { from: PathBuf, to: PathBuf },
}

impl From<PathBuf> for Change {
    fn from(path: PathBuf) -> Self {
        Self::Upsert(path)
    }
}

#[cfg(test)]
impl From<&str> for Change {
    fn from(path: &str) -> Self {
        Self::Upsert(path.into())
    }
}

#[derive(Default)]
pub enum Loss {
    #[default]
    None,
    Roots(HashSet<PathBuf>),
    All,
}

#[derive(Default)]
struct Rescan(Mutex<Loss>);

impl Rescan {
    fn request(&self, repaint: &Repaint, loss: Loss) {
        let mut pending = self.0.lock().unwrap();
        let wake = matches!(*pending, Loss::None);
        match (&mut *pending, loss) {
            (Loss::All, _) => return,
            (Loss::Roots(current), Loss::Roots(more)) => current.extend(more),
            (current, loss) => *current = loss,
        }
        drop(pending);
        if wake {
            repaint.request();
        }
    }
}

#[derive(Clone, Default)]
pub struct Registration {
    pub recursive: Option<recursive::Client>,
    invalid: Arc<AtomicBool>,
    identities: Arc<HashMap<PathBuf, (u64, u64)>>,
    #[cfg(test)]
    synthetic: bool,
}

impl Registration {
    pub fn registered(&self, root: &Path) -> bool {
        #[cfg(test)]
        if self.synthetic {
            return true;
        }
        self.identities.contains_key(root)
    }

    pub fn device(&self, root: &Path) -> Option<u64> {
        self.identities.get(root).map(|id| id.0)
    }

    // Called only on the refresh worker. A restored folder may have the
    // old path but a different device or inode.
    pub fn covers(&self, roots: &[PathBuf]) -> bool {
        #[cfg(test)]
        if self.synthetic {
            return true;
        }
        !self.invalid.load(Ordering::Acquire)
            && roots.iter().all(|root| {
                self.identities
                    .get(root)
                    .is_some_and(|id| directory_identity(root) == Some(*id))
            })
    }
}

pub struct Watch {
    lease: Option<pool::Lease>,
    pub trees: Option<recursive::Updates>,
    registration: Registration,
    rescan: Arc<Rescan>,
    arrivals: mpsc::Receiver<Change>,
    cancelled: Arc<AtomicBool>,
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

impl Watch {
    // Called after the new shallow stream starts and before the last
    // drain of the old one. A completed check has either sent its reply
    // or still holds its physical folder in busy, including both ends
    // of an in-flight move.
    pub fn unfinished_roots(&self) -> HashSet<PathBuf> {
        let Some(lease) = &self.lease else {
            return Default::default();
        };
        let queue = lease.delivery.pending.lock().unwrap();
        let mut roots: HashSet<_> = queue
            .paths
            .keys()
            .filter_map(|path| path.parent().map(Path::to_owned))
            .collect();
        if !queue.busy.is_empty() {
            for (root, id) in queue.identities.iter() {
                if queue.busy.contains(id) {
                    roots.insert(root.clone());
                }
            }
        }
        roots
    }

    pub fn pause(&self, paused: bool) {
        if let Some(lease) = &self.lease {
            lease.delivery.ready.pause(paused);
        }
    }

    fn channel() -> (Self, mpsc::SyncSender<Change>) {
        let (send, arrivals) = mpsc::sync_channel(256);
        (
            Self {
                registration: Registration::default(),
                lease: None,
                trees: None,
                rescan: Arc::default(),
                arrivals,
                cancelled: Arc::default(),
            },
            send,
        )
    }

    pub fn registration(&self) -> Registration {
        self.registration.clone()
    }

    pub fn inactive() -> Self {
        Self::channel().0
    }

    #[cfg(test)]
    pub fn synthetic() -> (Self, mpsc::SyncSender<Change>) {
        let (mut watch, send) = Self::channel();
        watch.registration.synthetic = true;
        (watch, send)
    }

    #[cfg(test)]
    pub fn request_rescan(&self) {
        *self.rescan.0.lock().unwrap() = Loss::All;
    }

    #[cfg(test)]
    fn take_rescan(&mut self) -> bool {
        !matches!(self.take_loss(), Loss::None)
    }

    pub fn take_loss(&mut self) -> Loss {
        std::mem::take(&mut *self.rescan.0.lock().unwrap())
    }

    pub fn try_recv(&mut self) -> Option<(Change, Option<Arc<recursive::Scope>>)> {
        if let Some(trees) = &self.trees {
            return trees
                .arrivals
                .try_recv()
                .ok()
                .map(|(change, scope)| (change, Some(scope)));
        }
        self.arrivals.try_recv().ok().map(|change| (change, None))
    }
}

impl WatchWorkers {
    #[cfg(target_os = "macos")]
    pub fn set_skip_folder_rescans(&self, enabled: bool) {
        self.skip_folder_rescans.store(enabled, Ordering::Relaxed);
    }

    // Keep the worker pool and directory budget across tabs. All groups
    // within this collection share a single recursive stream allowance.
    #[cfg(target_os = "macos")]
    pub fn new_collection(&mut self) {
        self.streams = Arc::default();
    }

    // Register before listing, but let the receiving tab activate its
    // file checks. Discovery can finish after a switch or replacement.
    pub fn for_discovery(&self) -> Self {
        Self {
            paused: true,
            ..self.clone()
        }
    }

    fn slot(&self) -> Option<Arc<Slot>> {
        self.pool
            .busy
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |count| {
                (count < 2).then_some(count + 1)
            })
            .ok()?;
        Some(Arc::new(Slot(self.pool.busy.clone())))
    }

    // Register on the discovery thread before the first read_dir.
    pub fn start(
        &self,
        roots: &crate::session::RootSet,
        repaint: Repaint,
        cancelled: &AtomicBool,
    ) -> Option<Watch> {
        self.start_many_with(
            roots,
            repaint,
            cancelled,
            |directories, events| {
                #[cfg(target_os = "macos")]
                {
                    if cancelled.load(Ordering::Relaxed) {
                        return None;
                    }
                    fsevents::watch(directories, events)
                }
                #[cfg(target_os = "linux")]
                {
                    let mut subscription = inotify::Subscription::new(&self.pool.native, events);
                    directories.retain(|directory| {
                        !cancelled.load(Ordering::Relaxed) && subscription.watch(directory).is_ok()
                    });
                    (!directories.is_empty() && !cancelled.load(Ordering::Relaxed))
                        .then_some(subscription)
                }
            },
            Path::metadata,
        )
    }

    #[cfg(test)]
    pub(crate) fn start_with<W: Send + 'static>(
        &self,
        root: &Path,
        repaint: Repaint,
        register: impl FnOnce(&Path, Box<dyn FnMut(notify::Result<Event>) + Send>) -> Option<W>,
        metadata: impl Fn(&Path) -> std::io::Result<std::fs::Metadata> + Send + Sync + 'static,
    ) -> Option<Watch> {
        self.start_many_with(
            &[(0, root.to_owned())].into(),
            repaint,
            &AtomicBool::new(false),
            |directories, events| register(&directories[0], events),
            metadata,
        )
    }

    pub(crate) fn start_many_with<W: Send + 'static>(
        &self,
        roots: &crate::session::RootSet,
        repaint: Repaint,
        cancelled: &AtomicBool,
        register: impl FnOnce(
            &mut Vec<PathBuf>,
            Box<dyn FnMut(notify::Result<Event>) + Send>,
        ) -> Option<W>,
        metadata: impl Fn(&Path) -> std::io::Result<std::fs::Metadata> + Send + Sync + 'static,
    ) -> Option<Watch> {
        // Count both halves until teardown AND any outstanding probe finish.
        // Leave discovery available even when both slots are stalled.
        let slot = self.slot()?;
        let mut aliases: HashMap<PathBuf, Vec<PathBuf>> = HashMap::new();
        let mut identities = HashMap::new();
        for (_, root) in roots.folder_inputs() {
            if cancelled.load(Ordering::Relaxed) {
                return None;
            }
            if identities.contains_key(root) {
                continue;
            }
            let Some(identity) = directory_identity(root) else {
                continue;
            };
            // A sibling can trigger registration while a detached share
            // exposes a local directory. Check inside the bounded slot.
            if roots
                .devices
                .get(root)
                .is_some_and(|&device| device != identity.0)
            {
                continue;
            }
            let Ok(canonical) = root.canonicalize() else {
                continue;
            };
            aliases.entry(canonical).or_default().push(root.to_owned());
            identities.insert(root.to_owned(), identity);
        }
        if aliases.is_empty() {
            return None;
        }
        let aliases = Arc::new(aliases);
        let mut directories = aliases.keys().cloned().collect::<Vec<_>>();

        let identities = Arc::new(identities);
        let workers = self.pool.workers()?;
        let (mut watch, send) = Watch::channel();
        let cancelled = watch.cancelled.clone();
        let pending = Arc::new(Mutex::new(Pending {
            options: roots.options,
            invalid: watch.registration.invalid.clone(),
            identities: identities.clone(),
            ..Default::default()
        }));
        let ready = workers.ready(self.paused);
        let wake = ready.clone();
        let events = pending.clone();
        let repaint = Arc::new(repaint);
        let notify_loss = repaint.clone();
        let rescan = watch.rescan.clone();
        let routes = aliases.clone();
        #[cfg(target_os = "macos")]
        let skip_folder_rescans = self.skip_folder_rescans.clone();
        let watcher = register(
            &mut directories,
            Box::new(move |result| {
                #[cfg(target_os = "macos")]
                let Some(result) = fsevents::for_delivery(result, &skip_folder_rescans, |path| {
                    routes.contains_key(path)
                }) else {
                    return;
                };
                let mut queue = events.lock().unwrap();
                let scheduled = match result {
                    Ok(event) => queue.record(&routes, event, Instant::now()),
                    Err(_) => {
                        queue.missed |= !queue.invalid.swap(true, Ordering::AcqRel);
                        false
                    }
                };
                let missed = queue.take_missed();
                let changed = std::mem::take(&mut queue.changed_roots);
                drop(queue);
                if missed {
                    rescan.request(&notify_loss, Loss::All);
                } else if !changed.is_empty() {
                    rescan.request(&notify_loss, Loss::Roots(changed));
                }
                if scheduled {
                    wake.notify_all();
                }
            }),
        )?;
        watch.registration.identities = if directories.len() == aliases.len() {
            identities.clone()
        } else {
            // Some native registrations failed. Retry only on a later refresh.
            Arc::new(
                directories
                    .iter()
                    .flat_map(|directory| &aliases[directory])
                    .map(|root| (root.clone(), identities[root]))
                    .collect(),
            )
        };
        let delivery = Delivery {
            slot,
            recursive: None,
            rescan: watch.rescan.clone(),
            pending,
            ready,
            cancelled,
            send,
            repaint,
            metadata: Box::new(metadata),
            identities,
        };
        watch.lease = Some(workers.install(watcher, delivery));
        Some(watch)
    }
}

pub fn directory_identity(path: &Path) -> Option<(u64, u64)> {
    try_directory_identity(path).ok().flatten()
}

pub fn try_directory_identity(path: &Path) -> std::io::Result<Option<(u64, u64)>> {
    let metadata = path.metadata()?;
    Ok(metadata
        .is_dir()
        .then_some((metadata.dev(), metadata.ino())))
}

// On case-insensitive macOS volumes both spellings can still stat after
// a case-only move. Check the stored leaf name without listing the folder.
// Never infer a rename from two paths pointing at the same inode.
#[cfg(target_os = "macos")]
fn obsolete_spelling(path: &Path, file: &std::fs::Metadata) -> bool {
    file.nlink() == 1
        && path.canonicalize().is_ok_and(|stored| {
            let (Some(actual), Some(requested)) = (stored.file_name(), path.file_name()) else {
                return false;
            };
            actual != requested
                && actual.eq_ignore_ascii_case(requested)
                && path.symlink_metadata().is_ok_and(|entry| entry.is_file())
        })
}

type Metadata = dyn Fn(&Path) -> std::io::Result<std::fs::Metadata> + Send + Sync;

struct Delivery {
    slot: Arc<Slot>,
    recursive: Option<Arc<recursive::Inbox>>,
    rescan: Arc<Rescan>,
    pending: Arc<Mutex<Pending>>,
    ready: Arc<pool::Ready>,
    cancelled: Arc<AtomicBool>,
    send: mpsc::SyncSender<Change>,
    repaint: Arc<Repaint>,
    metadata: Box<Metadata>,
    identities: Arc<HashMap<PathBuf, (u64, u64)>>,
}

impl Delivery {
    fn attached(&self, path: &Path) -> bool {
        let Some(root) = path.parent() else {
            return false;
        };
        let observed = directory_identity(root);
        let attached = self
            .identities
            .get(root)
            .is_some_and(|id| Some(*id) == observed);
        let mut queue = self.pending.lock().unwrap();
        // One signal per observed transition, including a replacement
        // after an unavailable interval. Never poll for a return.
        let changed = if attached {
            queue.detached.remove(root).is_some()
        } else {
            queue.invalid.store(true, Ordering::Release);
            queue.detached.insert(root.to_owned(), observed) != Some(observed)
        };
        drop(queue);
        if changed {
            self.rescan
                .request(&self.repaint, Loss::Roots(HashSet::from([root.to_owned()])));
        }
        attached
    }

    fn deliver(&self, path: PathBuf, check: Check) {
        if let Some(inbox) = &self.recursive {
            inbox.deliver(path, check, &self.cancelled);
            return;
        }
        let Self {
            pending,
            metadata,
            cancelled,
            send,
            repaint,
            ..
        } = self;
        let change = match metadata(&path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                Change::Remove(path.clone())
            }
            Ok(file) if !file.is_file() || crate::loading::has_appledouble_name(&path) => {
                Change::Remove(path.clone())
            }
            #[cfg(target_os = "macos")]
            Ok(file) if obsolete_spelling(&path, &file) => Change::Remove(path.clone()),
            // Extension alone qualifies for discovery, even before the
            // first bytes arrive. Give empty saves a bounded grace period.
            Ok(file)
                if (file.len() > 0 || check.retries == RETRIES)
                    && crate::loading::is_candidate(&path, cancelled) =>
            {
                Change::Upsert(path.clone())
            }
            Ok(_) if check.retries == RETRIES => Change::Remove(path.clone()),
            Err(_) if check.retries == RETRIES => {
                self.attached(&path);
                return;
            }
            _ => {
                pending.lock().unwrap().retry(path, check, Instant::now());
                return;
            }
        };
        // A missing child of an unmounted or replaced folder is not a deletion.
        let missing_source = check.from.filter(|from| {
            matches!(change, Change::Upsert(_))
                && metadata(from).is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound)
                && (from.parent() == path.parent() || self.attached(from))
        });
        if cancelled.load(Ordering::Relaxed) || !self.attached(&path) {
            return;
        }
        let mut queue = pending.lock().unwrap();
        if queue.paths.contains_key(&path) {
            return;
        }
        let change = if let Some(from) = missing_source
            && queue
                .paths
                .get(&from)
                .is_some_and(|source| source.observed == check.observed)
        {
            queue.paths.remove(&from);
            Change::Rename {
                from,
                to: path.clone(),
            }
        } else {
            change
        };
        queue.probing.remove(&path);
        drop(queue);
        match send.try_send(change) {
            Ok(()) => repaint.request(),
            Err(mpsc::TrySendError::Full(_)) => self.rescan.request(repaint, Loss::All),
            Err(mpsc::TrySendError::Disconnected(_)) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn simulated_watch(root: &Path) -> (Watch, PathBuf, impl FnMut(notify::Result<Event>) + use<>) {
        let (send, receive) = mpsc::channel();
        let watch = WatchWorkers::default()
            .start_with(
                root,
                Repaint::current(&Default::default()),
                |directory, event| send.send((directory.to_owned(), event)).ok(),
                Path::metadata,
            )
            .unwrap();
        let (directory, event) = receive.recv().unwrap();
        (watch, directory, event)
    }

    #[test]
    fn native_loss_coalesces_until_taken_without_consuming_newer_saves() {
        let dir = tempfile::tempdir().unwrap();
        let image = dir.path().join("new.png");
        fs::copy("tests/images/red.png", &image).unwrap();
        let (mut watch, directory, mut event) = simulated_watch(dir.path());
        let loss = || Event::new(EventKind::Other).set_flag(notify::event::Flag::Rescan);
        event(Ok(loss()));
        event(Ok(loss()));
        let close = EventKind::Access(AccessKind::Close(AccessMode::Write));
        event(Ok(Event::new(close).add_path(directory.join("new.png"))));
        assert!(watch.take_rescan());
        assert!(!watch.take_rescan());
        assert_eq!(
            watch.arrivals.recv_timeout(Duration::from_secs(2)).unwrap(),
            Change::Upsert(image)
        );
        event(Ok(loss()));
        assert!(watch.take_rescan());
    }

    #[test]
    fn discovery_watches_wait_for_the_active_viewer_before_probing() {
        let root = tempfile::tempdir().unwrap();
        let (entered, calls) = mpsc::channel();
        let watch = WatchWorkers::default()
            .for_discovery()
            .start_with(
                root.path(),
                Repaint::current(&Default::default()),
                |directory, mut event| {
                    let close = EventKind::Access(AccessKind::Close(AccessMode::Write));
                    event(Ok(Event::new(close).add_path(directory.join("early.png"))));
                    Some(())
                },
                move |path| {
                    entered.send(path.to_owned()).unwrap();
                    path.metadata()
                },
            )
            .unwrap();
        assert_eq!(
            calls.recv_timeout(QUIET),
            Err(mpsc::RecvTimeoutError::Timeout)
        );
        watch.pause(false);
        assert_eq!(
            calls.recv_timeout(Duration::from_secs(2)).unwrap(),
            root.path().join("early.png")
        );
    }

    #[test]
    fn paused_backlog_yields_to_the_active_folder_and_rejects_late_replies() {
        let dir = tempfile::tempdir().unwrap();
        let workers = WatchWorkers::default();
        let mut events = Vec::new();
        let mut start = || {
            workers
                .start_with(
                    dir.path(),
                    Repaint::current(&Default::default()),
                    |path, event| {
                        events.push((path.to_owned(), event));
                        Some(())
                    },
                    Path::metadata,
                )
                .unwrap()
        };
        let mut paused = start();
        paused.pause(true);
        let active = start();
        let close = EventKind::Access(AccessKind::Close(AccessMode::Write));
        let mut send = |index: usize, name: &str| {
            let (root, event) = &mut events[index];
            event(Ok(Event::new(close).add_path(root.join(name))));
        };
        for i in 0..=LIMIT {
            send(0, &format!("{i}.png"));
        }
        assert!(paused.take_rescan());
        assert!(!paused.take_rescan());
        send(1, "now.png");
        assert_eq!(
            active
                .arrivals
                .recv_timeout(Duration::from_secs(2))
                .unwrap(),
            Change::Remove(dir.path().join("now.png"))
        );
        assert!(paused.try_recv().is_none());
        drop(paused);
        send(0, "late.png");
        send(1, "next.png");
        assert_eq!(
            active
                .arrivals
                .recv_timeout(Duration::from_secs(2))
                .unwrap(),
            Change::Remove(dir.path().join("next.png"))
        );
    }

    #[test]
    fn queue_overflow_requests_one_refresh_and_keeps_a_newer_close() {
        let dir = tempfile::tempdir().unwrap();
        let image = dir.path().join("0.png");
        fs::copy("tests/images/red.png", &image).unwrap();
        let workers = WatchWorkers::default();
        #[cfg(target_os = "macos")]
        workers.set_skip_folder_rescans(true);
        let mut watch = workers
            .start_with(
                dir.path(),
                Repaint::current(&Default::default()),
                |directory, mut event| {
                    for i in 0..LIMIT + 2 {
                        event(Ok(
                            Event::new(EventKind::Any).add_path(directory.join(format!("{i}.png")))
                        ));
                    }
                    let close = EventKind::Access(AccessKind::Close(AccessMode::Write));
                    event(Ok(Event::new(close).add_path(directory.join("0.png"))));
                    Some(())
                },
                Path::metadata,
            )
            .unwrap();
        assert!(watch.take_rescan());
        assert!(!watch.take_rescan());
        assert_eq!(
            watch.arrivals.recv_timeout(Duration::from_secs(2)).unwrap(),
            Change::Upsert(image)
        );
    }

    #[test]
    fn only_a_returning_root_requests_recovery_on_creation() {
        let dir = tempfile::tempdir().unwrap();
        let (mut watch, root, mut event) = simulated_watch(dir.path());
        let created =
            Event::new(EventKind::Create(notify::event::CreateKind::Folder)).add_path(root.clone());
        event(Ok(created.clone()));
        assert!(!watch.take_rescan());
        event(Ok(Event::new(EventKind::Remove(
            notify::event::RemoveKind::Folder,
        ))
        .add_path(root)));
        assert!(watch.take_rescan());
        event(Ok(created.clone()));
        assert!(watch.take_rescan());
        event(Ok(created));
        assert!(!watch.take_rescan());
    }

    #[test]
    fn native_failure_invalidates_the_registration_even_if_the_root_still_exists() {
        let dir = tempfile::tempdir().unwrap();
        let roots = [dir.path().to_owned()];
        for backend_error in [true, false] {
            let (mut watch, directory, mut event) = simulated_watch(dir.path());
            let registration = watch.registration();
            assert!(registration.covers(&roots));
            if backend_error {
                event(Err(notify::Error::generic("lost watch")));
            } else {
                event(Ok(Event::new(EventKind::Modify(ModifyKind::Name(
                    RenameMode::From,
                )))
                .add_path(directory)));
            }
            assert!(watch.take_rescan());
            assert!(!registration.covers(&roots));
            assert!(!watch.take_rescan());
        }
    }

    #[test]
    fn registration_skips_revealed_local_directories_before_installing_native_watches() {
        let mounted = tempfile::tempdir().unwrap();
        let sibling = tempfile::tempdir().unwrap();
        let path = mounted.path().to_owned();
        let previous_device = path.metadata().unwrap().dev().wrapping_add(1);
        let mut roots: crate::session::RootSet =
            [(0, path.clone()), (1, sibling.path().to_owned())].into();
        roots.devices.insert(path, previous_device);
        let watch = WatchWorkers::default().start_many_with(
            &roots,
            Repaint::current(&Default::default()),
            &AtomicBool::new(false),
            |paths, _| {
                assert_eq!(*paths, [sibling.path().canonicalize().unwrap()]);
                Some(())
            },
            Path::metadata,
        );
        assert!(watch.is_some());
    }

    #[test]
    fn moving_an_unsubscribed_parent_while_paused_requests_recovery() {
        let temp = tempfile::tempdir().unwrap();
        let parent = temp.path().join("parent");
        let root = parent.join("album");
        fs::create_dir_all(&root).unwrap();
        let workers = WatchWorkers::default();
        let _ancestor = workers
            .start(
                &[(0, temp.path().to_owned())].into(),
                Repaint::current(&Default::default()),
                &AtomicBool::new(false),
            )
            .unwrap();
        let mut watch = workers
            .start(
                &[(0, root)].into(),
                Repaint::current(&Default::default()),
                &AtomicBool::new(false),
            )
            .unwrap();
        watch.pause(true);
        fs::rename(parent, temp.path().join("moved")).unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        while !watch.take_rescan() {
            assert!(
                Instant::now() < deadline,
                "watched path disappeared silently"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn registration_covers_only_live_roots_and_can_be_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a");
        let b = dir.path().join("b");
        fs::create_dir(&a).unwrap();
        let workers = WatchWorkers::default();
        let roots = [a.clone(), b.clone()];
        let start = || {
            workers
                .start(
                    &[(0, a.clone()), (1, b.clone())].into(),
                    Repaint::current(&Default::default()),
                    &AtomicBool::new(false),
                )
                .unwrap()
        };
        let original = start();
        let registration = original.registration();
        assert!(registration.covers(&roots[..1]));
        assert_eq!(registration.device(&a), Some(a.metadata().unwrap().dev()));
        assert!(!registration.covers(&roots[1..]));
        fs::rename(&a, &b).unwrap();
        fs::create_dir(&a).unwrap();
        assert!(!registration.covers(&roots[..1]));
        assert!(start().registration().covers(&roots));
        assert!(!Watch::inactive().registration().covers(&roots));
    }

    #[test]
    fn one_watch_delivers_changes_from_distinct_shallow_roots() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a");
        let b = dir.path().join("b");
        let alias = dir.path().join("alias");
        fs::create_dir_all(a.join("nested")).unwrap();
        fs::create_dir(&b).unwrap();
        std::os::unix::fs::symlink(&a, &alias).unwrap();
        let roots = [
            (0, a.clone()),
            (1, dir.path().join("missing")),
            (2, b.clone()),
            (3, a.clone()),
            (4, alias.clone()),
        ];
        let watch = WatchWorkers::default()
            .start(
                &roots.into(),
                Repaint::current(&Default::default()),
                &AtomicBool::new(false),
            )
            .unwrap();
        for folder in [&a, &b, &a.join("nested")] {
            fs::copy("tests/images/red.png", folder.join(".tmp")).unwrap();
            fs::rename(folder.join(".tmp"), folder.join("same.png")).unwrap();
        }
        let nested = [a.join("nested"), alias.join("nested")];
        let mut expected = [a, b, alias]
            .map(|root| Change::Upsert(root.join("same.png")))
            .to_vec();
        while !expected.is_empty() {
            let change = watch.arrivals.recv_timeout(Duration::from_secs(5)).unwrap();
            // FSEvents may include the newly created child directory itself
            // in the first batch. Its contents must still be ignored.
            if matches!(&change, Change::Remove(path) if nested.contains(path)) {
                continue;
            }
            assert!(expected.contains(&change), "unexpected {change:?}");
            expected.retain(|item| item != &change);
        }
    }

    #[test]
    fn paired_moves_between_watched_roots_follow_only_a_verified_source() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a");
        let b = dir.path().join("b");
        fs::create_dir(&a).unwrap();
        fs::create_dir(&b).unwrap();
        let from = a.join("old.png");
        let to = b.join("new.png");
        fs::copy("tests/images/red.png", &to).unwrap();
        let watch = WatchWorkers::default()
            .start_many_with(
                &[(0, a.clone()), (1, b.clone())].into(),
                Repaint::current(&Default::default()),
                &AtomicBool::new(false),
                |_, mut event| {
                    event(Ok(Event::new(EventKind::Modify(ModifyKind::Name(
                        RenameMode::Both,
                    )))
                    .add_path(a.canonicalize().unwrap().join("old.png"))
                    .add_path(b.canonicalize().unwrap().join("new.png"))));
                    Some(())
                },
                Path::metadata,
            )
            .unwrap();
        assert_eq!(
            watch.arrivals.recv_timeout(Duration::from_secs(2)).unwrap(),
            Change::Rename { from, to }
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn unpaired_case_only_move_retires_only_the_old_spelling() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let old = root.join("Red.png");
        let new = root.join("red.png");
        fs::copy("tests/images/red.png", &old).unwrap();
        fs::rename(&old, &new).unwrap();
        let watch = WatchWorkers::default()
            .start_with(
                root,
                Repaint::current(&Default::default()),
                |directory, mut event| {
                    for name in ["Red.png", "red.png"] {
                        event(Ok(Event::new(EventKind::Modify(ModifyKind::Name(
                            RenameMode::Any,
                        )))
                        .add_path(directory.join(name))));
                    }
                    Some(())
                },
                Path::metadata,
            )
            .unwrap();
        let changes = [
            watch.arrivals.recv_timeout(Duration::from_secs(2)).unwrap(),
            watch.arrivals.recv_timeout(Duration::from_secs(2)).unwrap(),
        ];
        assert!(changes.contains(&Change::Remove(old)), "{changes:?}");
        assert!(changes.contains(&Change::Upsert(new)), "{changes:?}");
    }

    #[test]
    fn overwritten_intermediate_name_cannot_be_followed_as_the_next_source() {
        for during_probe in [false, true] {
            let (send, deferred) = mpsc::channel();
            let deferred = Mutex::new(deferred);
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path();
            let a = root.join("a.png");
            let b = root.join("b.png");
            let c = root.join("c.png");
            fs::copy("tests/images/red.png", &a).unwrap();
            fs::copy("tests/images/red.png", &b).unwrap();
            let watch = WatchWorkers::default()
                .start_with(
                    root,
                    Repaint::current(&Default::default()),
                    |directory, mut event| {
                        let directory = directory.to_owned();
                        let mut rename = move |from: &str, to: &str| {
                            let source = directory.join(from);
                            let destination = directory.join(to);
                            fs::rename(&source, &destination).unwrap();
                            let moved =
                                |mode| Event::new(EventKind::Modify(ModifyKind::Name(mode)));
                            event(Ok(moved(RenameMode::From).add_path(source.clone())));
                            event(Ok(moved(RenameMode::To).add_path(destination.clone())));
                            event(Ok(moved(RenameMode::Both)
                                .add_path(source)
                                .add_path(destination)));
                        };
                        rename("a.png", "b.png");
                        if during_probe {
                            send.send(rename).unwrap();
                        } else {
                            rename("b.png", "c.png");
                        }
                        Some(())
                    },
                    move |path| {
                        let result = path.metadata();
                        if let Ok(mut rename) = deferred.lock().unwrap().try_recv() {
                            rename("b.png", "c.png");
                        }
                        result
                    },
                )
                .unwrap();
            let mut expected = vec![Change::Remove(a), Change::Remove(b), Change::Upsert(c)];
            while !expected.is_empty() {
                let change = watch.arrivals.recv_timeout(Duration::from_secs(2)).unwrap();
                assert!(expected.contains(&change), "unexpected {change:?}");
                expected.retain(|item| item != &change);
            }
        }
    }
    #[test]
    fn separate_move_events_and_their_pair_deliver_one_rename() {
        let dir = tempfile::tempdir().unwrap();
        let from = dir.path().join("old.png");
        let to = dir.path().join("new.png");
        fs::copy("tests/images/red.png", &to).unwrap();
        let watch = WatchWorkers::default()
            .start_with(
                dir.path(),
                Repaint::current(&Default::default()),
                |directory, mut event| {
                    let moved = |mode| Event::new(EventKind::Modify(ModifyKind::Name(mode)));
                    event(Ok(
                        moved(RenameMode::From).add_path(directory.join("old.png"))
                    ));
                    event(Ok(moved(RenameMode::To).add_path(directory.join("new.png"))));
                    event(Ok(moved(RenameMode::Both)
                        .add_path(directory.join("old.png"))
                        .add_path(directory.join("new.png"))));
                    let write = EventKind::Modify(ModifyKind::Data(notify::event::DataChange::Any));
                    event(Ok(Event::new(write).add_path(directory.join("new.png"))));
                    let time = EventKind::Modify(ModifyKind::Metadata(
                        notify::event::MetadataKind::WriteTime,
                    ));
                    event(Ok(Event::new(time).add_path(directory.join("new.png"))));
                    let close = EventKind::Access(AccessKind::Close(AccessMode::Write));
                    event(Ok(Event::new(close).add_path(directory.join("new.png"))));
                    Some(())
                },
                Path::metadata,
            )
            .unwrap();
        assert_eq!(
            watch.arrivals.recv_timeout(Duration::from_secs(2)).unwrap(),
            Change::Rename { from, to }
        );
        assert_eq!(
            watch.arrivals.recv_timeout(QUIET * 2),
            Err(mpsc::RecvTimeoutError::Timeout)
        );
    }

    #[test]
    fn live_appledouble_files_do_not_retry_metadata_checks() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("._photo.jpg");
        fs::write(&file, []).unwrap();
        let mut roots: crate::session::RootSet = [(0, dir.path().to_owned())].into();
        roots.options.include_hidden = true;
        let checks = Arc::new(AtomicUsize::new(0));
        let observed = checks.clone();
        let watch = WatchWorkers::default()
            .start_many_with(
                &roots,
                Repaint::current(&Default::default()),
                &AtomicBool::new(false),
                |directories, mut event| {
                    event(Ok(
                        Event::new(EventKind::Any).add_path(directories[0].join("._photo.jpg"))
                    ));
                    Some(())
                },
                move |path| {
                    observed.fetch_add(1, Ordering::Relaxed);
                    path.metadata()
                },
            )
            .unwrap();
        assert_eq!(
            watch.arrivals.recv_timeout(Duration::from_secs(5)).unwrap(),
            Change::Remove(file)
        );
        assert_eq!(checks.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn hidden_reused_and_unpaired_names_are_verified_independently() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        for name in ["reused.png", "new.png", "arrived.png", "other.png"] {
            fs::copy("tests/images/red.png", root.join(name)).unwrap();
        }
        let watch = WatchWorkers::default()
            .start_with(
                root,
                Repaint::current(&Default::default()),
                |directory, mut event| {
                    for (mode, source, target) in [
                        (RenameMode::Both, "hidden.png", ".gone"),
                        (RenameMode::Both, ".tmp", "arrived.png"),
                        (RenameMode::Both, "reused.png", "new.png"),
                        (RenameMode::Any, "missing.png", "other.png"),
                    ] {
                        event(Ok(Event::new(EventKind::Modify(ModifyKind::Name(mode)))
                            .add_path(directory.join(source))
                            .add_path(directory.join(target))));
                    }
                    event(Ok(Event::new(EventKind::Modify(ModifyKind::Name(
                        RenameMode::From,
                    )))
                    .add_path(directory.join("moved.png"))));
                    Some(())
                },
                Path::metadata,
            )
            .unwrap();
        let mut expected = vec![
            Change::Remove(root.join("hidden.png")),
            Change::Upsert(root.join("arrived.png")),
            Change::Upsert(root.join("reused.png")),
            Change::Upsert(root.join("new.png")),
            Change::Remove(root.join("missing.png")),
            Change::Upsert(root.join("other.png")),
            Change::Remove(root.join("moved.png")),
        ];
        while !expected.is_empty() {
            let change = watch.arrivals.recv_timeout(Duration::from_secs(2)).unwrap();
            assert!(expected.contains(&change), "unexpected {change:?}");
            expected.retain(|item| item != &change);
        }
        assert_eq!(
            watch.arrivals.recv_timeout(QUIET * 2),
            Err(mpsc::RecvTimeoutError::Timeout)
        );
    }

    #[test]
    fn a_replaced_root_cannot_report_its_former_children_as_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("watched");
        fs::create_dir(&root).unwrap();
        fs::copy("tests/images/red.png", root.join("old.png")).unwrap();
        let watch = WatchWorkers::default()
            .start_with(
                &root,
                Repaint::current(&Default::default()),
                |directory, mut event| {
                    fs::rename(&root, dir.path().join("detached")).unwrap();
                    fs::create_dir(&root).unwrap();
                    event(Ok(
                        Event::new(EventKind::Any).add_path(directory.join("old.png"))
                    ));
                    Some(())
                },
                Path::metadata,
            )
            .unwrap();
        assert_eq!(
            watch.arrivals.recv_timeout(QUIET * 3),
            Err(mpsc::RecvTimeoutError::Timeout)
        );
    }

    #[test]
    fn a_detached_folder_requests_recovery_again_when_its_children_return() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("watched");
        let away = dir.path().join("away");
        fs::create_dir(&root).unwrap();
        let image = root.join("image.png");
        fs::copy("tests/images/red.png", &image).unwrap();
        let (mut watch, directory, mut event) = simulated_watch(&root);
        let path = directory.join("image.png");
        let close =
            Event::new(EventKind::Access(AccessKind::Close(AccessMode::Write))).add_path(path);
        fs::rename(&root, &away).unwrap();
        event(Ok(close.clone()));
        assert_eq!(
            watch.arrivals.recv_timeout(QUIET * 2),
            Err(mpsc::RecvTimeoutError::Timeout)
        );
        assert!(watch.take_rescan());
        fs::rename(&away, &root).unwrap();
        event(Ok(close));
        assert_eq!(
            watch.arrivals.recv_timeout(Duration::from_secs(2)).unwrap(),
            Change::Upsert(image)
        );
        assert!(watch.take_rescan());
        assert!(!watch.take_rescan());
        assert!(!watch.registration().covers(&[root]));
    }

    #[test]
    fn remove_reports_a_missing_file_once() {
        let dir = tempfile::tempdir().unwrap();
        let image = dir.path().join("gone.png");
        let watch = WatchWorkers::default()
            .start_with(
                dir.path(),
                Repaint::current(&Default::default()),
                |directory, mut event| {
                    for _ in 0..2 {
                        event(Ok(Event::new(EventKind::Remove(
                            notify::event::RemoveKind::File,
                        ))
                        .add_path(directory.join("gone.png"))));
                    }
                    Some(())
                },
                Path::metadata,
            )
            .unwrap();
        assert_eq!(
            watch.arrivals.recv_timeout(Duration::from_secs(2)).unwrap(),
            Change::Remove(image)
        );
        assert_eq!(
            watch.arrivals.recv_timeout(QUIET * 2),
            Err(mpsc::RecvTimeoutError::Timeout)
        );
    }

    fn stall_first_folder(
        a: &Path,
        b: &Path,
    ) -> (
        Watch,
        impl FnMut(notify::Result<Event>) + use<>,
        mpsc::Sender<()>,
    ) {
        let blocked = a.join("blocked.png");
        let (events, callback) = mpsc::channel();
        let (started, entered) = mpsc::channel();
        let (release, stalled) = mpsc::channel::<()>();
        let stalled = Mutex::new(stalled);
        let watch = WatchWorkers::default()
            .start_many_with(
                &[(0, a.to_owned()), (1, b.to_owned())].into(),
                Repaint::current(&Default::default()),
                &AtomicBool::new(false),
                |_, event| events.send(event).ok(),
                move |path| {
                    if path == blocked {
                        started.send(()).unwrap();
                        let _ = stalled.lock().unwrap().recv();
                    }
                    path.metadata()
                },
            )
            .unwrap();
        let mut event = callback.recv().unwrap();
        let close = EventKind::Access(AccessKind::Close(AccessMode::Write));
        event(Ok(
            Event::new(close).add_path(a.canonicalize().unwrap().join("blocked.png"))
        ));
        entered.recv_timeout(Duration::from_secs(2)).unwrap();
        (watch, event, release)
    }

    #[test]
    fn a_paired_move_waits_for_the_destination_folder_to_finish_probing() {
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        let from = a.path().join("old.png");
        let to = b.path().join("new.png");
        fs::copy("tests/images/red.png", &to).unwrap();
        let (watch, mut event, release) = stall_first_folder(b.path(), a.path());
        event(Ok(Event::new(EventKind::Modify(ModifyKind::Name(
            RenameMode::Both,
        )))
        .add_path(a.path().canonicalize().unwrap().join("old.png"))
        .add_path(b.path().canonicalize().unwrap().join("new.png"))));
        assert_eq!(
            watch.arrivals.recv_timeout(QUIET * 2),
            Err(mpsc::RecvTimeoutError::Timeout)
        );
        drop(release);
        assert_eq!(
            watch.arrivals.recv_timeout(Duration::from_secs(2)).unwrap(),
            Change::Remove(b.path().join("blocked.png"))
        );
        assert_eq!(
            watch.arrivals.recv_timeout(Duration::from_secs(2)).unwrap(),
            Change::Rename { from, to }
        );
    }

    #[test]
    fn a_stalled_folder_does_not_delay_another_folder() {
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        let healthy = b.path().join("healthy.png");
        fs::copy("tests/images/red.png", &healthy).unwrap();
        let (watch, mut event, release) = stall_first_folder(a.path(), b.path());
        let mut close = |root: &Path, name: &str| {
            let close = EventKind::Access(AccessKind::Close(AccessMode::Write));
            event(Ok(
                Event::new(close).add_path(root.canonicalize().unwrap().join(name))
            ));
        };
        close(a.path(), "also-blocked.png");
        close(b.path(), "healthy.png");
        assert_eq!(
            watch.arrivals.recv_timeout(Duration::from_secs(2)).unwrap(),
            Change::Upsert(healthy)
        );
        drop(release);
        assert_eq!(
            watch.arrivals.recv_timeout(Duration::from_secs(2)).unwrap(),
            Change::Remove(a.path().join("blocked.png"))
        );
        assert_eq!(
            watch.arrivals.recv_timeout(Duration::from_secs(2)).unwrap(),
            Change::Remove(a.path().join("also-blocked.png"))
        );
    }

    #[test]
    fn replacing_stalled_probes_releases_registrations_and_bounds_workers() {
        let root = tempfile::tempdir().unwrap();
        let workers = WatchWorkers::default();
        let repaint = || Repaint::current(&Default::default());
        let mut releases = Vec::new();
        for _ in 0..2 {
            let (registered, detached) = mpsc::channel::<()>();
            let (started, entered) = mpsc::channel();
            let (release, stalled) = mpsc::channel::<()>();
            let stalled = Mutex::new(stalled);
            releases.push(release);
            let watch = workers
                .start_with(
                    root.path(),
                    repaint(),
                    |directory, mut event| {
                        let close = EventKind::Access(AccessKind::Close(AccessMode::Write));
                        event(Ok(Event::new(close).add_path(directory.join("pending.png"))));
                        Some(registered)
                    },
                    move |path| {
                        started.send(()).unwrap();
                        let _ = stalled.lock().unwrap().recv();
                        path.metadata()
                    },
                )
                .unwrap();
            entered.recv_timeout(Duration::from_secs(2)).unwrap();
            drop(watch);
            assert_eq!(
                detached.recv_timeout(Duration::from_secs(2)),
                Err(mpsc::RecvTimeoutError::Disconnected)
            );
        }
        assert!(
            workers
                .start(
                    &[(0, root.path().to_owned())].into(),
                    repaint(),
                    &AtomicBool::new(false)
                )
                .is_none()
        );
        drop(releases);
        let deadline = Instant::now() + Duration::from_secs(2);
        while workers
            .start(
                &[(0, root.path().to_owned())].into(),
                repaint(),
                &AtomicBool::new(false),
            )
            .is_none()
        {
            assert!(Instant::now() < deadline);
            std::thread::yield_now();
        }
    }

    #[test]
    fn atomic_save_in_an_empty_folder_preserves_the_explicit_root() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("link");
        // FSEvents can still report creation of the symlink itself in
        // the first batch. Keep it outside the watched directory.
        let gallery = dir.path().join("gallery");
        fs::create_dir(&gallery).unwrap();
        std::os::unix::fs::symlink(&gallery, &root).unwrap();
        let watch = WatchWorkers::default()
            .start(
                &[(0, root.clone())].into(),
                Repaint::current(&Default::default()),
                &AtomicBool::new(false),
            )
            .unwrap();
        fs::copy("tests/images/red.png", root.join(".tmp")).unwrap();
        let image = root.join("Screen.PNG");
        fs::rename(root.join(".tmp"), &image).unwrap();
        assert_eq!(
            watch.arrivals.recv_timeout(Duration::from_secs(5)).unwrap(),
            Change::Upsert(image)
        );
    }

    #[test]
    fn data_writes_and_close_deliver_a_screenshot_once_without_a_create_event() {
        use notify::event::DataChange;
        let root = tempfile::tempdir().unwrap();
        let image = root.path().join("screenshot.png");
        let mut watch = WatchWorkers::default()
            .start_with(
                root.path(),
                Repaint::current(&Default::default()),
                |directory, mut event| {
                    fs::copy("tests/images/red.png", &image).unwrap();
                    let write = EventKind::Modify(ModifyKind::Data(DataChange::Any));
                    let close = EventKind::Access(AccessKind::Close(AccessMode::Write));
                    for kind in [write, write, close] {
                        event(Ok(
                            Event::new(kind).add_path(directory.join("screenshot.png"))
                        ));
                    }
                    Some(())
                },
                Path::metadata,
            )
            .unwrap();
        assert_eq!(
            watch.arrivals.recv_timeout(Duration::from_secs(2)).unwrap(),
            Change::Upsert(image)
        );
        assert_eq!(
            watch.arrivals.recv_timeout(QUIET * 2),
            Err(mpsc::RecvTimeoutError::Timeout)
        );
        assert!(!watch.take_rescan());
    }

    #[test]
    fn writes_coalesce_until_quiet_but_close_and_move_destinations_are_prompt() {
        let root = Path::new("/images");
        let aliases = HashMap::from([(root.to_owned(), vec![root.to_owned()])]);
        let mut pending = Pending::default();
        let now = Instant::now();
        let later = now + Duration::from_millis(150);
        let write = EventKind::Modify(ModifyKind::Any);
        let close = EventKind::Access(AccessKind::Close(AccessMode::Write));
        let moved = EventKind::Modify(ModifyKind::Name(RenameMode::Both));
        let a = root.join("a");
        let b = root.join("b");
        let c = root.join("c");
        for (kind, path) in [
            (write, a.clone()),
            (write, b.clone()),
            (write, root.join("._a")),
            (write, root.join("child/x")),
        ] {
            pending.record(&aliases, Event::new(kind).add_path(path), now);
        }
        let read = EventKind::Access(AccessKind::Open(AccessMode::Read));
        assert!(!pending.record(
            &aliases,
            Event::new(read).add_path(root.join("read")),
            later
        ));
        pending.record(&aliases, Event::new(write).add_path(a.clone()), later);
        pending.record(&aliases, Event::new(close).add_path(b.clone()), later);
        assert_eq!(pending.take_due(later).unwrap().0, b);
        pending.record(
            &aliases,
            Event::new(moved)
                .add_path(root.join("tmp"))
                .add_path(c.clone()),
            later,
        );
        assert_eq!(pending.take_due(later).unwrap().0, c);
        assert!(pending.take_due(now + Duration::from_millis(250)).is_none());
        let due = now + Duration::from_secs(1);
        let paths = [
            pending.take_due(due).unwrap().0,
            pending.take_due(due).unwrap().0,
        ];
        assert!(paths.contains(&a));
        assert!(paths.contains(&root.join("tmp")));
        assert!(pending.take_due(now + Duration::from_secs(1)).is_none());
    }

    #[test]
    fn slow_save_ignores_empty_and_unsupported_files_then_recognizes_content() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let watch = WatchWorkers::default()
            .start(
                &[(0, root.to_owned())].into(),
                Repaint::current(&Default::default()),
                &AtomicBool::new(false),
            )
            .unwrap();
        fs::write(root.join("note.txt"), b"plain text").unwrap();
        fs::write(root.join("empty.png"), []).unwrap();
        let path = root.join("screenshot");
        fs::write(&path, b"\x89PNG").unwrap();
        assert_eq!(
            watch.arrivals.recv_timeout(Duration::from_millis(450)),
            Err(mpsc::RecvTimeoutError::Timeout)
        );
        fs::copy("tests/images/red.png", &path).unwrap();
        assert_eq!(
            watch.arrivals.recv_timeout(Duration::from_secs(5)).unwrap(),
            Change::Upsert(path)
        );
    }

    #[test]
    fn new_screenshot_takes_priority_over_retries_when_the_queue_is_full() {
        let root = Path::new("/images");
        let aliases = HashMap::from([(root.to_owned(), vec![root.to_owned()])]);
        let mut pending = Pending::default();
        let now = Instant::now();
        let close = EventKind::Access(AccessKind::Close(AccessMode::Write));
        for index in 0..LIMIT {
            let path = root.join(format!("pending{index}"));
            pending.record(&aliases, Event::new(close).add_path(path), now);
            let (path, check) = pending.take_due(now).unwrap();
            pending.retry(path, check, now);
        }
        let screenshot = root.join("screenshot.png");
        pending.record(
            &aliases,
            Event::new(close).add_path(screenshot.clone()),
            now,
        );
        assert!(pending.take_missed());
        assert_eq!(
            pending.take_due(now).map(|(path, _)| path),
            Some(screenshot)
        );
        assert!(!pending.take_missed());
    }

    #[test]
    fn overload_preserves_queued_paths_and_reports_loss_once() {
        let root = Path::new("/images");
        let aliases = HashMap::from([(root.to_owned(), vec![root.to_owned()])]);
        let mut pending = Pending::default();
        let now = Instant::now();
        for index in 0..LIMIT + 2 {
            pending.record(
                &aliases,
                Event::new(EventKind::Any).add_path(root.join(index.to_string())),
                now,
            );
        }
        pending.record(
            &aliases,
            Event::new(EventKind::Any).add_path(root.join("another")),
            now,
        );
        assert!(pending.take_missed());
        assert!(!pending.take_missed());
        let mut count = 0;
        while let Some((path, _)) = pending.take_due(now + Duration::from_secs(2)) {
            assert!(
                path.file_name()
                    .unwrap()
                    .to_str()
                    .unwrap()
                    .parse::<usize>()
                    .unwrap()
                    < LIMIT
            );
            count += 1;
        }
        assert_eq!(count, LIMIT);
    }
}
