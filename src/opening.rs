use crate::watch::{Change, Watch, WatchWorkers};
use crate::{
    loading::LoadError,
    session::{DiscoveryProgress, OpenPaths, SelectionBatch, Session},
};
use eframe::egui;
use pureviewer::discovery::Sort;
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::{self, TryRecvError},
    },
    time::Instant,
};

const MAX_DISCOVERIES: usize = 2;
const CHANGE_LIMIT: usize = 256;

#[derive(Default)]
pub struct Update {
    pub folder: bool,
    pub appended: bool,
}

enum Message {
    Folder,
    Watch(Watch),
    EmptyFolder(Sort),
    Batch(SelectionBatch),
    Done(Result<Option<Box<Session>>, LoadError>),
}

struct Discovery {
    first: PathBuf,
    cancelled: Arc<AtomicBool>,
    result: mpsc::Receiver<Message>,
}

impl Drop for Discovery {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

pub enum FileUpdate {
    Deferred { gone: bool },
    Present((u64, usize)),
    Removed(crate::session::Removal),
}

struct Arrivals {
    watch: Watch,
    waiting: std::collections::VecDeque<Change>,
    empty: Option<Sort>,
}

#[derive(Default)]
pub struct Opening {
    store: Option<pureviewer::preferences::Store>,
    active: Vec<Discovery>,
    arrivals: Option<Arrivals>,
    watch_workers: WatchWorkers,
    latest: Option<OpenPaths>,
    buffered_images: Arc<AtomicUsize>,
    started_at: Option<Instant>,
    folder_since: Option<f64>,
}

impl Opening {
    pub fn new(store: Option<pureviewer::preferences::Store>) -> Self {
        Self {
            store,
            ..Self::default()
        }
    }

    pub fn submit(&mut self, paths: OpenPaths, ctx: &egui::Context) {
        self.started_at = Some(Instant::now());
        self.arrivals = None;
        self.folder_since = None;
        for discovery in &self.active {
            discovery.cancelled.store(true, Ordering::Relaxed);
        }
        // Each request owns its count so cancelled walks cannot affect a replacement.
        self.buffered_images = Arc::default();
        self.latest = Some(paths);
        self.start_latest(ctx);
    }

    fn start_latest(&mut self, ctx: &egui::Context) {
        if self.active.len() == MAX_DISCOVERIES {
            return;
        }
        let Some(paths) = self.latest.take() else {
            return;
        };
        let (sender, result) = mpsc::sync_channel(16);
        let first = paths.first.clone();
        let cancelled = Arc::new(AtomicBool::new(false));
        let worker_cancelled = Arc::clone(&cancelled);
        let repaint = crate::window::Repaint::current(ctx);
        let watch_workers = self.watch_workers.clone();
        let watch_root = paths.single_shallow_path().then(|| first.clone());
        let watch_repaint = crate::window::Repaint::current(ctx);
        let store = self.store.clone();
        let buffered_images = self.buffered_images.clone();
        std::thread::spawn(move || {
            let send = |message| {
                if sender.send(message).is_ok() {
                    repaint.request();
                }
            };
            let mut watching = false;
            let mut watch_repaint = Some(watch_repaint);
            let mut opened = paths.discover(
                &worker_cancelled,
                store.as_ref(),
                Some(&mut |batch| send(Message::Batch(batch))),
                |progress| match progress {
                    DiscoveryProgress::Folder => {
                        send(Message::Folder);
                        if let Some(root) = &watch_root
                            && let Some(watch) = watch_workers.start(
                                std::slice::from_ref(root),
                                watch_repaint.take().unwrap(),
                                &worker_cancelled,
                            )
                        {
                            watching = true;
                            send(Message::Watch(watch));
                        }
                    }
                    DiscoveryProgress::EmptyFolder(sort) => send(Message::EmptyFolder(sort)),
                    DiscoveryProgress::BufferedImage => {
                        buffered_images.fetch_add(1, Ordering::Relaxed);
                    }
                },
            );
            if watching && let Ok(Some(session)) = &mut opened {
                session.enable_arrivals();
            }
            send(Message::Done(opened.map(|s| s.map(Box::new))));
        });
        self.active.push(Discovery {
            first,
            cancelled,
            result,
        });
    }

