//! Process-wide opt-in. Media discovery and all windows use the startup preference.
mod controls;
mod mpv;

use crate::{
    animation::Direction,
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

struct Playback {
    enabled: bool,
    limit_resolution: bool,
    #[cfg(any(target_os = "macos", feature = "video"))]
    libmpv_path: Option<String>,
}

static PLAYBACK: OnceLock<Playback> = OnceLock::new();

pub fn playback_side(texture_limit: usize, limit_resolution: bool) -> usize {
    texture_limit.min(if limit_resolution {
        1280
    } else {
        mpv::MAX_SIDE
    })
}

#[derive(Default)]
struct Timeline {
    timing: [Option<f64>; 2],
    buffered: Option<(f64, f64)>,
    buffer_expires: Option<Instant>,
    show_buffer: bool,
    seek: Option<f64>,
    in_flight: Option<f64>,
    steps: std::collections::VecDeque<Direction>,
    held: Option<Direction>,
    repeat: Option<Direction>,
}

impl Timeline {
    fn duration(&self) -> Option<f64> {
        self.timing[1].filter(|d| d.is_finite() && *d > 0.)
    }

    fn update_buffer(&mut self, end: Option<f64>, settled: bool) {
        // Keep both original timestamps while the requested position moves.
        if self.duration().is_none() {
            self.buffered = None;
            self.buffer_expires = None;
        } else if self.seek.is_none() && self.in_flight.is_none() {
            if let Some(range) = self.timing[0]
                .zip(end)
                .filter(|(a, b)| b.is_finite() && b > a)
            {
                self.buffered = Some(range);
                self.buffer_expires = None;
            } else if settled && self.buffered.is_some() {
                self.buffer_expires = Some(Instant::now() + Duration::from_millis(300));
            } else if self.buffer_expires.is_none() {
                self.buffered = None;
            }
        }
    }

    fn position(&self) -> f64 {
        self.seek
            .or(self.in_flight)
            .or(self.timing[0])
            .unwrap_or_default()
    }

    fn end_hold(&mut self) {
        self.held = None;
        self.repeat = None;
    }

    fn seek_to(&mut self, target: f64) {
        self.steps.clear();
        self.end_hold();
        if self
            .buffer_expires
            .take()
            .is_some_and(|until| until <= Instant::now())
        {
            self.buffered = None;
        }
        let end = self.duration().unwrap_or(f64::INFINITY);
        self.seek = Some(target.min(end - 0.04).max(0.));
    }

    fn step(&mut self, forward: bool) {
        self.seek_to(self.position() + if forward { 5. } else { -5. });
    }

    fn dispatch(&mut self) -> Option<f64> {
        let target = self.seek.take()?;
        self.in_flight = Some(target);
        Some(target)
    }
}

pub fn configure(requested: bool, limit_resolution: bool, libmpv_path: Option<String>) {
    #[cfg(not(any(target_os = "macos", feature = "video")))]
    let _ = libmpv_path;
    assert!(
        PLAYBACK
            .set(Playback {
                enabled: requested && pureviewer::preferences::VIDEO_SUPPORTED,
                limit_resolution,
                #[cfg(any(target_os = "macos", feature = "video"))]
                libmpv_path,
            })
            .is_ok(),
        "video configured twice"
    );
}

pub fn enabled() -> bool {
    PLAYBACK.get().is_some_and(|p| p.enabled)
}

pub fn format(path: &Path) -> Option<&'static str> {
    if !enabled() {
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
    #[cfg(all(not(heic_decoder), feature = "video"))]
    if &header[4..] == b"ftyp" {
        crate::loading::check_video_for_disabled_heic(&file, path)?;
    }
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

fn playback_image(frame: &image::RgbaImage) -> egui::ColorImage {
    let size = [frame.width() as usize, frame.height() as usize];
    // mpv's output already has opaque RGBA pixels. Copy in bulk so per-pixel
    // conversion doesn't delay the worker's next control or seek event.
    let mut image = egui::ColorImage::filled(size, egui::Color32::TRANSPARENT);
    image.as_raw_mut().copy_from_slice(frame);
    image
}

// Do not queue stale frames behind a slow UI. When playback is paused,
// the last frame of a seek may be the last one the worker ever sends.
#[derive(Default)]
struct Updates {
    tracks: Option<mpv::Tracks>,
    selection_failed: bool,
    has_audio: Option<bool>,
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
    worker_started: bool,
    sound: Arc<AtomicBool>,
    pub has_audio: bool,
    pub(super) frame_key: Option<(egui::Key, egui::Key)>,
    paused: Arc<AtomicBool>,
    volume: Arc<AtomicU8>,
    timeline: Arc<Mutex<Timeline>>,
    drag: Option<controls::Target>,
    tracks: controls::TrackList,
    track_menu: Option<controls::TrackMenu>,
    select: Option<mpsc::Sender<mpv::Selection>>,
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
            worker_started: false,
            paused: Default::default(),
            volume: Arc::new(AtomicU8::new(volume)),
            timeline: Default::default(),
            drag: None,
            tracks: Default::default(),
            track_menu: None,
            select: None,
            has_audio: false,
            frame_key: None,
            sound: Arc::new(AtomicBool::new(sound)),
            metadata: Default::default(),
            started: Instant::now(),
        }
    }
    #[cfg(all(test, any(target_os = "macos", feature = "video")))]
    pub fn playback_position(&self) -> f64 {
        self.timeline.lock().unwrap().position()
    }

    #[cfg(all(test, any(target_os = "macos", feature = "video")))]
    pub fn seek_pending(&self) -> bool {
        let state = self.timeline.lock().unwrap();
        state.seek.is_some() || state.in_flight.is_some()
    }

    pub fn worker(&self) -> Weak<AtomicBool> {
        Arc::downgrade(&self.cancel)
    }
    pub fn end_hold(&self) {
        self.timeline.lock().unwrap().end_hold();
    }

    pub fn controls(
        &mut self,
        ctx: &egui::Context,
        loading: bool,
        sound: &mut bool,
        volume: &mut u8,
    ) {
        if ctx.input(|i| {
            !i.focused
                || i.viewport().focused == Some(false)
                || i.events.contains(&egui::Event::WindowFocused(false))
        }) || ctx.text_edit_focused()
            || self.track_menu.is_some()
            || !crate::menu::shortcuts_allowed(ctx)
        {
            self.end_hold();
            return;
        }
        // The overlay only runs once a picture is visible. Consume early
        // controls in order in case polling supplies that picture this frame.
        if loading {
            ctx.input_mut(|input| {
                input.events.retain(|event| {
                    let Some(command) = crate::menu::animation_command(event) else {
                        return true;
                    };
                    if command == crate::animation::Command::Restart {
                        return true;
                    }
                    self.playback_command(command);
                    false
                })
            });
        }
        if self.has_audio && crate::menu::shortcut(ctx, egui::Key::M) {
            self.toggle_sound(sound, volume);
        }
        if let Some(sender) = &self.select {
            // Multiple taps may arrive together after a delayed frame.
            let presses = ctx.input(|i| {
                i.events
                    .iter()
                    .filter(|e| {
                        matches!(e, egui::Event::Key {
                            key: egui::Key::V, pressed: true, repeat: false, modifiers, ..
                        } if modifiers.is_none())
                    })
                    .count()
            });
            if !presses.is_multiple_of(2) && self.tracks.has_subtitles() {
                let _ = sender.send(mpv::Selection::ToggleSubtitles);
            }
        }
    }

    fn playback_command(&self, command: crate::animation::Command) {
        use crate::animation::Command;
        let mut state = self.timeline.lock().unwrap();
        match command {
            Command::Toggle => {
                state.end_hold();
                self.paused.fetch_xor(true, Ordering::Release);
            }
            Command::Step(direction) => {
                self.paused.store(true, Ordering::Release);
                state.held = Some(direction);
                state.repeat = None;
                state.steps.push_back(direction);
            }
            Command::Repeat(direction) if state.held == Some(direction) => {
                state.repeat = Some(direction);
            }
            Command::Release(direction) if state.held == Some(direction) => {
                state.end_hold();
            }
            _ => {}
        }
    }

    fn start(&mut self, ctx: &egui::Context) {
        let updates = self.updates.clone();
        self.worker_started = true;
        let (select, choices) = mpsc::channel();
        self.select = Some(select);
        let wake = Repaint::current(ctx);
        let path = self.path.clone();
        let format = self.format;
        let cancel = self.cancel.clone();
        let sound = self.sound.clone();
        let paused = self.paused.clone();
        let volume = self.volume.clone();
        let timeline = self.timeline.clone();
        let limit = PLAYBACK.get().is_none_or(|p| p.limit_resolution);
        let side = ctx.input(|i| playback_side(i.max_texture_side, limit));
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
                    modified_local: version.and_then(SourceVersion::modified_local),
                    version,
                    ..Default::default()
                };
                updates.lock().unwrap().source = Some(metadata);
                if cancel.load(Ordering::Acquire) {
                    return Ok(());
                }
                let mut player = mpv::Player::new(file, format, false)?;
                let mut first = true;
                let mut has_audio = false;
                let mut audible = false;
                let mut stopped = false;
                let mut level = 100;
                let mut timing = [None; 2];
                let mut buffered_until = None;
                let mut last_seek = None;
                while !cancel.load(Ordering::Acquire) {
                    // A quick tap followed by Space must still show that frame.
                    // can_seek stays false until a dispatched step finishes.
                    let pause = paused.load(Ordering::Acquire)
                        || !timeline.lock().unwrap().steps.is_empty();
                    if !first && pause != stopped && player.can_seek() {
                        player.pause(pause)?;
                        stopped = pause;
                    }
                    let amount = volume.load(Ordering::Acquire);
                    if amount != level {
                        player.set_volume(amount)?;
                        level = amount;
                    }
                    // Both input methods update a single destination. Don't hold
                    // the UI lock across a decoder call.
                    if player.can_seek()
                        && last_seek
                            .is_none_or(|t: Instant| t.elapsed() >= Duration::from_millis(55))
                    {
                        let target = timeline.lock().unwrap().dispatch();
                        if let Some(seconds) = target {
                            last_seek = Some(Instant::now());
                            if player.seek_to(seconds).is_err() {
                                timeline.lock().unwrap().in_flight = None;
                                wake.request();
                                eprintln!("video seek unavailable")
                            }
                        }
                    }
                    // Backward steps can decode an entire group of pictures.
                    // Wait for the previous seek and pause reply, off the UI thread.
                    if stopped && last_seek.is_none() && player.ready_to_step() {
                        let direction = {
                            let mut state = timeline.lock().unwrap();
                            if state.seek.is_none() {
                                state.steps.pop_front().or_else(|| state.repeat.take())
                            } else {
                                None
                            }
                        };
                        if let Some(direction) = direction {
                            player.step_frame(direction)?;
                            last_seek = Some(Instant::now());
                        }
                    }
                    let requested = has_audio && sound.load(Ordering::Acquire);
                    if !first && requested != audible {
                        player.set_sound(requested)?;
                        audible = requested;
                    }
                    for choice in choices.try_iter() {
                        if player.select_track(choice).is_err() {
                            updates.lock().unwrap().selection_failed = true;
                            wake.request();
                        }
                    }
                    let frame = player.frame(side)?;
                    if player.take_track_failure() {
                        updates.lock().unwrap().selection_failed = true;
                        wake.request();
                    }
                    if let Some(tracks) = player.take_tracks() {
                        updates.lock().unwrap().tracks = Some(tracks);
                        wake.request();
                    }
                    if has_audio != (player.has_audio == Some(true)) {
                        has_audio = player.has_audio == Some(true);
                        updates.lock().unwrap().has_audio = Some(has_audio);
                        wake.request();
                    }
                    // A missing restart event must not leave the UI stuck on
                    // a failed request. Count from dispatch, never from input.
                    let settled = last_seek.is_some_and(|sent| player.seek_settled(sent.elapsed()));
                    let clock_changed = timing != player.timing;
                    if clock_changed || buffered_until != player.buffered_until || settled {
                        buffered_until = player.buffered_until;
                        timing = player.timing;
                        let mut state = timeline.lock().unwrap();
                        state.timing = timing;
                        if settled {
                            state.in_flight = None;
                            last_seek = None;
                        }
                        state.update_buffer(buffered_until, settled);
                        // Playing frames repaint already. A paused cache update only
                        // matters while the seek track is on screen.
                        let repaint = settled || (stopped && (clock_changed || state.show_buffer));
                        drop(state);
                        if repaint {
                            wake.request()
                        }
                    }
                    if let Some(frame) = frame {
                        if cancel.load(Ordering::Acquire) {
                            break;
                        }
                        first = false;
                        let pixels = playback_image(&frame);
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
        // The overlay can be skipped entirely. Only a visible timeline
        // opts into paused buffer repaints for the next frame.
        self.timeline.lock().unwrap().show_buffer = false;
        if !self.worker_started {
            if retiring {
                ctx.request_repaint_after(Duration::from_millis(12));
                return;
            }
            self.start(ctx);
        }
        let updates = std::mem::take(&mut *self.updates.lock().unwrap());
        if let Some(tracks) = updates.tracks {
            self.tracks = tracks.into();
        }
        if updates.selection_failed {
            self.notify(ctx, "Cannot switch tracks");
        }
        if let Some(has_audio) = updates.has_audio {
            self.has_audio = has_audio;
        }
        if let Some(metadata) = updates.source {
            self.metadata = metadata;
        }
        if let Some(why) = updates.error {
            self.track_menu = None;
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
    test_process_with_limit(real_library, true)
}

#[cfg(test)]
pub fn test_process_with_limit(real_library: bool, limited: bool) -> bool {
    const CHILD: &str = "PUREVIEWER_TEST_VIDEO_CHILD";
    let thread = std::thread::current();
    let name = thread.name().unwrap();
    if std::env::var(CHILD).as_deref() == Ok(name) {
        configure(true, limited, None);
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
fn video_resolution_respects_the_texture_limit_in_both_modes() {
    assert_eq!(playback_side(8192, true), 1280);
    assert_eq!(playback_side(1024, true), 1024);
    assert_eq!(playback_side(2048, false), 2048);
    assert_eq!(playback_side(8192, false), 4096);
}

#[test]
fn video_stalled_viewer_receives_the_final_paused_frame() {
    use crate::test_ui::TestContext;
    let ctx = egui::Context::default();
    let mut clip = Clip::new("clip.mp4".into(), "mp4", false, 65);
    clip.paused.store(true, Ordering::Release);
    let mut content = Content::Waiting(Duration::ZERO);
    clip.worker_started = true;
    for value in [10, 40, 100] {
        let frame = image::RgbaImage::from_pixel(3, 2, image::Rgba([value, 20, 70, 255]));
        let pixels = playback_image(&frame);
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
    assert_eq!(last.unwrap().to_array(), [100, 20, 70, 255]);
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

#[test]
fn video_holding_seek_keys_repeats_without_toggling_pause_or_sound() {
    use crate::test_ui::TestContext;
    use egui::{Event, Key, Modifiers, RawInput};
    let ctx = egui::Context::default();
    let mut clip = Clip::new("clip.webm".into(), "webm", false, 65);
    clip.has_audio = true;
    clip.timeline.lock().unwrap().timing = [Some(0.), Some(60.)];
    let (mut sound, mut volume) = (false, 65);
    for (key, targets) in [(Key::L, [5., 10., 10.]), (Key::J, [5., 0., 0.])] {
        for (modifiers, target) in [Modifiers::NONE, Modifiers::NONE, Modifiers::SHIFT]
            .into_iter()
            .zip(targets)
        {
            let events = [key, Key::M, Key::Space].map(|key| Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            });
            let _ = ctx.test_ui(
                RawInput {
                    events: events.into(),
                    ..Default::default()
                },
                |_| {
                    clip.controls(&ctx, false, &mut sound, &mut volume);
                    clip.overlay(
                        &ctx,
                        ctx.content_rect(),
                        &mut sound,
                        &mut volume,
                        &Default::default(),
                    );
                },
            );
            assert!(sound && clip.paused.load(Ordering::Acquire));
            assert_eq!(clip.timeline.lock().unwrap().seek, Some(target));
        }
    }
}

#[test]
fn video_frame_keys_pause_on_press_and_repeat_until_space() {
    use crate::test_ui::TestContext;
    use egui::{Event, Key, Modifiers, RawInput};
    for key in [Key::Comma, Key::Period] {
        let ctx = egui::Context::default();
        let mut clip = Clip::new("clip.webm".into(), "webm", true, 65);
        for (key, modifiers, pressed, paused) in [
            (key, Modifiers::COMMAND, true, false),
            (key, Modifiers::NONE, false, false),
            (key, Modifiers::NONE, true, true),
            (key, Modifiers::NONE, true, true),
            (key, Modifiers::NONE, false, true),
            (Key::Space, Modifiers::NONE, true, false),
        ] {
            let _ = ctx.test_ui(
                RawInput {
                    events: vec![Event::Key {
                        key,
                        physical_key: None,
                        pressed,
                        repeat: false,
                        modifiers,
                    }],
                    ..Default::default()
                },
                |_| {
                    clip.controls(&ctx, false, &mut true, &mut 65);
                    clip.overlay(
                        &ctx,
                        ctx.content_rect(),
                        &mut true,
                        &mut 65,
                        &Default::default(),
                    );
                },
            );
            assert_eq!(clip.paused.load(Ordering::Acquire), paused, "{key:?}");
        }
    }
}

#[cfg(any(target_os = "macos", feature = "video"))]
#[test]
#[ignore = "requires libmpv and the frame-step fixtures in docs/manual-testing.md"]
fn video_steps_follow_frame_boundaries() {
    if !test_process(true) {
        return;
    }
    use crate::test_ui::TestContext;
    use egui::{Event, Key, RawInput};
    let dir = PathBuf::from(std::env::var_os("PUREVIEWER_TEST_CLIPS").unwrap());
    let ctx = egui::Context::default();
    let input = |clip: &mut Clip, key: Key, presses: &[bool]| {
        let events = presses.iter().map(|&pressed| Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Default::default(),
        });
        let _ = ctx.test_ui(
            RawInput {
                events: events.collect(),
                ..Default::default()
            },
            |_| {
                clip.controls(&ctx, false, &mut true, &mut 65);
                clip.overlay(
                    &ctx,
                    ctx.content_rect(),
                    &mut true,
                    &mut 65,
                    &Default::default(),
                );
            },
        );
    };
    let press = |clip: &mut Clip, key| input(clip, key, &[true, false]);
    let wait = |clip: &Clip, expected: f64, gray: Option<u8>| {
        let start = Instant::now();
        loop {
            let time = clip.timeline.lock().unwrap().timing[0];
            let mut updates = clip.updates.lock().unwrap();
            assert_eq!(updates.error, None);
            if time.is_some_and(|t| (t - expected).abs() < 0.001)
                && let Some((frame, _)) = updates.frame.take()
                && gray.is_none_or(|value| frame.pixels()[0].r().abs_diff(value) <= 5)
            {
                return;
            }
            drop(updates);
            assert!(
                start.elapsed() < Duration::from_secs(3),
                "{}: expected {expected}, got {time:?}",
                clip.format
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    let start_paused = |clip: &mut Clip| {
        press(clip, Key::Space);
        let _ = ctx.test_ui(Default::default(), |_| clip.start(&ctx));
        let start = Instant::now();
        while clip.updates.lock().unwrap().frame.is_none() {
            assert!(start.elapsed() < Duration::from_secs(3));
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    for format in ["mp4", "webm", "mkv", "mov"] {
        let mut clip = Clip::new(dir.join(format!("steps.{format}")), format, false, 65);
        start_paused(&mut clip);
        clip.timeline.lock().unwrap().seek_to(0.);
        wait(&clip, 0., Some(0));
        press(&mut clip, Key::Comma);
        for (key, time, gray) in [
            (Key::Period, 0.08, 37),
            (Key::Period, 0.28, 130),
            (Key::Period, 0.32, 149),
            (Key::Period, 0.48, 224),
            (Key::Comma, 0.32, 149),
            (Key::Comma, 0.28, 130),
            (Key::Comma, 0.08, 37),
        ] {
            press(&mut clip, key);
            wait(&clip, time, Some(gray));
            if time == 0.48 {
                press(&mut clip, Key::Period);
                wait(&clip, 0., Some(0));
                std::thread::sleep(Duration::from_millis(350));
                assert_eq!(
                    clip.timeline.lock().unwrap().timing[0],
                    Some(0.),
                    "{format}"
                );
                clip.timeline.lock().unwrap().seek_to(0.48);
                wait(&clip, 0.48, Some(224));
            }
        }
        press(&mut clip, Key::Space);
        wait(&clip, 0.32, Some(149));
    }
    let mut clip = Clip::new(dir.join("long.mp4"), "mp4", false, 65);
    start_paused(&mut clip);
    clip.timeline.lock().unwrap().seek_to(9.);
    // A held key can flood the UI before the first slow seek completes.
    input(&mut clip, Key::Comma, &[true; 20]);
    wait(&clip, 8.96, None);
    wait(&clip, 8.92, None);
    input(&mut clip, Key::Comma, &[false]);
    for time in [8.88, 8.84, 8.80] {
        let start = Instant::now();
        press(&mut clip, Key::Comma);
        wait(&clip, time, None);
        eprintln!("backward step to {time}: {:?}", start.elapsed());
    }
    // Resume before the decoder can finish stepping back. The previous
    // picture must appear before playback moves forward again.
    press(&mut clip, Key::Comma);
    press(&mut clip, Key::Space);
    wait(&clip, 8.76, None);
    let resumed = Instant::now();
    while !clip.timeline.lock().unwrap().timing[0].is_some_and(|t| t > 8.8) {
        assert!(resumed.elapsed() < Duration::from_secs(3));
        std::thread::sleep(Duration::from_millis(5));
    }
    press(&mut clip, Key::Comma);
    // Allow the worker to start the backward seek, then leave the clip.
    std::thread::sleep(Duration::from_millis(60));
    let worker = clip.worker();
    drop(clip);
    let start = Instant::now();
    while worker.upgrade().is_some() {
        assert!(start.elapsed() < Duration::from_secs(3));
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn video_frame_step_and_space_follow_input_order() {
    use crate::test_ui::TestContext;
    use egui::{Event, Key, RawInput};
    for (keys, paused) in [
        ([Key::Period, Key::Space], false),
        ([Key::Space, Key::Period], true),
    ] {
        let ctx = egui::Context::default();
        let mut clip = Clip::new("clip.webm".into(), "webm", true, 65);
        let events = keys.map(|key| Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        });
        let _ = ctx.test_ui(
            RawInput {
                events: events.into(),
                ..Default::default()
            },
            |_| {
                clip.controls(&ctx, false, &mut true, &mut 65);
                clip.overlay(
                    &ctx,
                    ctx.content_rect(),
                    &mut true,
                    &mut 65,
                    &Default::default(),
                );
            },
        );
        assert_eq!(clip.paused.load(Ordering::Acquire), paused, "{keys:?}");
        assert_eq!(
            clip.timeline.lock().unwrap().steps,
            [Direction::Forward],
            "{keys:?}"
        );
    }
}

#[test]
fn video_space_pauses_before_the_first_picture_without_toggling_twice() {
    use crate::test_ui::TestContext;
    let ctx = egui::Context::default();
    let mut clip = Clip::new("clip.webm".into(), "webm", true, 65);
    let input = egui::RawInput {
        events: vec![egui::Event::Key {
            key: egui::Key::Space,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        }],
        ..Default::default()
    };
    let _ = ctx.test_ui(input, |_| {
        clip.controls(&ctx, true, &mut true, &mut 65);
        assert!(clip.paused.load(Ordering::Acquire), "loading");
        clip.overlay(
            &ctx,
            ctx.content_rect(),
            &mut true,
            &mut 65,
            &Default::default(),
        );
        assert!(clip.paused.load(Ordering::Acquire), "first picture");
    });
}

#[test]
fn video_focus_loss_cancels_repeats_but_keeps_discrete_steps() {
    use crate::test_ui::TestContext;
    let ctx = egui::Context::default();
    let mut clip = Clip::new("clip.webm".into(), "webm", true, 65);
    let press = egui::Event::Key {
        key: egui::Key::Comma,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Default::default(),
    };
    for focused in [true, false] {
        let _ = ctx.test_ui(
            egui::RawInput {
                focused,
                events: if focused {
                    vec![press.clone(); 8]
                } else {
                    vec![]
                },
                ..Default::default()
            },
            |_| {
                clip.controls(&ctx, false, &mut true, &mut 65);
                clip.overlay(
                    &ctx,
                    ctx.content_rect(),
                    &mut true,
                    &mut 65,
                    &Default::default(),
                );
            },
        );
        let state = clip.timeline.lock().unwrap();
        assert_eq!(state.steps, [Direction::Back]);
        assert_eq!(state.repeat, focused.then_some(Direction::Back));
        assert_eq!(state.held, focused.then_some(Direction::Back));
    }
}

#[test]
fn remapped_video_keys_route_once_and_release_even_after_the_modifier() {
    use crate::test_ui::TestContext;
    use egui::{Event, Key, Modifiers, RawInput};
    use pureviewer::preferences::Store;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("preferences.toml");
    std::fs::write(
        &path,
        "video_playback = true
[shortcuts]
video_play_pause = ['K']
video_seek_forward = ['B']
video_mute = ['U']
video_next_frame = ['Shift+N']
",
    )
    .unwrap();
    let ctx = egui::Context::default();
    let config = crate::ViewerConfig {
        store: Some(Store::new(path)),
        budget: crate::memory::Budget::new(32 << 20),
        prefetch: [0; 2],
        alpha: false,
    };
    let mut viewer = config.viewer(&ctx, egui::ViewportId::ROOT);
    viewer.session = Ok(Some(crate::session::Session::single_file(
        "clip.webm".into(),
    )));
    let mut clip = Clip::new("clip.webm".into(), "webm", false, 65);
    clip.has_audio = true;
    clip.timeline.lock().unwrap().timing = [Some(0.), Some(60.)];
    viewer.loader.clip = Some(clip);
    let mut sound = false;
    let mut volume = 65;
    let mut input = |key, pressed, modifiers| {
        ctx.test_ui(
            RawInput {
                events: vec![Event::Key {
                    key,
                    modifiers,
                    physical_key: None,
                    pressed,
                    repeat: false,
                }],
                ..Default::default()
            },
            |_| {
                viewer.route_shortcuts(&ctx, None);
                let clip = viewer.loader.clip.as_mut().unwrap();
                clip.controls(&ctx, false, &mut sound, &mut volume);
                clip.overlay(
                    &ctx,
                    ctx.content_rect(),
                    &mut sound,
                    &mut volume,
                    &Default::default(),
                );
            },
        );
        let clip = viewer.loader.clip.as_ref().unwrap();
        let state = clip.timeline.lock().unwrap();
        (
            clip.paused.load(Ordering::Acquire),
            sound,
            state.position(),
            state.held.is_some(),
        )
    };
    let plain = Modifiers::NONE;
    for old in [Key::Space, Key::L, Key::M, Key::Period] {
        assert_eq!(input(old, true, plain), (false, false, 0., false));
    }
    for _ in 0..2 {
        assert!(input(Key::K, true, plain).0);
        assert!(input(Key::U, true, plain).1);
    }
    assert_eq!(input(Key::B, true, plain).2, 5.);
    assert_eq!(input(Key::B, true, plain).2, 10.);
    assert!(input(Key::N, true, Modifiers::SHIFT).3);
    assert!(!input(Key::N, false, plain).3);

    let mut query = String::new();
    for _ in 0..2 {
        ctx.test_ui(Default::default(), |ui| {
            ui.text_edit_singleline(&mut query).request_focus();
        });
    }
    assert!(ctx.text_edit_focused());
    assert_eq!(input(Key::B, true, plain).2, 10.);
}
