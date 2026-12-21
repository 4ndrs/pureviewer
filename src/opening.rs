use crate::{
    loading::LoadError,
    session::{OpenPaths, Session},
};
use eframe::egui;
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, TryRecvError},
    },
    time::Instant,
};

const MAX_DISCOVERIES: usize = 2;

struct Discovery {
    first: PathBuf,
    cancelled: Arc<AtomicBool>,
    result: mpsc::Receiver<Result<Session, LoadError>>,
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
        let (sender, result) = mpsc::channel();
        let first = paths.first.clone();
        let cancelled = Arc::new(AtomicBool::new(false));
        let worker_cancelled = Arc::clone(&cancelled);
        let repaint = crate::window::Repaint::current(ctx);
        let store = self.store.clone();
        std::thread::spawn(move || {
            let opened = paths.open_with_store(&worker_cancelled, store.as_ref());
            if sender.send(opened).is_ok() {
                repaint.request();
            }
        });
        self.active.push(Discovery {
            first,
            cancelled,
            result,
        });
    }

    pub fn poll(&mut self, ctx: &egui::Context) -> Option<Result<Session, LoadError>> {
        let mut completed = None;
        self.active.retain(|discovery| {
            let result = match discovery.result.try_recv() {
                Ok(result) => result,
                Err(TryRecvError::Disconnected) => {
                    Err(LoadError::new(&discovery.first, "Could not open selection"))
                }
                Err(TryRecvError::Empty) => return true,
            };
            if !discovery.cancelled.load(Ordering::Relaxed) {
                completed = Some(result);
            }
            false
        });
        self.start_latest(ctx);
        if completed.is_some() {
            self.started_at = None;
        }
        completed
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
        let opened = loop {
            if let Some(result) = opening.poll(&ctx) {
                break result.unwrap();
            }
            assert!(
                Instant::now() < deadline,
                "replacement waited for the offline mount"
            );
            std::thread::sleep(Duration::from_millis(1));
        };
        assert_eq!(opened.current(), std::path::Path::new("local.png"));

        stalled.send(Session::open("stale.png".into())).unwrap();
        assert!(opening.poll(&ctx).is_none());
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
        let selected = loop {
            if let Some(result) = opening.poll(&ctx) {
                break result.unwrap();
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
        let selected = loop {
            if let Some(result) = opening.poll(&ctx) {
                break result.unwrap();
            }
            assert!(Instant::now() < deadline, "selection discovery stalled");
            std::thread::sleep(Duration::from_millis(1));
        };
        assert_eq!(selected.current(), std::path::Path::new("newest.png"));
        assert!(opening.started_at().is_none());
    }
}
