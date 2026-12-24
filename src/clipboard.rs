use crate::{
    loading,
    memory::{Budget, Reservation},
    rotation::Rotation,
    session::Session,
};
use eframe::egui;
use std::{
    io::Write,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

pub struct Png {
    pub bytes: Vec<u8>,
    _hold: Reservation,
}

const LARGE: &str = "Image too large to copy";
const CHANGED: &str = "Image changed since loading";
const ENCODE: &str = "Could not encode image";

fn prepare(
    path: &Path,
    version: loading::SourceVersion,
    rotation: Rotation,
    budget: &Budget,
    cancelled: &AtomicBool,
) -> Result<Png, &'static str> {
    if loading::SourceVersion::read(path).ok_or("Image unavailable")? != version {
        return Err(CHANGED);
    }
    let (mut pixels, mut hold, info) =
        loading::load_cancelable(path, usize::MAX, budget, cancelled).map_err(|error| {
            if error.hard_limit {
                LARGE
            } else {
                error.reason
            }
        })?;
    if info.animation.is_some() {
        return Err("Cannot copy animations");
    }
    if info.reduced_from.is_some() {
        return Err(LARGE);
    }
    let raw = pixels.len() as u64;
    let reserve = |hold: &mut Reservation, size| hold.try_resize(size).map_err(|_| LARGE);
    reserve(&mut hold, 2 * raw)?;
    pixels = match rotation.clockwise_turns() {
        1 => image::imageops::rotate90(&pixels),
        2 => image::imageops::rotate180(&pixels),
        3 => image::imageops::rotate270(&pixels),
        _ => pixels,
    };
    // Stream rows into a fixed slice. Allow filter bytes, chunk framing,
    // deflate overhead, three row buffers and compression scratch.
    let capacity = raw + raw / 8 + u64::from(pixels.height()) * 2 + 4096;
    reserve(
        &mut hold,
        raw + capacity + 12 * u64::from(pixels.width()) + (2 << 20),
    )?;
    let capacity = usize::try_from(capacity).map_err(|_| LARGE)?;
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(capacity).map_err(|_| LARGE)?;
    bytes.resize(capacity, 0);
    let mut output = std::io::Cursor::new(bytes.as_mut_slice());
    let mut encoder = png::Encoder::new(&mut output, pixels.width(), pixels.height());
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_compression(png::Compression::Fast);
    let mut writer = encoder.write_header().map_err(|_| ENCODE)?;
    let mut stream = writer.stream_writer().map_err(|_| ENCODE)?;
    for chunk in pixels.as_raw().chunks(64 << 10) {
        if cancelled.load(Ordering::Relaxed) {
            return Err("Copy cancelled");
        }
        stream.write_all(chunk).map_err(|_| ENCODE)?;
    }
    stream.finish().map_err(|_| ENCODE)?;
    writer.finish().map_err(|_| ENCODE)?;
    let len = output.position() as usize;
    drop(pixels);
    bytes.truncate(len);
    bytes.shrink_to_fit();
    // AppKit takes a second copy, while Wayland retains the same buffer.
    let copies = if cfg!(target_os = "macos") { 2 } else { 1 };
    reserve(&mut hold, copies * bytes.capacity() as u64)?;
    if info.version != Some(version) || loading::SourceVersion::read(path) != Some(version) {
        return Err(CHANGED);
    }
    Ok(Png { bytes, _hold: hold })
}

struct Target {
    version: loading::SourceVersion,
    occurrence: (u64, usize),
    path: PathBuf,
    rotation: Option<Rotation>,
}

impl Target {
    fn valid(&self, session: &Session, gallery: bool) -> bool {
        match self.rotation {
            Some(rotation) => {
                !gallery
                    && self.occurrence == session.current_occurrence()
                    && rotation == session.rotation()
            }
            None => gallery && self.occurrence.0 == session.session_id,
        }
    }
}

type ResultPng = Result<Png, &'static str>;
struct Job {
    version: loading::SourceVersion,
    path: PathBuf,
    rotation: Rotation,
    budget: Budget,
    cancelled: Arc<AtomicBool>,
    send: mpsc::Sender<ResultPng>,
    ctx: egui::Context,
    viewport: egui::ViewportId,
}

// Only the newest request can publish. One decoder runs at a time even
// across Finder windows and when a superseded filesystem read is blocked.
struct Queue {
    latest: Option<Arc<AtomicBool>>,
    queued: Option<Job>,
    running: bool,
}
static QUEUE: Mutex<Queue> = Mutex::new(Queue {
    latest: None,
    queued: None,
    running: false,
});

