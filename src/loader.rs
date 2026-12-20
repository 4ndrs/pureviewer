use crate::{
    loading::{self, LoadError},
    memory::{Budget, Reservation},
};
use eframe::egui;
use std::{
    path::PathBuf,
    sync::mpsc::Receiver,
    time::{Duration, Instant},
};

type Decoded = Result<(egui::ColorImage, Reservation), LoadError>;

const DELAY: Duration = Duration::from_millis(150);

fn start_decode(path: PathBuf, ctx: egui::Context, budget: Budget) -> Receiver<Decoded> {
    let (tx, rx) = std::sync::mpsc::channel();
    let max_side = ctx.input(|input| input.max_texture_side);
    std::thread::spawn(move || {
        let result = std::panic::catch_unwind(|| {
            loading::load_reserved(&path, max_side, &budget).map(|(pixels, reservation)| {
                let size = [pixels.width() as usize, pixels.height() as usize];
                (
                    egui::ColorImage::from_rgba_unmultiplied(size, &pixels),
                    reservation,
                )
            })
        })
        .unwrap_or_else(|_| Err(LoadError::new(&path, "Could not decode image")));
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
    active: Option<(PathBuf, Receiver<Decoded>)>,
    content: Content,
    texture_reservation: Option<Reservation>,
    deadline: Option<Instant>,
}

impl Loader {
    pub fn showing_image(&self) -> bool {
        matches!(self.content, Content::Image(_))
    }

    pub fn new(ctx: egui::Context, budget: Budget) -> Self {
        Self::with_decoder(move |path| start_decode(path, ctx.clone(), budget.clone()))
    }

    fn with_decoder(start: impl Fn(PathBuf) -> Receiver<Decoded> + 'static) -> Self {
        Self {
            start: Box::new(start),
            queued: None,
            active: None,
            content: Content::Loading,
            texture_reservation: None,
            deadline: None,
        }
    }

    pub fn clear(&mut self) {
        self.content = Content::Loading;
        self.texture_reservation = None;
        self.queued = None;
        self.deadline = None;
    }

    pub fn request(&mut self, path: PathBuf, now: Instant) {
        self.content = Content::Waiting(DELAY);
        self.texture_reservation = None;
        if self.active.is_some() {
            self.queued = Some(path);
        } else {
            self.active = Some((path.clone(), (self.start)(path)));
        }
        self.deadline = Some(now + DELAY);
    }

    pub fn poll(&mut self, ctx: &egui::Context, now: Instant) -> &Content {
        if let Some((path, rx)) = &self.active
            && let Ok(result) = rx.try_recv()
        {
            let result = result.and_then(|(image, reservation)| {
                let max_side = ctx.input(|i| i.max_texture_side);
                if image.size.iter().any(|&side| side > max_side) {
                    return Err(LoadError::new(path, "Image too large"));
                }
                Ok((image, reservation))
            });
            self.active = None;
            // A queued request supersedes any result from the active worker.
            if let Some(path) = self.queued.take() {
                drop(result);
                self.active = Some((path.clone(), (self.start)(path)));
            } else if self.deadline.is_some() {
                // A failed directory drop can clear the request while decoding.
                self.content = match result {
                    Ok((image, mut reservation)) => {
                        // Allow for the queued upload as well as the texture.
                        assert!(reservation.resize(image.pixels.len() as u64 * 8));
                        self.texture_reservation = Some(reservation);
                        Content::Image(ctx.load_texture(
                            "current image",
                            image,
                            egui::TextureOptions::LINEAR,
                        ))
                    }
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

    fn decoded(image: egui::ColorImage) -> Decoded {
        let bytes = image.pixels.len() as u64 * 16;
        Ok((image, Budget::new(bytes).reserve(bytes).unwrap()))
    }

    fn pixels() -> Decoded {
        decoded(egui::ColorImage::filled([3, 2], egui::Color32::RED))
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
        let budget = Budget::new(96);
        let reservation = budget.reserve(96).unwrap();
        tx.send(Ok((
            egui::ColorImage::filled([3, 2], egui::Color32::RED),
            reservation,
        )))
        .unwrap();
        let Content::Image(texture) = loader.poll(&ctx, now) else {
            panic!()
        };
        let id = texture.id();
        assert!(budget.reserve(49).is_none());
        assert!(budget.reserve(48).is_some());
        loader.request("next.png".into(), now);
        assert!(ctx.tex_manager().read().meta(id).is_none());
        assert!(budget.reserve(96).is_some());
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

    #[test]
    fn upload_rechecks_the_current_texture_limit() {
        let ctx = egui::Context::default();
        let now = Instant::now();
        let (mut loader, jobs) = controlled();
        loader.request("folder/wide.png".into(), now);
        let (_, tx) = jobs.try_recv().unwrap();
        let width = ctx.input(|i| i.max_texture_side) + 1;
        tx.send(decoded(egui::ColorImage::filled(
            [width, 1],
            egui::Color32::RED,
        )))
        .unwrap();
        assert!(
            matches!(loader.poll(&ctx, now), Content::Error(e) if e.filename == "wide.png" && e.reason == "Image too large")
        );
    }

    #[test]
    fn dropping_an_empty_directory_supersedes_pending_and_queued_images() {
        let ctx = egui::Context::default();
        let now = Instant::now();
        let (mut loader, jobs) = controlled();
        loader.request("old.png".into(), now);
        let (_, tx) = jobs.try_recv().unwrap();
        loader.request("queued.png".into(), now);
        loader.clear();
        tx.send(pixels()).unwrap();
        assert!(matches!(loader.poll(&ctx, now), Content::Loading));
        assert!(jobs.try_recv().is_err());
        loader.request("new.png".into(), now);
        assert_eq!(jobs.try_recv().unwrap().0, PathBuf::from("new.png"));
    }
}
