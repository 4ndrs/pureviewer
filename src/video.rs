//! Process-wide opt-in. Media discovery and all windows use the startup preference.
mod controls;
mod mpv;

use crate::{
    loader::Content,
    loading::{ImageMetadata, LoadError, SourceVersion},
    window::Repaint,
};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock, Weak,
        atomic::{AtomicBool, AtomicU8, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

static ENABLED: OnceLock<bool> = OnceLock::new();
#[derive(Default)]
struct Timeline {
    timing: [Option<f64>; 2],
    seek: Option<f64>,
}

pub fn configure(requested: bool) {
    ENABLED
        .set(requested && pureviewer::preferences::VIDEO_SUPPORTED)
        .expect("video configured twice");
}

pub fn format(path: &Path) -> Option<&'static str> {
    if !ENABLED.get().copied().unwrap_or(false) {
        return None;
    }
    let ext = path.extension()?;
    ["webm", "mkv", "mp4", "mov"]
        .into_iter()
        .find(|f| ext.eq_ignore_ascii_case(f))
}

fn source(path: &Path) -> Result<std::fs::File, &'static str> {
    use std::os::unix::fs::OpenOptionsExt;
    let file = std::fs::File::options()
        .read(true)
        .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
        .open(path)
        .map_err(|_| "Cannot open local clip")?;
    if !file.metadata().is_ok_and(|m| m.is_file()) {
        return Err("Expected a regular file");
    }
    use std::os::unix::fs::FileExt;
    let mut header = [0; 8];
    let valid = file.read_exact_at(&mut header, 0).is_ok()
        && match format(path) {
            Some("webm" | "mkv") => header.starts_with(b"\x1a\x45\xdf\xa3"),
            Some("mov" | "mp4") => matches!(
                &header[4..],
                b"ftyp" | b"wide" | b"moov" | b"mdat" | b"free"
            ),
            _ => false,
        };
    if !valid {
        return Err("Unsupported or corrupt video");
    }
    Ok(file)
}

pub fn poster(
    path: &Path,
    format: &str,
    side: usize,
    cancelled: &AtomicBool,
) -> Result<image::RgbaImage, &'static str> {
    let started = Instant::now();
    if cancelled.load(Ordering::Relaxed) {
        return Err("Cancelled");
    }
    let file = source(path)?;
    let mut player = mpv::Player::new(file, format, true)?;
    while !cancelled.load(Ordering::Relaxed) && started.elapsed().as_secs() < 5 {
        if let Some(image) = player.frame(side)? {
            return Ok(image);
        }
    }
    Err("Poster unavailable")
}

// Do not queue stale frames behind a slow UI. When playback is paused,
// the last frame of a seek may be the last one the worker ever sends.
#[derive(Default)]
struct Updates {
    source: Option<ImageMetadata>,
    frame: Option<(egui::ColorImage, [usize; 2])>,
    error: Option<&'static str>,
}

pub struct Clip {
    pub path: PathBuf,
    pub metadata: ImageMetadata,
    format: &'static str,
    cancel: Arc<AtomicBool>,
    updates: Arc<Mutex<Updates>>,
    commands: Option<mpsc::SyncSender<bool>>,
    sound: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    volume: Arc<AtomicU8>,
    timeline: Arc<Mutex<Timeline>>,
    drag: Option<controls::Target>,
    started: Instant,
    pub menu_version: Option<SourceVersion>,
    launch: Option<mpsc::Receiver<bool>>,
    notice: Option<(f64, &'static str)>,
}
impl Drop for Clip {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}
impl Clip {
    pub fn new(path: PathBuf, format: &'static str, sound: bool, volume: u8) -> Self {
        Self {
            path,
            format,
            menu_version: None,
            launch: None,
            notice: None,
            cancel: Default::default(),
            updates: Default::default(),
            commands: None,
            paused: Default::default(),
            volume: Arc::new(AtomicU8::new(volume)),
            timeline: Default::default(),
            drag: None,
            sound: Arc::new(AtomicBool::new(sound)),
            metadata: Default::default(),
            started: Instant::now(),
        }
    }
    pub fn worker(&self) -> Weak<AtomicBool> {
        Arc::downgrade(&self.cancel)
    }
    pub fn controls(&mut self, ctx: &egui::Context, sound: &mut bool, volume: &mut u8) {
        if ctx.input(|i| {
            !i.focused
                || i.viewport().focused == Some(false)
                || i.events.contains(&egui::Event::WindowFocused(false))
        }) || ctx.text_edit_focused()
        {
            return;
        }
        if crate::menu::shortcut(ctx, egui::Key::Space) {
            self.paused.fetch_xor(true, Ordering::Release);
        }
        if crate::menu::shortcut(ctx, egui::Key::M) {
            self.toggle_sound(sound, volume);
        }
        for (key, forward) in [(egui::Key::J, false), (egui::Key::L, true)] {
            if crate::menu::shortcut(ctx, key)
                && let Some(commands) = &self.commands
            {
                let _ = commands.try_send(forward);
            }
        }
    }