impl Queue {
    fn cancel(&mut self) {
        if let Some(flag) = self.latest.take() {
            flag.store(true, Ordering::Relaxed);
        }
        self.queued = None;
    }

    fn submit(&mut self, job: Job) {
        self.latest = Some(job.cancelled.clone());
        self.queued = Some(job);
        if !self.running {
            self.running = std::thread::Builder::new()
                .name("copy image".into())
                .spawn(Self::run)
                .is_ok();
            if !self.running {
                self.queued = None;
            }
        }
    }

    fn run() {
        loop {
            let job = {
                let mut queue = QUEUE.lock().unwrap();
                let Some(job) = queue.queued.take() else {
                    queue.running = false;
                    return;
                };
                job
            };
            if job.cancelled.load(Ordering::Relaxed) {
                continue;
            }
            let result = std::panic::catch_unwind(|| {
                prepare(
                    &job.path,
                    job.version,
                    job.rotation,
                    &job.budget,
                    &job.cancelled,
                )
            })
            .unwrap_or(Err("Could not copy image"));
            if job.send.send(result).is_ok() {
                job.ctx.request_repaint_of(job.viewport);
            }
        }
    }
}

pub fn copy_text(ctx: &egui::Context, text: String) {
    QUEUE.lock().unwrap().cancel();
    ctx.copy_text(text);
}

struct Pending {
    target: Target,
    cancelled: Arc<AtomicBool>,
    started: Instant,
    result: mpsc::Receiver<ResultPng>,
    destination: Destination,
}

impl Drop for Pending {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}

pub struct CopyImage {
    budget: Budget,
    target: Option<Target>,
    pending: Option<Pending>,
    notice: Option<(f64, &'static str)>,
    #[cfg(test)]
    pub copied: Option<Png>,
}

const UNAVAILABLE: &str = "Clipboard unavailable";

impl CopyImage {
    pub fn new(budget: Budget) -> Self {
        Self {
            budget,
            target: None,
            pending: None,
            notice: None,
            #[cfg(test)]
            copied: None,
        }
    }

    pub fn target(
        &mut self,
        session: &Session,
        index: Option<(usize, loading::SourceVersion)>,
        gallery: bool,
    ) {
        self.target = index.map(|(index, version)| Target {
            version,
            occurrence: session.occurrence(index),
            path: session.image(index).to_owned(),
            rotation: (!gallery).then(|| session.rotation()),
        });
    }

    pub fn cancel(&mut self) {
        self.target = None;
        self.pending = None;
    }

    fn notify(&mut self, ctx: &egui::Context, message: &'static str) {
        self.notice = Some((ctx.input(|i| i.time) + 3., message));
    }

    pub fn copy_path(&mut self, ctx: &egui::Context, path: String) {
        copy_text(ctx, path);
        self.pending = None;
        self.notify(ctx, "Path copied");
    }

    pub fn invalidate(&mut self, path: &Path) {
        if self
            .target
            .as_ref()
            .is_some_and(|target| target.path == path)
        {
            self.target = None;
        }
        if self
            .pending
            .as_ref()
            .is_some_and(|job| job.target.path == path)
        {
            self.pending = None;
        }
    }

    pub fn has_target(&self, session: &Session) -> bool {
        self.target
            .as_ref()
            .is_some_and(|target| target.valid(session, true))
    }

    pub fn start(
        &mut self,
        ctx: &egui::Context,
        #[cfg(target_os = "linux")] listener: Option<&crate::wayland::Listener>,
    ) {
        let Some(target) = self.target.take() else {
            self.notify(ctx, "Image unavailable");
            ctx.request_repaint();
            return;
        };
        self.pending = None;
        self.notice = None;
        let mut queue = QUEUE.lock().unwrap();
        queue.cancel();
        ctx.request_repaint();
        let Some(destination) = Destination::capture(
            #[cfg(target_os = "linux")]
            listener,
        ) else {
            self.notify(ctx, UNAVAILABLE);
            return;
        };
        let (send, result) = mpsc::channel();
        let cancelled = Arc::new(AtomicBool::new(false));
        queue.submit(Job {
            version: target.version,
            path: target.path.clone(),
            rotation: target.rotation.unwrap_or_default(),
            budget: self.budget.clone(),
            cancelled: cancelled.clone(),
            ctx: ctx.clone(),
            viewport: ctx.viewport_id(),
            send,
        });
        self.pending = Some(Pending {
            target,
            cancelled,
            started: Instant::now(),
            result,
            destination,
        });
    }

