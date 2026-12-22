use crate::{
    loading::LoadError,
    session::{DiscoveryProgress, OpenPaths, SelectionBatch, Session},
};
use eframe::egui;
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

#[derive(Default)]
pub struct Update {
    pub folder: bool,
    pub appended: bool,
}

enum Message {
    Folder,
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

#[derive(Default)]
pub struct Opening {
    store: Option<pureviewer::preferences::Store>,
    active: Vec<Discovery>,
    latest: Option<OpenPaths>,
    buffered_images: Arc<AtomicUsize>,
    started_at: Option<Instant>,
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
        let store = self.store.clone();
        let buffered_images = self.buffered_images.clone();
        std::thread::spawn(move || {
            let send = |message| {
                if sender.send(message).is_ok() {
                    repaint.request();
                }
            };
            let opened = paths.discover(
                &worker_cancelled,
                store.as_ref(),
                Some(&mut |batch| send(Message::Batch(batch))),
                |progress| match progress {
                    DiscoveryProgress::Folder => send(Message::Folder),
                    DiscoveryProgress::BufferedImage => {
                        buffered_images.fetch_add(1, Ordering::Relaxed);
                    }
                },
            );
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
            // Yield between batches to keep rendering responsive during large walks.
            for _ in 0..4 {
                match discovery.result.try_recv() {
                    Ok(Message::Folder) => update.folder |= !cancelled,
                    Ok(Message::Batch(entries)) => {
                        let entries = entries.take();
                        if !cancelled && let Ok(current) = session {
                            if let Some(current) = current {
                                current.append(entries);
                            } else {
                                *current = entries.into_session();
                            }
                            update.appended = true;
                        }
                    }
                    Ok(Message::Done(result)) => {
                        if !cancelled {
                            match result {
                                Ok(Some(complete)) => *session = Ok(Some(*complete)),
                                Err(error) => *session = Err(error),
                                Ok(None) => {}
                            }
                            self.started_at = None;
                        }
                        return false;
                    }
                    Err(TryRecvError::Disconnected) => {
                        if !cancelled {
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
        self.start_latest(ctx);
        update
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
    fn globally_sorted_folder_reports_each_image_before_releasing_the_grid() {
        use pureviewer::discovery::{Depth, Sort};
        let root = tempfile::tempdir().unwrap();
        for entry in ["z.png", "a.png", "ignored.txt"] {
            std::fs::write(root.path().join(entry), []).unwrap();
        }
        let mut updates = vec![];
        let session = OpenPaths::new(root.path().into(), vec![], Depth::Shallow)
            .sorted(Some(Sort::Name))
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
        assert_eq!(session.current(), root.path().join("a.png"));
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
    fn a_local_drop_can_replace_a_stalled_discovery() {
        let ctx = egui::Context::default();
        let (stalled, result) = mpsc::channel();
        let mut opening = Opening {
            active: vec![Discovery {
                first: "offline mount".into(),
                cancelled: Arc::new(AtomicBool::new(false)),
                result,
            }],
            ..Opening::default()
        };
        let latest = OpenPaths::new(
            "local.png".into(),
            vec![],
            pureviewer::discovery::Depth::Shallow,
        );
        opening.submit(latest, &ctx);

        let deadline = Instant::now() + Duration::from_secs(2);
        let mut session = Ok(None);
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

        stalled
            .send(Message::Done(Ok(Some(Box::new(Session::single_file(
                "stale.png".into(),
            ))))))
            .unwrap();
        let mut session = Ok(Some(opened));
        opening.update(&ctx, &mut session);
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
            let paths = OpenPaths::from_drop(&[egui::DroppedFile {
                path: Some(path.into()),
                ..Default::default()
            }])
            .unwrap();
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
    fn original_order_is_progressive_while_global_order_waits_for_the_entire_tree() {
        use pureviewer::discovery::{Depth, Sort};
        let root = tempfile::tempdir().unwrap();
        let nested = root.path().join("b");
        std::fs::create_dir(&nested).unwrap();
        for n in 0..300 {
            std::fs::write(nested.join(format!("z{n}.png")), []).unwrap();
        }
        let last = root.path().join("c.png");
        std::fs::write(&last, []).unwrap();
        for sort in [Sort::Original, Sort::Name] {
            let ctx = egui::Context::default();
            let mut opening = Opening::default();
            opening.submit(
                OpenPaths::new(root.path().to_owned(), vec![], Depth::Recursive).sorted(Some(sort)),
                &ctx,
            );
            let mut session = Ok(None);
            let deadline = Instant::now() + Duration::from_secs(5);
            let mut selected = None;
            while opening.started_at().is_some() {
                opening.update(&ctx, &mut session);
                if let Ok(Some(current)) = &mut session
                    && current.len() < 301
                {
                    assert_eq!(sort, Sort::Original);
                    if selected.is_none() && current.len() >= 2 {
                        current.select(1);
                        selected = Some(current.current_occurrence());
                    }
                }
                assert!(Instant::now() < deadline);
                std::thread::yield_now();
            }
            let session = session.unwrap().unwrap();
            assert_eq!(session.len(), 301);
            if sort == Sort::Original {
                assert_eq!(selected, Some(session.current_occurrence()));
            } else {
                assert_eq!(session.current(), last);
            }
        }
    }
}