    fn start(&mut self, ctx: &egui::Context) {
        let updates = self.updates.clone();
        let (commands, seeks) = mpsc::sync_channel(2);
        self.commands = Some(commands);
        let wake = Repaint::current(ctx);
        let path = self.path.clone();
        let format = self.format;
        let cancel = self.cancel.clone();
        let sound = self.sound.clone();
        let paused = self.paused.clone();
        let volume = self.volume.clone();
        let timeline = self.timeline.clone();
        let side = ctx.input(|i| i.max_texture_side.min(1280));
        std::thread::spawn(move || {
            let started = Instant::now();
            let play = || -> Result<(), &'static str> {
                let file = source(&path)?;
                let attrs = file.metadata().map_err(|_| "Cannot read clip metadata")?;
                let version = SourceVersion::from_metadata(&attrs);
                let metadata = ImageMetadata {
                    format: Some(format),
                    absolute_path: std::path::absolute(&path).ok(),
                    bytes: Some(attrs.len()),
                    version,
                    ..Default::default()
                };
                updates.lock().unwrap().source = Some(metadata);
                if cancel.load(Ordering::Acquire) {
                    return Ok(());
                }
                let mut player = mpv::Player::new(file, format, false)?;
                let mut first = true;
                let mut audible = false;
                let mut stopped = false;
                let mut level = 100;
                let mut timing = [None; 2];
                let mut last_seek = None;
                while !cancel.load(Ordering::Acquire) {
                    let pause = paused.load(Ordering::Acquire);
                    if !first && pause != stopped {
                        player.pause(pause)?;
                        stopped = pause;
                    }
                    let amount = volume.load(Ordering::Acquire);
                    if amount != level {
                        player.set_volume(amount)?;
                        level = amount;
                    }
                    // Coalesce fast pointer events while retaining the final release.
                    if last_seek.is_none_or(|t: Instant| t.elapsed() >= Duration::from_millis(55)) {
                        let target = timeline.lock().unwrap().seek.take();
                        if let Some(seconds) = target {
                            last_seek = Some(Instant::now());
                            if player.seek_to(seconds).is_err() {
                                eprintln!("video seek unavailable")
                            }
                        }
                    }
                    let requested = sound.load(Ordering::Acquire);
                    if !first && requested != audible {
                        player.set_sound(requested)?;
                        audible = requested;
                    }
                    if let Ok(forward) = seeks.try_recv()
                        && player.seek(forward).is_err()
                    {
                        eprintln!("video seek unavailable");
                    }
                    let frame = player.frame(side)?;
                    if timing != player.timing {
                        timing = player.timing;
                        timeline.lock().unwrap().timing = timing;
                        if stopped {
                            wake.request()
                        }
                    }
                    if let Some(frame) = frame {
                        if cancel.load(Ordering::Acquire) {
                            break;
                        }
                        first = false;
                        let pixels = egui::ColorImage::from_rgba_premultiplied(
                            [frame.width() as usize, frame.height() as usize],
                            &frame,
                        );
                        updates.lock().unwrap().frame = Some((pixels, player.dimensions));
                        wake.request();
                    } else if first && started.elapsed().as_secs() >= 8 {
                        return Err("No video frames");
                    }
                }
                if audible {
                    let _ = player.set_sound(false);
                }
                Ok(())
            };
            if let Err(why) = play()
                && !cancel.load(Ordering::Acquire)
            {
                updates.lock().unwrap().error = Some(why);
                wake.request();
            }
        });
    }