    pub fn poll(&mut self, ctx: &egui::Context, session: Option<&Session>, gallery: bool) {
        if let Some(pending) = self.pending.take() {
            if pending.cancelled.load(Ordering::Relaxed)
                || !ctx.input(|i| {
                    i.focused
                        && !i.viewport().close_requested()
                        && !i.events.contains(&egui::Event::WindowFocused(false))
                })
                || !session.is_some_and(|s| pending.target.valid(s, gallery))
            {
                return;
            }
            let result = match pending.result.try_recv() {
                Ok(result) => result,
                Err(mpsc::TryRecvError::Disconnected) => Err("Could not copy image"),
                Err(mpsc::TryRecvError::Empty) => {
                    let delay =
                        Duration::from_millis(150).saturating_sub(pending.started.elapsed());
                    if delay.is_zero() {
                        status(ctx, "Copying image…");
                    } else {
                        ctx.request_repaint_after(delay);
                    }
                    self.pending = Some(pending);
                    return;
                }
            };
            let _queue = QUEUE.lock().unwrap();
            if pending.cancelled.load(Ordering::Relaxed) {
                return;
            }
            let published = result.and_then(|png| {
                #[cfg(test)]
                if matches!(pending.destination, Destination::Test) {
                    self.copied = Some(png);
                    return Ok(());
                }
                pending.destination.publish(png)
            });
            self.notify(ctx, published.err().unwrap_or("Image copied"));
        }
        if let Some((expires, message)) = self.notice {
            let remaining = expires - ctx.input(|i| i.time);
            if remaining <= 0. {
                self.notice = None;
            } else {
                status(ctx, message);
                ctx.request_repaint_after(Duration::from_secs_f64(remaining));
            }
        }
    }
}

fn status(ctx: &egui::Context, message: &str) {
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Foreground,
        egui::Id::unique("copy image"),
    ));
    let galley = painter.layout_no_wrap(
        message.into(),
        egui::FontId::proportional(14.),
        egui::Color32::WHITE,
    );
    let rect = egui::Align2::CENTER_TOP.anchor_size(
        ctx.content_rect().center_top() + egui::vec2(0., 10.),
        galley.size(),
    );
    painter.rect_filled(rect.expand(5.), 4., egui::Color32::from_black_alpha(200));
    painter.galley(rect.min, galley, egui::Color32::WHITE);
}

enum Destination {
    #[cfg(target_os = "macos")]
    Mac(isize),
    #[cfg(target_os = "linux")]
    Wayland(crate::wayland::Selection),
    #[cfg(test)]
    Test,
}

#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn pureviewer_change_count() -> isize;
    fn pureviewer_copy_png(data: *const u8, len: usize, expected: isize) -> bool;
}

impl Destination {
    fn capture(
        #[cfg(target_os = "linux")] listener: Option<&crate::wayland::Listener>,
    ) -> Option<Self> {
        #[cfg(test)]
        if cfg!(test) {
            return Some(Self::Test);
        }
        #[cfg(target_os = "macos")]
        // SAFETY: called from the viewer's UI thread.
        unsafe {
            Some(Self::Mac(pureviewer_change_count()))
        }
        #[cfg(target_os = "linux")]
        listener?.selection().map(Self::Wayland)
    }

    fn publish(&self, png: Png) -> Result<(), &'static str> {
        let success = match self {
            #[cfg(target_os = "macos")]
            // SAFETY: AppKit copies the slice synchronously before it returns.
            Self::Mac(count) => unsafe {
                pureviewer_copy_png(png.bytes.as_ptr(), png.bytes.len(), *count)
            },
            #[cfg(target_os = "linux")]
            Self::Wayland(selection) => selection.publish(png),
            #[cfg(test)]
            Self::Test => unreachable!(),
        };
        success.then_some(()).ok_or(UNAVAILABLE)
    }
}

