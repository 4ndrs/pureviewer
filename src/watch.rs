use crate::window::Repaint;
use notify::{
    Event, EventKind, RecursiveMode, Watcher,
    event::{AccessKind, AccessMode, ModifyKind, RenameMode},
};
use std::{
    collections::{BTreeSet, HashMap},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::{
        Arc, Condvar, Mutex,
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

#[derive(Default)]
struct Pending {
    paths: HashMap<PathBuf, Check>,
    probing: HashMap<PathBuf, Check>,
    identities: Arc<HashMap<PathBuf, (u64, u64)>>,
    busy: BTreeSet<(u64, u64)>,
    // Reclaim a retry slot without scanning a full queue in the callback.
    retrying: BTreeSet<PathBuf>,
    missed: bool,
    warned: bool,
}

impl Pending {
    fn take_warning(&mut self) -> bool {
        self.missed && !std::mem::replace(&mut self.warned, true)
    }

    fn record(
        &mut self,
        aliases: &HashMap<PathBuf, Vec<PathBuf>>,
        event: Event,
        now: Instant,
    ) -> bool {
        self.missed |= event.need_rescan();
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
            let Some(name) = path.file_name() else {
                continue;
            };
            let Some(roots) = path.parent().and_then(|directory| aliases.get(directory)) else {
                continue;
            };
            if name.as_encoded_bytes().starts_with(b".") {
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
                let check = self.paths.entry(path.clone()).or_insert(Check {
                    replaced: false,
                    observed: now,
                    from: None,
                    to: None,
                    due: now,
                    deadline: now + Duration::from_secs(1),
                    retries: 0,
                });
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
pub struct WatchWorkers(Arc<AtomicUsize>);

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

pub struct Watch {
    // Disconnecting this channel releases the native watcher independently
    // of blocked file reads. The UI never joins either worker.
    _registration: mpsc::Sender<()>,
    arrivals: mpsc::Receiver<Change>,
    cancelled: Arc<AtomicBool>,
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

impl Watch {
    fn channel(registration: mpsc::Sender<()>) -> (Self, mpsc::SyncSender<Change>) {
        let (send, arrivals) = mpsc::sync_channel(256);
        (
            Self {
                _registration: registration,
                arrivals,
                cancelled: Arc::default(),
            },
            send,
        )
    }

    #[cfg(test)]
    pub fn synthetic() -> (Self, mpsc::SyncSender<Change>) {
        Self::channel(mpsc::channel().0)
    }

    pub fn try_recv(&mut self) -> Option<Change> {
        self.arrivals.try_recv().ok()
    }
}

impl WatchWorkers {
    // Register on the discovery thread before the first read_dir.
    pub fn start(
        &self,
        roots: &[PathBuf],
        repaint: Repaint,
        cancelled: &AtomicBool,
    ) -> Option<Watch> {
        self.start_many_with(
            roots,
            repaint,
            cancelled,
            |directories, events| {
                let mut watcher = notify::recommended_watcher(events).ok()?;
                // Batch additions so FSEvents only starts its stream once.
                let mut paths = watcher.paths_mut();
                let mut registered = false;
                for directory in directories {
                    if cancelled.load(Ordering::Relaxed) {
                        return None;
                    }
                    registered |= paths.add(directory, RecursiveMode::NonRecursive).is_ok();
                }
                if !registered {
                    return None;
                }
                paths.commit().ok()?;
                Some(watcher)
            },
            Path::metadata,
        )
    }

    #[cfg(test)]
    fn start_with<W: Send + 'static>(
        &self,
        root: &Path,
        repaint: Repaint,
        register: impl FnOnce(&Path, Box<dyn FnMut(notify::Result<Event>) + Send>) -> Option<W>,
        metadata: impl Fn(&Path) -> std::io::Result<std::fs::Metadata> + Send + Sync + 'static,
    ) -> Option<Watch> {
        self.start_many_with(
            &[root.to_owned()],
            repaint,
            &AtomicBool::new(false),
            |directories, events| register(&directories[0], events),
            metadata,
        )
    }

    fn start_many_with<W: Send + 'static>(
        &self,
        roots: &[PathBuf],
        repaint: Repaint,
        cancelled: &AtomicBool,
        register: impl FnOnce(&[PathBuf], Box<dyn FnMut(notify::Result<Event>) + Send>) -> Option<W>,
        metadata: impl Fn(&Path) -> std::io::Result<std::fs::Metadata> + Send + Sync + 'static,
    ) -> Option<Watch> {
        // Count both halves until teardown AND any outstanding probe finish.
        // Leave discovery available even when both slots are stalled.
        self.0
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |count| {
                (count < 2).then_some(count + 1)
            })
            .ok()?;
        let slot = Arc::new(Slot(self.0.clone()));
        let mut aliases: HashMap<PathBuf, Vec<PathBuf>> = HashMap::new();
        let mut identities = HashMap::new();
        for root in roots {
            if cancelled.load(Ordering::Relaxed) {
                return None;
            }
            if identities.contains_key(root) {
                continue;
            }
            let Some(identity) = directory_identity(root) else {
                continue;
            };
            let Ok(canonical) = root.canonicalize() else {
                continue;
            };
            aliases.entry(canonical).or_default().push(root.clone());
            identities.insert(root.clone(), identity);
        }
        if aliases.is_empty() {
            return None;
        }
        let directories = aliases.keys().cloned().collect::<Vec<_>>();

        let identities = Arc::new(identities);
        let (registration, stop) = mpsc::channel();
        let (watch, send) = Watch::channel(registration);
        let cancelled = watch.cancelled.clone();
        let pending = Arc::new(Mutex::new(Pending {
            identities: identities.clone(),
            ..Default::default()
        }));
        let ready = Arc::new(Condvar::new());
        let wake = ready.clone();
        let events = pending.clone();
        let watcher = register(
            &directories,
            Box::new(move |result| {
                let mut queue = events.lock().unwrap();
                let scheduled = match result {
                    Ok(event) => queue.record(&aliases, event, Instant::now()),
                    Err(_) => {
                        queue.missed = true;
                        false
                    }
                };
                if scheduled || (queue.missed && !queue.warned) {
                    wake.notify_all();
                }
            }),
        )?;
        let teardown = slot.clone();
        let wake = ready.clone();
        let stopping = pending.clone();
        std::thread::Builder::new()
            .spawn(move || {
                let _ = stop.recv();
                // Synchronize with the wait predicate off the UI thread.
                drop(stopping.lock().unwrap());
                wake.notify_all();
                drop(watcher);
                drop(teardown);
            })
            .ok()?;
        // Reserve a second probe only for multi-folder selections. A blocked
        // read holds its slot until every worker and the registration finish.
        let delivery = Arc::new(Delivery {
            pending,
            ready,
            cancelled,
            send,
            repaint,
            metadata,
            identities,
        });
        for _ in 0..directories.len().min(2) {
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

fn directory_identity(path: &Path) -> Option<(u64, u64)> {
    let metadata = path.metadata().ok()?;
    metadata
        .is_dir()
        .then_some((metadata.dev(), metadata.ino()))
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

struct Delivery<M> {
    pending: Arc<Mutex<Pending>>,
    ready: Arc<Condvar>,
    cancelled: Arc<AtomicBool>,
    send: mpsc::SyncSender<Change>,
    repaint: Repaint,
    metadata: M,
    identities: Arc<HashMap<PathBuf, (u64, u64)>>,
}

impl<M: Fn(&Path) -> std::io::Result<std::fs::Metadata>> Delivery<M> {
    fn run(&self) {
        let mut queue = self.pending.lock().unwrap();
        while !self.cancelled.load(Ordering::Relaxed) {
            if queue.take_warning() {
                drop(queue);
                eprintln!("Some folder changes may have been missed. Reopen to refresh.");
                queue = self.pending.lock().unwrap();
                continue;
            }
            let Some((path, check)) = queue.take_due(Instant::now()) else {
                queue = if let Some((_, due)) = queue.next() {
                    self.ready
                        .wait_timeout(queue, due.saturating_duration_since(Instant::now()))
                        .unwrap()
                        .0
                } else {
                    self.ready.wait(queue).unwrap()
                };
                continue;
            };
            let folders = queue.folders(&path, &check);
            queue.busy.extend(folders.into_iter().flatten());
            if check.replaced {
                queue.probing.insert(path.clone(), check.clone());
            }
            drop(queue);
            self.deliver(path.clone(), check);
            queue = self.pending.lock().unwrap();
            queue.probing.remove(&path);
            for folder in folders.into_iter().flatten() {
                queue.busy.remove(&folder);
            }
            self.ready.notify_all();
        }
    }

    fn deliver(&self, path: PathBuf, check: Check) {
        let Self {
            pending,
            metadata,
            identities,
            cancelled,
            send,
            repaint,
            ..
        } = self;
        let change = match metadata(&path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                Change::Remove(path.clone())
            }
            Ok(file) if !file.is_file() => Change::Remove(path.clone()),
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
            _ => {
                pending.lock().unwrap().retry(path, check, Instant::now());
                return;
            }
        };
        // A missing child of an unmounted or replaced folder is not a deletion.
        let attached = |path: &Path| {
            path.parent().is_some_and(|root| {
                identities
                    .get(root)
                    .is_some_and(|id| directory_identity(root) == Some(*id))
            })
        };
        let missing_source = check.from.filter(|from| {
            matches!(change, Change::Upsert(_))
                && metadata(from).is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound)
                && (from.parent() == path.parent() || attached(from))
        });
        if cancelled.load(Ordering::Relaxed) || !attached(&path) {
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
        if send.send(change).is_ok() {
            repaint.request();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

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
            a.clone(),
            dir.path().join("missing"),
            b.clone(),
            a.clone(),
            alias.clone(),
        ];
        let watch = WatchWorkers::default()
            .start(
                &roots,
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
                &[a.clone(), b.clone()],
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
                &[a.to_owned(), b.to_owned()],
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
                    &[root.path().to_owned()],
                    repaint(),
                    &AtomicBool::new(false)
                )
                .is_none()
        );
        drop(releases);
        let deadline = Instant::now() + Duration::from_secs(2);
        while workers
            .start(
                &[root.path().to_owned()],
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
                std::slice::from_ref(&root),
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
        let watch = WatchWorkers::default()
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
                &[root.to_owned()],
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
        assert!(pending.take_warning());
        assert_eq!(
            pending.take_due(now).map(|(path, _)| path),
            Some(screenshot)
        );
        assert!(!pending.take_warning());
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
        assert!(pending.take_warning());
        pending.record(
            &aliases,
            Event::new(EventKind::Any).add_path(root.join("another")),
            now,
        );
        assert!(!pending.take_warning());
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
