use crate::loading::{self, LoadError};
use eframe::egui;
use std::{
    path::PathBuf,
    sync::mpsc::Receiver,
    time::{Duration, Instant},
};

type Decoded = Result<egui::ColorImage, LoadError>;

const DELAY: Duration = Duration::from_millis(150);

fn start_decode(path: PathBuf, ctx: egui::Context) -> Receiver<Decoded> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let result = std::panic::catch_unwind(|| {
            loading::load(&path).map(|pixels| {
                let size = [pixels.width() as usize, pixels.height() as usize];
                egui::ColorImage::from_rgba_unmultiplied(size, &pixels)
            })
        })
        .unwrap_or_else(|_| {
            Err(LoadError {
                filename: path
                    .file_name()
                    .unwrap_or(path.as_os_str())
                    .to_string_lossy()
                    .into_owned(),
                reason: "Could not decode image",
            })
        });
        if tx.send(result).is_ok() {
            ctx.request_repaint();
        }
    });
    rx
}

pub enum Content {
    Waiting(Duration),
    Loading,
    Image(egui::TextureHandle),
    Error(LoadError),
}

pub struct Loader {
    start: Box<dyn Fn(PathBuf) -> Receiver<Decoded>>,
    queued: Option<PathBuf>,
    active: Option<Receiver<Decoded>>,
    content: Content,
    deadline: Option<Instant>,
}

impl Loader {
    pub fn new(ctx: egui::Context) -> Self {
        Self::with_decoder(move |path| start_decode(path, ctx.clone()))
    }

    fn with_decoder(start: impl Fn(PathBuf) -> Receiver<Decoded> + 'static) -> Self {
        Self {
            start: Box::new(start),
            queued: None,
            active: None,
            content: Content::Loading,
            deadline: None,
        }
    }

    pub fn request(&mut self, path: PathBuf, now: Instant) {
        self.content = Content::Waiting(DELAY);
        if self.active.is_some() {
            self.queued = Some(path);
        } else {
            self.active = Some((self.start)(path));
        }
        self.deadline = Some(now + DELAY);
    }

    pub fn poll(&mut self, ctx: &egui::Context, now: Instant) -> &Content {
        if let Some(rx) = &self.active
            && let Ok(result) = rx.try_recv()
        {
            self.active = None;
            // A queued request supersedes any result from the active worker.
            if let Some(path) = self.queued.take() {
                drop(result);
                self.active = Some((self.start)(path));
            } else {
                self.content = match result {
                    Ok(image) => Content::Image(ctx.load_texture(
                        "current image",
                        image,
                        egui::TextureOptions::LINEAR,
                    )),
                    Err(error) => Content::Error(error),
                };
                self.deadline = None;
            }
        }
        if let Some(deadline) = self.deadline {
            self.content = if now < deadline {
                Content::Waiting(deadline - now)
            } else {
                Content::Loading
            };
        }
        &self.content
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    fn controlled() -> (Loader, Receiver<(PathBuf, mpsc::Sender<Decoded>)>) {
        let (jobs, requests) = mpsc::channel();
        let loader = Loader::with_decoder(move |path| {
            let (tx, rx) = mpsc::channel();
            jobs.send((path, tx)).unwrap();
            rx
        });
        (loader, requests)
    }

    #[test]
    fn slow_image_shows_loading_only_after_150_ms() {
        let ctx = egui::Context::default();
        let now = Instant::now();
        let (mut loader, jobs) = controlled();
        loader.request("slow.png".into(), now);
        let (_, _tx) = jobs.try_recv().unwrap();
        assert!(
            matches!(loader.poll(&ctx, now + Duration::from_millis(149)),
            Content::Waiting(delay) if *delay == Duration::from_millis(1))
        );
        assert!(matches!(
            loader.poll(&ctx, now + Duration::from_millis(150)),
            Content::Loading
        ));
    }

    fn pixels() -> Decoded {
        Ok(egui::ColorImage::filled([3, 2], egui::Color32::RED))
    }

    #[test]
    fn fast_image_stays_visible_past_the_deadline() {
        let ctx = egui::Context::default();
        let now = Instant::now();
        let (mut loader, jobs) = controlled();
        loader.request("fast.png".into(), now);
        let (_, tx) = jobs.try_recv().unwrap();
        tx.send(pixels()).unwrap();
        assert!(
            matches!(loader.poll(&ctx, now + Duration::from_millis(30)), Content::Image(t) if t.size() == [3, 2])
        );
        assert!(matches!(
            loader.poll(&ctx, now + Duration::from_secs(1)),
            Content::Image(_)
        ));
    }

    #[test]
    fn delayed_failure_replaces_loading_with_the_error() {
        let ctx = egui::Context::default();
        let now = Instant::now();
        let (mut loader, jobs) = controlled();
        loader.request("bad.png".into(), now);
        let (_, tx) = jobs.try_recv().unwrap();
        let later = now + Duration::from_secs(1);
        assert!(matches!(loader.poll(&ctx, later), Content::Loading));
        tx.send(Err(LoadError {
            filename: "bad.png".into(),
            reason: "Invalid or corrupt image",
        }))
        .unwrap();
        assert!(matches!(loader.poll(&ctx, later), Content::Error(e) if e.filename == "bad.png"));
    }

    #[test]
    fn only_latest_request_runs_after_an_obsolete_decode() {
        let ctx = egui::Context::default();
        let now = Instant::now();
        let (mut loader, jobs) = controlled();
        loader.request("first.png".into(), now);
        let (_, first_tx) = jobs.try_recv().unwrap();
        let later = now + Duration::from_secs(1);
        loader.request("skipped.png".into(), later);
        loader.request("latest.png".into(), later);
        assert!(matches!(loader.poll(&ctx, later), Content::Waiting(_)));
        first_tx.send(pixels()).unwrap();
        assert!(jobs.try_recv().is_err());
        assert!(matches!(loader.poll(&ctx, later), Content::Waiting(_)));
        let (path, tx) = jobs.try_recv().unwrap();
        assert_eq!(path, PathBuf::from("latest.png"));
        tx.send(pixels()).unwrap();
        assert!(matches!(loader.poll(&ctx, later), Content::Image(_)));
    }

    #[test]
    fn new_request_releases_the_previous_texture() {
        let ctx = egui::Context::default();
        let now = Instant::now();
        let (mut loader, jobs) = controlled();
        loader.request("first.png".into(), now);
        let (_, tx) = jobs.try_recv().unwrap();
        tx.send(pixels()).unwrap();
        let Content::Image(texture) = loader.poll(&ctx, now) else {
            panic!()
        };
        let id = texture.id();
        loader.request("next.png".into(), now);
        assert!(ctx.tex_manager().read().meta(id).is_none());
    }

    #[test]
    fn fast_result_ready_before_first_frame_skips_loading() {
        let ctx = egui::Context::default();
        let now = Instant::now();
        let (mut loader, jobs) = controlled();
        loader.request("fast.png".into(), now);
        let (_, tx) = jobs.try_recv().unwrap();
        tx.send(pixels()).unwrap();
        assert!(matches!(
            loader.poll(&ctx, now + Duration::from_secs(1)),
            Content::Image(_)
        ));
    }
}
