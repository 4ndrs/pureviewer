use crate::window::Repaint;
use notify::{
    Event, EventKind, RecursiveMode, Watcher,
    event::{AccessKind, AccessMode, ModifyKind, RenameMode},
};
use std::{
    collections::{BTreeSet, HashMap},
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

struct Check {
    due: Instant,
    deadline: Instant,
    retries: u8,
}

#[derive(Default)]
struct Pending {
    paths: HashMap<PathBuf, Check>,
    // Reclaim a retry slot without scanning a full queue in the callback.
    retrying: BTreeSet<PathBuf>,
    missed: bool,
    warned: bool,
}

impl Pending {
    fn take_warning(&mut self) -> bool {
        self.missed && !std::mem::replace(&mut self.warned, true)
    }

    fn record(&mut self, directory: &Path, root: &Path, event: Event, now: Instant) -> bool {
        self.missed |= event.need_rescan();
        let immediate = match event.kind {
            EventKind::Access(AccessKind::Close(AccessMode::Write))
            | EventKind::Modify(ModifyKind::Name(RenameMode::To | RenameMode::Both)) => true,
            EventKind::Modify(ModifyKind::Name(RenameMode::From)) => return false,
            EventKind::Create(_) | EventKind::Modify(_) | EventKind::Any => false,
            _ => return false,
        };
        // Both lists the source first. FSEvents instead reports each end as Any.
        let paired = matches!(
            event.kind,
            EventKind::Modify(ModifyKind::Name(RenameMode::Both))
        );
        let mut scheduled = false;
        for path in event.paths.into_iter().skip(usize::from(paired)) {
            let Some(name) = path.file_name() else {
                continue;
            };
            if path.parent() != Some(directory) || name.as_encoded_bytes().starts_with(b".") {
                continue;
            }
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
            let check = self.paths.entry(path).or_insert(Check {
                due: now,
                deadline: now + Duration::from_secs(1),
                retries: 0,
            });
            if check.retries > 0 {
                check.deadline = now + Duration::from_secs(1);
                check.retries = 0;
            }
            check.due = if immediate {
                now
            } else {
                (now + QUIET).min(check.deadline)
            };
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

    fn next(&self) -> Option<(&PathBuf, Instant)> {
        self.paths
            .iter()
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

pub struct Watch {
    // Disconnecting this channel releases the native watcher independently
    // of blocked file reads. The UI never joins either worker.
    _registration: mpsc::Sender<()>,
    arrivals: mpsc::Receiver<PathBuf>,
    cancelled: Arc<AtomicBool>,
    wake: mpsc::SyncSender<()>,
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
        let _ = self.wake.try_send(());
    }
}

impl Watch {
    fn channel(
        wake: mpsc::SyncSender<()>,
        registration: mpsc::Sender<()>,
    ) -> (Self, mpsc::SyncSender<PathBuf>) {
        let (send, arrivals) = mpsc::sync_channel(256);
        (
            Self {
                _registration: registration,
                arrivals,
                cancelled: Arc::default(),
                wake,
            },
            send,
        )
    }

    #[cfg(test)]
    pub fn synthetic() -> (Self, mpsc::SyncSender<PathBuf>) {
        Self::channel(mpsc::sync_channel(1).0, mpsc::channel().0)
    }

    pub fn try_recv(&mut self) -> Option<PathBuf> {
        self.arrivals.try_recv().ok()
    }
}

impl WatchWorkers {
    // Register on the discovery thread before the first read_dir.
    pub fn start(&self, root: &Path, repaint: Repaint) -> Option<Watch> {
        self.start_with(
            root,
            repaint,
            |directory, events| {
                let mut watcher = notify::recommended_watcher(events).ok()?;
                watcher.watch(directory, RecursiveMode::NonRecursive).ok()?;
                Some(watcher)
            },
            Path::metadata,
        )
    }

    fn start_with<W: Send + 'static>(
        &self,
        root: &Path,
        repaint: Repaint,
        register: impl FnOnce(&Path, Box<dyn FnMut(notify::Result<Event>) + Send>) -> Option<W>,
        metadata: impl Fn(&Path) -> std::io::Result<std::fs::Metadata> + Send + 'static,
    ) -> Option<Watch> {
        // Count both halves until teardown AND any outstanding probe finish.
        // Leave discovery available even when both slots are stalled.
        self.0
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |count| {
                (count < 2).then_some(count + 1)
            })
            .ok()?;
        let slot = Arc::new(Slot(self.0.clone()));
        let canonical = root.canonicalize().ok()?;
        let root = root.to_owned();

        let (wake, wait) = mpsc::sync_channel(1);
        let (registration, stop) = mpsc::channel();
        let (watch, send) = Watch::channel(wake.clone(), registration);
        let cancelled = watch.cancelled.clone();
        let directory = canonical.clone();
        let pending = Arc::new(Mutex::new(Pending::default()));
        let events = pending.clone();
        let watcher = register(
            &canonical,
            Box::new(move |result| {
                let mut queue = events.lock().unwrap();
                let scheduled = match result {
                    Ok(event) => queue.record(&directory, &root, event, Instant::now()),
                    Err(_) => {
                        queue.missed = true;
                        false
                    }
                };
                if scheduled || (queue.missed && !queue.warned) {
                    let _ = wake.try_send(());
                }
            }),
        )?;
        let teardown = slot.clone();
        std::thread::Builder::new()
            .spawn(move || {
                let _ = stop.recv();
                drop(watcher);
                drop(teardown);
            })
            .ok()?;
        // Never hold the callback lock across file I/O, delivery or shutdown.
        std::thread::Builder::new()
            .spawn(move || {
                deliver(pending, wait, cancelled, send, repaint, metadata);
                drop(slot);
            })
            .ok()?;
        Some(watch)
    }
}

fn deliver(
    pending: Arc<Mutex<Pending>>,
    wait: mpsc::Receiver<()>,
    cancelled: Arc<AtomicBool>,
    send: mpsc::SyncSender<PathBuf>,
    repaint: Repaint,
    metadata: impl Fn(&Path) -> std::io::Result<std::fs::Metadata>,
) {
    while !cancelled.load(Ordering::Relaxed) {
        let mut queue = pending.lock().unwrap();
        if queue.take_warning() {
            drop(queue);
            eprintln!("Some folder changes may have been missed. Reopen to refresh.");
            continue;
        }
        let Some((path, check)) = queue.take_due(Instant::now()) else {
            let next = queue.next().map(|(_, due)| due);
            drop(queue);
            if let Some(due) = next {
                let _ = wait.recv_timeout(due.saturating_duration_since(Instant::now()));
            } else {
                let _ = wait.recv();
            }
            continue;
        };
        drop(queue);
        let metadata = metadata(&path);
        if cancelled.load(Ordering::Relaxed) {
            return;
        }
        if metadata.as_ref().is_ok_and(|m| !m.is_file()) {
            continue;
        }
        // Extension alone qualifies for discovery, even before the
        // first bytes arrive. Give empty saves a bounded grace period.
        let ready = metadata.is_ok_and(|m| m.len() > 0 || check.retries == RETRIES)
            && crate::loading::is_candidate(&path, &cancelled);
        if !ready {
            pending.lock().unwrap().retry(path, check, Instant::now());
            continue;
        }
        let superseded = pending.lock().unwrap().paths.contains_key(&path);
        if !superseded && send.send(path).is_ok() {
            repaint.request();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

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
                        let _ = stalled.recv();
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
        assert!(workers.start(root.path(), repaint()).is_none());
        drop(releases);
        let deadline = Instant::now() + Duration::from_secs(2);
        while workers.start(root.path(), repaint()).is_none() {
            assert!(Instant::now() < deadline);
            std::thread::yield_now();
        }
    }

    #[test]
    fn atomic_save_in_an_empty_folder_preserves_the_explicit_root() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("link");
        std::os::unix::fs::symlink(dir.path(), &root).unwrap();
        let watch = WatchWorkers::default()
            .start(&root, Repaint::current(&Default::default()))
            .unwrap();
        fs::copy("tests/images/red.png", root.join(".tmp")).unwrap();
        let image = root.join("Screen.PNG");
        fs::rename(root.join(".tmp"), &image).unwrap();
        assert_eq!(
            watch.arrivals.recv_timeout(Duration::from_secs(5)).unwrap(),
            image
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
            image
        );
        assert_eq!(
            watch.arrivals.recv_timeout(QUIET * 2),
            Err(mpsc::RecvTimeoutError::Timeout)
        );
    }

    #[test]
    fn writes_coalesce_until_quiet_but_close_and_move_destinations_are_prompt() {
        let root = Path::new("/images");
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
            pending.record(root, root, Event::new(kind).add_path(path), now);
        }
        let read = EventKind::Access(AccessKind::Open(AccessMode::Read));
        assert!(!pending.record(
            root,
            root,
            Event::new(read).add_path(root.join("read")),
            later
        ));
        pending.record(root, root, Event::new(write).add_path(a.clone()), later);
        pending.record(root, root, Event::new(close).add_path(b.clone()), later);
        assert_eq!(pending.take_due(later).unwrap().0, b);
        pending.record(
            root,
            root,
            Event::new(moved)
                .add_path(root.join("tmp"))
                .add_path(c.clone()),
            later,
        );
        assert_eq!(pending.take_due(later).unwrap().0, c);
        assert!(pending.take_due(now + Duration::from_millis(250)).is_none());
        assert_eq!(pending.take_due(now + Duration::from_secs(1)).unwrap().0, a);
        assert!(pending.take_due(now + Duration::from_secs(1)).is_none());
    }

    #[test]
    fn slow_save_ignores_empty_and_unsupported_files_then_recognizes_content() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let watch = WatchWorkers::default()
            .start(root, Repaint::current(&Default::default()))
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
            path
        );
    }

    #[test]
    fn new_screenshot_takes_priority_over_retries_when_the_queue_is_full() {
        let root = Path::new("/images");
        let mut pending = Pending::default();
        let now = Instant::now();
        let close = EventKind::Access(AccessKind::Close(AccessMode::Write));
        for index in 0..LIMIT {
            let path = root.join(format!("pending{index}"));
            pending.record(root, root, Event::new(close).add_path(path), now);
            let (path, check) = pending.take_due(now).unwrap();
            pending.retry(path, check, now);
        }
        let screenshot = root.join("screenshot.png");
        pending.record(
            root,
            root,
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
        let mut pending = Pending::default();
        let now = Instant::now();
        for index in 0..LIMIT + 2 {
            pending.record(
                root,
                root,
                Event::new(EventKind::Any).add_path(root.join(index.to_string())),
                now,
            );
        }
        assert!(pending.take_warning());
        pending.record(
            root,
            root,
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