    pub fn update(
        &mut self,
        ctx: &egui::Context,
        session: &mut Result<Option<Session>, LoadError>,
    ) -> Update {
        let mut update = Update::default();
        self.active.retain(|discovery| {
            let cancelled = discovery.cancelled.load(Ordering::Relaxed);
            // Yield promptly on the first batch. For subsequent sorted batches,
            // cap both the path count and the time spent draining the queue.
            let started = Instant::now();
            let limit = match session {
                Ok(Some(current)) => current.receive_budget(),
                _ => 128,
            };
            let mut received = 0;
            while received < limit && started.elapsed() < std::time::Duration::from_millis(1) {
                match discovery.result.try_recv() {
                    Ok(Message::Folder) => update.folder |= !cancelled,
                    Ok(Message::Watch(watch)) => {
                        if !cancelled {
                            self.arrivals = Some(Arrivals {
                                watch,
                                waiting: Default::default(),
                                empty: None,
                            });
                        }
                    }
                    Ok(Message::EmptyFolder(sort)) => {
                        if !cancelled && let Some(arrivals) = &mut self.arrivals {
                            arrivals.empty = Some(sort);
                        }
                    }
                    Ok(Message::Batch(entries)) => {
                        let entries = entries.take();
                        received += entries.len();
                        if !cancelled && let Ok(current) = session {
                            if let Some(current) = current {
                                current.append(entries);
                            } else {
                                *current = entries.into_session();
                                if self.arrivals.is_some()
                                    && let Some(first) = current
                                {
                                    first.enable_arrivals();
                                }
                            }
                            update.appended = true;
                        }
                    }
                    Ok(Message::Done(result)) => {
                        if !cancelled {
                            match result {
                                Ok(Some(complete)) => *session = Ok(Some(*complete)),
                                Err(error) => {
                                    if self.arrivals.as_ref().is_some_and(|a| a.empty.is_none()) {
                                        self.arrivals = None;
                                    }
                                    *session = Err(error);
                                }
                                Ok(None) => {}
                            }
                            self.started_at = None;
                        }
                        return false;
                    }
                    Err(TryRecvError::Disconnected) => {
                        if !cancelled {
                            self.arrivals = None;
                            *session =
                                Err(LoadError::new(&discovery.first, "Could not open selection"));
                            self.started_at = None;
                        }
                        return false;
                    }
                    Err(TryRecvError::Empty) => return true,
                }
            }
            ctx.request_repaint();
            true
        });
        if update.folder {
            self.folder_since = Some(ctx.input(|i| i.time));
        }
        self.start_latest(ctx);
        update
    }

    #[cfg(test)]
    pub fn synthetic_arrivals(&mut self) -> mpsc::SyncSender<crate::watch::Change> {
        let (watch, send) = Watch::synthetic();
        self.arrivals = Some(Arrivals {
            watch,
            waiting: Default::default(),
            empty: None,
        });
        send
    }

    // Wait for the walk to finish. Its batches have priority for Original
    // order, and a path observed by both producers gets one occurrence.
    pub fn receive_arrivals(
        &mut self,
        ctx: &egui::Context,
        session: &mut Result<Option<Session>, LoadError>,
        hold: bool,
        mut received: impl FnMut(FileUpdate, &std::path::Path, &Session),
    ) -> bool {
        let Some(arrivals) = &mut self.arrivals else {
            return false;
        };
        if self.started_at.is_some()
            || hold
            || matches!(session, Ok(Some(s)) if !s.accepts_arrivals())
        {
            // Keep the grid still, but stop pending clipboard and file
            // gestures targeting names that have since been replaced.
            while arrivals.waiting.len() < CHANGE_LIMIT {
                let Some(change) = arrivals.watch.try_recv() else {
                    break;
                };
                arrivals.waiting.push_back(change);
            }
            if !arrivals.waiting.is_empty() {
                if let Ok(Some(current)) = session {
                    for change in &arrivals.waiting {
                        let path = match change {
                            Change::Upsert(path) | Change::Remove(path) => path,
                            Change::Rename { from, to } => {
                                received(FileUpdate::Deferred { gone: true }, from, current);
                                to
                            }
                        };
                        received(
                            FileUpdate::Deferred {
                                gone: !matches!(change, Change::Upsert(_)),
                            },
                            path,
                            current,
                        );
                    }
                }
                ctx.request_repaint_after(std::time::Duration::from_millis(80));
            }
            return false;
        }
        let mut appended = false;
        for _ in 0..CHANGE_LIMIT {
            let Some(path) = arrivals
                .waiting
                .pop_front()
                .or_else(|| arrivals.watch.try_recv())
            else {
                return appended;
            };
            let path = match path {
                Change::Remove(path) => {
                    if let Ok(Some(current)) = session
                        && let Some(removal) = current.remove(&path)
                    {
                        received(FileUpdate::Removed(removal), &path, current);
                        if current.len() == 0 {
                            arrivals.empty = Some(current.sort());
                            *session = Err(LoadError::new(
                                path.parent().unwrap(),
                                "No supported images in directory",
                            ));
                        }
                        appended = true;
                    }
                    continue;
                }
                Change::Rename { from, to } => {
                    if let Ok(Some(current)) = session
                        && let Some((id, displaced)) = current.rename(&from, &to)
                    {
                        if let Some(removal) = displaced {
                            received(FileUpdate::Removed(removal), &to, current);
                        }
                        received(FileUpdate::Present(id), &from, current);
                        appended = true;
                        continue;
                    }
                    // If the source was a temporary file or discovery only
                    // saw the destination, update that name exactly once.
                    to
                }
                Change::Upsert(to) => to,
            };
            if let Some(sort) = arrivals.empty.take() {
                let first = Session::first_arrival(path, sort);
                received(
                    FileUpdate::Present(first.current_occurrence()),
                    first.current(),
                    &first,
                );
                *session = Ok(Some(first));
                appended = true;
            } else if let Ok(Some(current)) = session {
                let arrival = current.arrive(path.clone());
                received(FileUpdate::Present(arrival.occurrence), &path, current);
                appended |= arrival.added;
            }
        }
        ctx.request_repaint();
        appended
    }

