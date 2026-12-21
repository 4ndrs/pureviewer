use crate::{
    loading::LoadError,
    session::{OpenPaths, Session},
};
use eframe::egui;
use std::{
    path::PathBuf,
    sync::mpsc::{self, TryRecvError},
    time::{Duration, Instant},
};

struct Discovery {
    first: PathBuf,
    result: mpsc::Receiver<Result<Session, LoadError>>,
}

#[derive(Default)]
pub struct Opening {
    active: Option<Discovery>,
    latest: Option<OpenPaths>,
    started_at: Option<Instant>,
}

impl Opening {
    pub fn submit(&mut self, paths: OpenPaths, ctx: &egui::Context) {
        self.started_at = Some(Instant::now());
        if self.active.is_some() {
            self.latest = Some(paths);
        } else {
            self.start(paths, ctx);
        }
    }

    fn start(&mut self, paths: OpenPaths, ctx: &egui::Context) {
        let (sender, result) = mpsc::channel();
        let first = paths.first.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let opened = paths.open();
            if sender.send(opened).is_ok() {
                ctx.request_repaint();
            }
        });
        self.active = Some(Discovery { first, result });
    }

    pub fn poll(&mut self, ctx: &egui::Context) -> Option<Result<Session, LoadError>> {
        let active = self.active.as_ref()?;
        let completed = match active.result.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Disconnected) => {
                Err(LoadError::new(&active.first, "Could not open selection"))
            }
            Err(TryRecvError::Empty) => return None,
        };
        self.active = None;
        if let Some(paths) = self.latest.take() {
            self.start(paths, ctx);
            return None;
        }
        self.started_at = None;
        Some(completed)
    }

    pub fn started_at(&self) -> Option<Instant> {
        self.started_at
    }

    pub fn remaining_delay(&self) -> Option<Duration> {
        self.started_at
            .map(|start| Duration::from_millis(150).saturating_sub(start.elapsed()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert!(opening.remaining_delay().is_none());
    }
}