    pub fn poll(&mut self, ctx: &egui::Context, content: &mut Content, retiring: bool) {
        if self.commands.is_none() {
            if retiring {
                ctx.request_repaint_after(Duration::from_millis(12));
                return;
            }
            self.start(ctx);
        }
        let updates = std::mem::take(&mut *self.updates.lock().unwrap());
        if let Some(metadata) = updates.source {
            self.metadata = metadata;
        }
        if let Some(why) = updates.error {
            *content = Content::Error(LoadError::new(&self.path, why));
        } else if let Some((frame, original)) = updates.frame {
            self.metadata.reduced_from =
                (frame.resolution() != original).then(|| original.map(|value| value as u32));
            match content {
                Content::Image(texture) => texture.set(frame, egui::TextureOptions::LINEAR),
                _ => {
                    *content = Content::Image(ctx.load_texture(
                        "video",
                        frame,
                        egui::TextureOptions::LINEAR,
                    ))
                }
            }
        }
        if matches!(content, Content::Loading(_) | Content::Waiting(_)) {
            let elapsed = self.started.elapsed();
            *content = if let Some(delay) = Duration::from_millis(150).checked_sub(elapsed) {
                Content::Waiting(delay)
            } else {
                Content::Loading(elapsed)
            };
        }
    }
}

impl Clip {
    fn notify(&mut self, ctx: &egui::Context, text: &'static str) {
        self.notice = Some((ctx.input(|i| i.time) + 2., text));
        ctx.request_repaint();
    }

    pub fn status(&mut self, ctx: &egui::Context) {
        if let Some(result) = &self.launch
            && let Ok(success) = result.try_recv()
        {
            self.launch = None;
            self.notify(
                ctx,
                if success {
                    "Opened externally"
                } else {
                    "Cannot open externally. Check the file and default app."
                },
            );
        }
        let now = ctx.input(|i| i.time);
        if let Some((until, text)) = self.notice
            && until > now
        {
            crate::placeholder::status(ctx, text);
            ctx.request_repaint_after(Duration::from_secs_f64(until - now));
        }
    }

    pub fn open_external(&mut self, ctx: &egui::Context) {
        let Some(expected) = self.menu_version.take() else {
            return;
        };
        let Some(path) = self.metadata.absolute_path.clone() else {
            return;
        };
        let wake = Repaint::current(ctx);
        let (send, result) = mpsc::channel();
        self.launch = Some(result);
        std::thread::spawn(move || {
            let success = external_request(&path, expected).is_ok_and(|path| launch(&path));
            if send.send(success).is_ok() {
                wake.request()
            }
        });
    }
}

fn external_request(path: &Path, expected: SourceVersion) -> Result<PathBuf, &'static str> {
    if !path.is_absolute() {
        return Err("Expected an absolute local path");
    }
    let file = source(path)?;
    if file
        .metadata()
        .ok()
        .as_ref()
        .and_then(SourceVersion::from_metadata)
        != Some(expected)
    {
        return Err("File changed");
    }
    Ok(path.to_owned())
}

#[cfg(target_os = "macos")]
fn launch(path: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    unsafe extern "C" {
        fn pureviewer_open_external_clip(path: *const std::ffi::c_char) -> bool;
    }
    let Ok(path) = std::ffi::CString::new(path.as_os_str().as_bytes()) else {
        return false;
    };
    // SAFETY: the C string outlives NSWorkspace's conversion to a file URL.
    unsafe { pureviewer_open_external_clip(path.as_ptr()) }
}