    pub fn changes_full(&self) -> bool {
        self.arrivals
            .as_ref()
            .is_some_and(|a| a.waiting.len() == CHANGE_LIMIT)
    }

    pub fn folder_since(&self) -> Option<f64> {
        self.folder_since
    }

    pub fn buffered_images(&self) -> usize {
        self.buffered_images.load(Ordering::Relaxed)
    }

    pub fn started_at(&self) -> Option<Instant> {
        self.started_at
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn shuffle_reports_each_image_before_releasing_the_grid() {
        use pureviewer::discovery::{Depth, Sort};
        let root = tempfile::tempdir().unwrap();
        for entry in ["z.png", "a.png", "ignored.txt"] {
            std::fs::write(root.path().join(entry), []).unwrap();
        }
        let mut updates = vec![];
        let session = OpenPaths::new(root.path().into(), vec![], Depth::Shallow)
            .sorted(Some(Sort::Shuffle))
            .discover(
                &AtomicBool::new(false),
                None,
                Some(&mut |_| panic!("global sort released a partial grid")),
                |progress| updates.push(progress),
            )
            .unwrap()
            .unwrap();
        use DiscoveryProgress::{BufferedImage, Folder};
        assert_eq!(updates, [Folder, BufferedImage, BufferedImage]);
        assert_eq!(session.len(), 2);
        assert_eq!(session.sort(), Sort::Shuffle);
    }

    #[test]
    fn closing_a_window_cancels_outstanding_directory_discovery() {
        let cancelled = Arc::new(AtomicBool::new(false));
        let (_worker, result) = mpsc::channel();
        let opening = Opening {
            active: vec![Discovery {
                first: "offline mount".into(),
                cancelled: cancelled.clone(),
                result,
            }],
            ..Opening::default()
        };
        drop(opening);
        assert!(cancelled.load(Ordering::Relaxed));
    }

    #[test]
    fn a_stalled_walk_defers_removal_but_invalidates_the_visible_file_action() {
        let ctx = egui::Context::default();
        let mut opening = Opening {
            started_at: Some(Instant::now()),
            ..Default::default()
        };
        let send = opening.synthetic_arrivals();
        let mut session = Ok(Some(Session::first_arrival(
            "old.png".into(),
            Sort::Original,
        )));
        send.send(Change::Remove("old.png".into())).unwrap();
        let mut cancelled = false;
        opening.receive_arrivals(&ctx, &mut session, true, |update, path, session| {
            cancelled =
                matches!(update, FileUpdate::Deferred { gone: true }) && path == session.current();
        });
        assert!(cancelled);
        assert_eq!(session.unwrap().unwrap().len(), 1);
    }

    #[test]
    fn a_local_drop_can_replace_a_stalled_discovery() {
        let ctx = egui::Context::default();
        let (stalled, result) = mpsc::channel();
        let mut opening = Opening {
            active: vec![Discovery {
                first: "offline mount".into(),
                cancelled: Arc::new(AtomicBool::new(false)),
                result,
            }],
            started_at: Some(Instant::now()),
            ..Opening::default()
        };
        let mut session = Ok(None);
        let (watch, arrivals) = Watch::synthetic();
        stalled.send(Message::Watch(watch)).unwrap();
        opening.update(&ctx, &mut session);
        arrivals.send("queued.png".into()).unwrap();
        let latest = OpenPaths::new(
            "local.png".into(),
            vec![],
            pureviewer::discovery::Depth::Shallow,
        );
        opening.submit(latest, &ctx);
        assert!(arrivals.send("late.png".into()).is_err());

        let deadline = Instant::now() + Duration::from_secs(2);
        let opened = loop {
            opening.update(&ctx, &mut session);
            if opening.started_at().is_none() {
                break session.unwrap().unwrap();
            }
            assert!(
                Instant::now() < deadline,
                "replacement waited for the offline mount"
            );
            std::thread::sleep(Duration::from_millis(1));
        };
        assert_eq!(opened.current(), std::path::Path::new("local.png"));

        // A watch that only finishes registration after the replacement
        // belongs to the superseded discovery as well.
        let (late_watch, late_arrivals) = Watch::synthetic();
        stalled.send(Message::Watch(late_watch)).unwrap();
        stalled
            .send(Message::Done(Ok(Some(Box::new(Session::single_file(
                "stale.png".into(),
            ))))))
            .unwrap();
        let mut session = Ok(Some(opened));
        opening.update(&ctx, &mut session);
        assert!(late_arrivals.send("stale.png".into()).is_err());
        assert_eq!(
            session.unwrap().unwrap().current(),
            std::path::Path::new("local.png")
        );
    }

    #[test]
    fn one_recursive_root_discovers_its_nested_images_in_the_opening_worker() {
        let root = tempfile::tempdir().unwrap();
        let nested = root.path().join("nested");
        std::fs::create_dir(&nested).unwrap();
        let image = nested.join("image.png");
        std::fs::copy("tests/images/red.png", &image).unwrap();

        let ctx = egui::Context::default();
        let mut opening = Opening::default();
        opening.submit(
            OpenPaths::new(
                root.path().to_owned(),
                vec![],
                pureviewer::discovery::Depth::Recursive,
            ),
            &ctx,
        );
        assert!(opening.started_at().is_some());
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut session = Ok(None);
        let selected = loop {
            opening.update(&ctx, &mut session);
            if opening.started_at().is_none() {
                break session.unwrap().unwrap();
            }
            assert!(Instant::now() < deadline, "recursive discovery stalled");
            std::thread::sleep(Duration::from_millis(1));
        };
        assert_eq!(selected.current(), image);
    }

    #[test]
    fn only_the_newest_drop_replaces_a_selection_while_discovery_is_pending() {
        let ctx = egui::Context::default();
        let mut opening = Opening::default();
        for path in ["first.png", "superseded.png", "newest.png"] {
            let paths = OpenPaths::from_drop(&[crate::session::dropped(path.into())]).unwrap();
            opening.submit(paths, &ctx);
        }

        let deadline = Instant::now() + Duration::from_secs(5);
        let mut session = Ok(None);
        let selected = loop {
            opening.update(&ctx, &mut session);
            if opening.started_at().is_none() {
                break session.unwrap().unwrap();
            }
            assert!(Instant::now() < deadline, "selection discovery stalled");
            std::thread::sleep(Duration::from_millis(1));
        };
        assert_eq!(selected.current(), std::path::Path::new("newest.png"));
        assert!(opening.started_at().is_none());
    }

    #[test]
    fn recursive_folder_publishes_sorted_prefixes_before_the_tree_is_complete() {
        use pureviewer::discovery::{Depth, Sort};
        let root = tempfile::tempdir().unwrap();
        let nested = root.path().join("b");
        std::fs::create_dir(&nested).unwrap();
        for n in 0..300 {
            std::fs::write(nested.join(format!("z{n}.png")), []).unwrap();
        }
        let last = root.path().join("c.png");
        std::fs::write(&last, []).unwrap();
        for sort in [Sort::Original, Sort::Name, Sort::Newest, Sort::Oldest] {
            let ctx = egui::Context::default();
            let mut opening = Opening::default();
            opening.submit(
                OpenPaths::new(root.path().to_owned(), vec![], Depth::Recursive).sorted(Some(sort)),
                &ctx,
            );
            let mut session = Ok(None);
            let deadline = Instant::now() + Duration::from_secs(5);
            let mut selected = None;
            let workers = crate::session::SortWorkers::default();
            loop {
                opening.update(&ctx, &mut session);
                let discovering = opening.started_at().is_some();
                if let Ok(Some(current)) = &mut session {
                    current.update_sort(&ctx, discovering, &workers);
                    assert_eq!(current.sort(), sort);
                    if selected.is_none() && discovering {
                        selected = Some(current.current_occurrence());
                    }
                    if !discovering && current.len() == 301 {
                        break;
                    }
                }
                assert!(Instant::now() < deadline);
                std::thread::yield_now();
            }
            let session = session.unwrap().unwrap();
            assert_eq!(session.len(), 301);
            assert_eq!(selected, Some(session.current_occurrence()));
            if sort == Sort::Name {
                assert_eq!(session.image(0), last);
                assert_eq!(session.image(3), nested.join("z2.png"));
            }
        }
    }
}