#[cfg(test)]
pub static COPY_TEST: Mutex<()> = Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;
    fn prepare(
        path: &Path,
        rotation: Rotation,
        budget: &Budget,
        cancelled: &AtomicBool,
    ) -> ResultPng {
        let version = loading::SourceVersion::read(path).ok_or("Image unavailable")?;
        super::prepare(path, version, rotation, budget, cancelled)
    }
    #[test]
    fn copied_png_bakes_in_source_orientation_then_viewer_turn() {
        let mut rotation = Rotation::default();
        rotation.turn(crate::rotation::Turn::Right);
        let png = prepare(
            Path::new("tests/images/corners-mirror.png"),
            rotation,
            &Budget::new(8 << 20),
            &AtomicBool::new(false),
        )
        .unwrap();
        let pixels = image::load_from_memory(&png.bytes).unwrap().into_rgba8();
        assert_eq!(pixels.dimensions(), (2, 3));
        assert_eq!(
            pixels.pixels().map(|p| p[0]).collect::<Vec<_>>(),
            [60, 30, 50, 20, 40, 10]
        );
        assert!(!png.bytes.windows(4).any(|w| w == b"eXIf"));
    }

    #[test]
    fn png_preserves_straight_alpha_and_releases_the_shared_budget() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("alpha.png");
        let pixels =
            image::RgbaImage::from_raw(3, 1, vec![10, 20, 30, 0, 40, 50, 60, 67, 70, 80, 90, 255])
                .unwrap();
        pixels.save(&path).unwrap();
        let budget = Budget::new(8 << 20);
        let png = prepare(&path, Rotation::default(), &budget, &AtomicBool::new(false)).unwrap();
        assert_eq!(
            image::load_from_memory(&png.bytes).unwrap().into_rgba8(),
            pixels
        );
        assert!(budget.try_reserve(budget.limit()).is_err());
        drop(png);
        assert!(budget.try_reserve(budget.limit()).is_ok());
    }

    #[test]
    fn overly_large_copy_cannot_fall_back_to_a_reduced_image() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("photo.png");
        image::RgbaImage::new(1024, 1024).save(&path).unwrap();
        let budget = Budget::new(4 << 20);
        let result = prepare(&path, Rotation::default(), &budget, &AtomicBool::new(false));
        assert_eq!(result.err(), Some("Image too large to copy"));
        assert!(budget.try_reserve(budget.limit()).is_ok());
    }

    #[test]
    fn unavailable_and_animated_sources_never_produce_a_png() {
        let budget = Budget::new(8 << 20);
        for (path, message) in [
            ("tests/images/red.gif", "Cannot copy animations"),
            ("tests/images/absent.png", "Image unavailable"),
        ] {
            assert_eq!(
                prepare(
                    Path::new(path),
                    Rotation::default(),
                    &budget,
                    &AtomicBool::new(false)
                )
                .err(),
                Some(message)
            );
            assert!(budget.try_reserve(budget.limit()).is_ok());
        }
    }

    #[test]
    fn newer_window_and_text_copy_supersede_finished_but_unpublished_images() {
        use crate::test_ui::TestContext;
        let _guard = COPY_TEST.lock().unwrap();
        let ctx = egui::Context::default();
        let session = Session::single_file("tests/images/red.png".into());
        let mut first = CopyImage::new(Budget::new(8 << 20));
        let mut second = CopyImage::new(Budget::new(8 << 20));
        let finish_image = |copy: &mut CopyImage| {
            copy.target(
                &session,
                Some((0, loading::SourceVersion::read(session.current()).unwrap())),
                false,
            );
            copy.start(
                &ctx,
                #[cfg(target_os = "linux")]
                None,
            );
            let deadline = Instant::now() + Duration::from_secs(3);
            while QUEUE.lock().unwrap().running {
                assert!(Instant::now() < deadline);
                std::thread::yield_now();
            }
        };
        finish_image(&mut first);
        finish_image(&mut second);
        first.poll(&ctx, Some(&session), false);
        assert!(first.copied.is_none());
        let unrelated = ctx.test_pass(Default::default(), |ctx| {
            copy_text(ctx, "email".into());
            second.poll(ctx, Some(&session), false);
        });
        assert!(second.copied.is_none());
        assert!(
            !unrelated
                .shapes
                .iter()
                .any(|s| matches!(&s.shape, egui::Shape::Text(_)))
        );

        finish_image(&mut second);
        let output = ctx.test_pass(Default::default(), |ctx| {
            second.copy_path(ctx, "/photo.png".into());
            second.poll(ctx, Some(&session), false);
        });
        assert!(
            output
                .platform_output
                .commands
                .contains(&egui::OutputCommand::CopyText("/photo.png".into()))
        );
        let messages: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some(t.galley.text()),
                _ => None,
            })
            .collect();
        assert_eq!(messages, ["Path copied"]);
        assert!(second.copied.is_none());
    }
}