#[cfg(target_os = "linux")]
fn launch(path: &Path) -> bool {
    use std::process::{Command, Stdio};
    let mime = match format(path) {
        Some("webm") => "video/webm",
        Some("mkv") => "video/x-matroska",
        Some("mp4") => "video/mp4",
        Some("mov") => "video/quicktime",
        _ => return false,
    };
    if let Ok(result) = Command::new("xdg-mime")
        .args(["query", "default", mime])
        .output()
        && String::from_utf8_lossy(&result.stdout)
            .to_ascii_lowercase()
            .contains("pureviewer")
    {
        return false;
    }
    Command::new("xdg-open")
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

// Exercise the real startup switch and its worker threads in isolation. Never
// change the parent test process's preference or library search path.
#[cfg(test)]
pub fn test_process(real_library: bool) -> bool {
    const CHILD: &str = "PUREVIEWER_TEST_VIDEO_CHILD";
    let thread = std::thread::current();
    let name = thread.name().unwrap();
    if std::env::var(CHILD).as_deref() == Ok(name) {
        configure(true);
        return true;
    }
    let mut command = std::process::Command::new(std::env::current_exe().unwrap());
    command
        .args(["--exact", name, "--include-ignored"])
        .env(CHILD, name);
    if !real_library {
        command.env("PUREVIEWER_LIBMPV", "/no-such-directory/libmpv");
    }
    assert!(command.status().unwrap().success());
    false
}

#[cfg(any(target_os = "macos", feature = "video"))]
#[test]
fn video_external_request_requires_an_unchanged_local_clip() {
    if !test_process(false) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("-a $# 光.webm");
    std::fs::write(&path, b"\x1a\x45\xdf\xa3webm").unwrap();
    let version = SourceVersion::read(&path).unwrap();
    assert_eq!(external_request(&path, version).unwrap(), path);
    let link = dir.path().join("link.webm");
    std::os::unix::fs::symlink(&path, &link).unwrap();
    assert!(external_request(&link, version).is_err());
    std::fs::write(&path, b"#EXTM3U\nhttps://example.invalid/clip").unwrap();
    assert!(external_request(&path, version).is_err());
    assert!(external_request(&path, SourceVersion::read(&path).unwrap()).is_err());
    assert!(external_request(Path::new("https://example.invalid/movie.webm"), version).is_err());
}

#[test]
fn video_stalled_viewer_receives_the_final_paused_frame() {
    use crate::test_ui::TestContext;
    let ctx = egui::Context::default();
    let mut clip = Clip::new("clip.mp4".into(), "mp4", false, 65);
    clip.paused.store(true, Ordering::Release);
    let mut content = Content::Waiting(Duration::ZERO);
    clip.commands = Some(mpsc::sync_channel(2).0);
    for value in [10, 40, 100] {
        let pixels = egui::ColorImage::filled([3, 2], egui::Color32::from_gray(value));
        clip.updates.lock().unwrap().frame = Some((pixels, [3000, 2000]));
    }
    let output = ctx.test_ui(Default::default(), |_| clip.poll(&ctx, &mut content, false));
    let last = output
        .uploads()
        .filter_map(|(_, data)| {
            let egui::ImageData::Color(image) = &data.image;
            (image.resolution() == [3, 2]).then(|| image.pixels()[0])
        })
        .last();
    assert_eq!(last, Some(egui::Color32::from_gray(100)));
    assert_eq!(clip.metadata.reduced_from, Some([3000, 2000]));
}

#[cfg(any(target_os = "macos", feature = "video"))]
#[test]
#[ignore = "requires a compatible libmpv and synthetic PUREVIEWER_TEST_CLIPS"]
fn video_previous_worker_retirement_does_not_spend_the_new_clips_timeout() {
    if !test_process(true) {
        return;
    }
    use crate::test_ui::TestContext;
    let path = PathBuf::from(std::env::var_os("PUREVIEWER_TEST_CLIPS").unwrap()).join("bars.webm");
    let mut clip = Clip::new(path, "webm", false, 65);
    let mut content = Content::Waiting(Duration::ZERO);
    let ctx = egui::Context::default();
    let _ = ctx.test_ui(Default::default(), |_| clip.poll(&ctx, &mut content, true));
    clip.started -= Duration::from_secs(9);
    let start = Instant::now();
    loop {
        let _ = ctx.test_ui(Default::default(), |_| clip.poll(&ctx, &mut content, false));
        if matches!(content, Content::Image(_)) {
            break;
        }
        assert!(
            !matches!(content, Content::Error(_)),
            "healthy clip failed after slow cleanup"
        );
        assert!(start.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(8));
    }
}
