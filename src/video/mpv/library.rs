mod audio;
mod probe;
mod tracks;

use super::{Selection, Tracks};
use crate::animation::Direction;
use audio::{Change, Changes};

use libloading::os::unix::{Library, RTLD_LOCAL, RTLD_NOW};
use std::{
    ffi::{CStr, CString, OsString, c_char, c_int, c_ulong, c_void},
    fs::File,
    os::fd::AsRawFd,
    path::PathBuf,
    ptr,
    sync::OnceLock,
    time::Instant,
};

fn library_candidates(requested: Option<OsString>, saved: Option<&str>) -> Vec<PathBuf> {
    if let Some(path) = requested.or_else(|| saved.map(OsString::from)) {
        return Some(PathBuf::from(path))
            .filter(|path| path.is_absolute())
            .into_iter()
            .collect();
    }
    const DEFAULTS: &[&str] = &[
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        "/opt/homebrew/opt/mpv/lib/libmpv.2.dylib",
        #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
        "/usr/local/opt/mpv/lib/libmpv.2.dylib",
        #[cfg(target_os = "linux")]
        "/usr/lib64/libmpv.so.2",
        #[cfg(target_os = "linux")]
        "/usr/lib/libmpv.so.2",
        #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
        "/usr/lib/x86_64-linux-gnu/libmpv.so.2",
        #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
        "/usr/lib/aarch64-linux-gnu/libmpv.so.2",
    ];
    DEFAULTS.iter().map(PathBuf::from).collect()
}

// The two handles are opaque to the client. Never dereference either in Rust.
type Handle = *mut c_void;
type Str = *const c_char;
#[repr(C)]
struct Event {
    id: c_int,
    error: c_int,
    token: u64,
    data: Handle,
}
#[repr(C)]
struct Property {
    name: Str,
    format: c_int,
    data: Handle,
}
#[repr(C)]
struct Param(c_int, Handle);
// Values from client.h (mpv_format and mpv_event_id) and render.h
// (mpv_render_param_type). Use integers since future ABI additions may yield
// event IDs and property formats unknown to this client.
const STRING: c_int = 1;
const FLAG: c_int = 3;
const INT64: c_int = 4;
const DOUBLE: c_int = 5;
const NONE: c_int = 0;
const SHUTDOWN: c_int = 1;
const COMMAND_REPLY: c_int = 5;
const END_FILE: c_int = 7;
const AUDIO_RECONFIG: c_int = 18;
const PLAYBACK_RESTART: c_int = 21;
const PROPERTY_CHANGE: c_int = 22;
const API_TYPE: c_int = 1;
const BLOCK_FOR_TARGET_TIME: c_int = 12;
const SKIP_RENDERING: c_int = 13;
const SW_SIZE: c_int = 17;
const SW_FORMAT: c_int = 18;
const SW_STRIDE: c_int = 19;
const SW_POINTER: c_int = 20;

const SET_PROPERTY: u64 = 1;
const SEEK_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(8);
const CACHE_TIME: u64 = 6;
const TRACK_LIST: u64 = 7;
const SELECT_TRACK: u64 = 8;
const FIRST_SEEK: u64 = 10; // Our command token, distinct from observed property IDs.
const END: Param = Param(0, ptr::null_mut());
type Result<T> = std::result::Result<T, &'static str>;
const MISSING: &str = "Video unavailable. Check libmpv in Settings → Experimental and restart.";
const INVALID: &str = "Unsupported or corrupt video";
const INCOMPATIBLE: &str =
    "Incompatible libmpv. Choose a libmpv 2 library in Settings → Experimental and restart.";

fn load_library() -> Result<Library> {
    let saved = crate::video::PLAYBACK
        .get()
        .and_then(|p| p.libmpv_path.as_deref());
    let path = library_candidates(std::env::var_os("PUREVIEWER_LIBMPV"), saved)
        .into_iter()
        .find(|p| p.is_file())
        .ok_or(MISSING)?;
    // SAFETY: Only a trusted local installation or an explicit absolute override
    // may supply executable code. Resolve dependencies now so missing symbols
    // fail the load instead of aborting later on the first frame.
    unsafe {
        let library = Library::open(Some(path), RTLD_NOW | RTLD_LOCAL).map_err(|_| MISSING)?;
        let version = library
            .get::<unsafe extern "C" fn() -> c_ulong>(b"mpv_client_api_version")
            .map_err(|_| INCOMPATIBLE)?;
        if version() >> 16 != 2 {
            return Err(INCOMPATIBLE);
        }
        Ok(library)
    }
}

// Signatures and repr(C) layouts follow libmpv 2's client.h and render.h.
// Each symbol and its library share the lifetime of the process-wide API.
macro_rules! bindings {
    ($($name:ident($($arg:ty),*) -> $ret:ty;)*) => {
        struct Api {
            $($name: unsafe extern "C" fn($($arg),*) -> $ret,)*
            _library: Library,
        }

        impl Api {
            fn open() -> Result<Self> {
                let library = load_library()?;
                // SAFETY: load_library checked the major ABI. Require every entry
                // point before creating the first handle and retain its library.
                unsafe {
                    Ok(Self {
                        $($name: *library.get(concat!("mpv_", stringify!($name)).as_bytes())
                            .map_err(|_| INCOMPATIBLE)?,)*
                        _library: library,
                    })
                }
            }
        }
    }
}
bindings! {
    create() -> Handle;
    initialize(Handle) -> c_int;
    get_property_string(Handle, Str) -> *mut c_char;
    free(Handle) -> ();
    terminate_destroy(Handle) -> ();
    set_option_string(Handle, Str, Str) -> c_int;
    observe_property(Handle, u64, Str, c_int) -> c_int;
    unobserve_property(Handle, u64) -> c_int;
    command_async(Handle, u64, *const Str) -> c_int;
    wait_event(Handle, f64) -> *const Event;
    render_context_create(*mut Handle, Handle, *mut Param) -> c_int;
    render_context_update(Handle) -> u64;
    render_context_render(Handle, *mut Param) -> c_int;
    render_context_free(Handle) -> ();
}

static API: OnceLock<Result<Api>> = OnceLock::new();

#[derive(PartialEq)]
enum Seek {
    Idle,
    Submitted,
    Accepted,
    Restarted,
}

pub struct Player {
    changes: Changes,
    tracks: Tracks,
    selecting: Option<Selection>,
    subtitles: tracks::Subtitles,
    pending_tracks: std::collections::VecDeque<Selection>,
    tracks_changed: bool,
    track_failed: bool,
    api: &'static Api,
    handle: Handle,
    render: Handle,
    file: File,
    pub dimensions: [usize; 2],
    redraw: bool,
    paused: bool,
    seek_token: u64,
    seek: Seek,
    step: Option<Direction>,
    pub timing: [Option<f64>; 2],
    cache_end: Option<f64>,
    pub buffered_until: Option<f64>,
    pub has_audio: Option<bool>,
}

impl Drop for Player {
    fn drop(&mut self) {
        self.finish_step();
        // SAFETY: sole owner. The VO must be released before its core and file.
        unsafe {
            if !self.render.is_null() {
                (self.api.render_context_free)(self.render)
            }
            (self.api.terminate_destroy)(self.handle)
        }
    }
}

fn check(rc: c_int) -> Result<()> {
    if rc < 0 { Err(INVALID) } else { Ok(()) }
}

impl Player {
    pub fn new(file: File, format: &str, poster: bool) -> Result<Self> {
        let api = API.get_or_init(Api::open).as_ref().map_err(|e| *e)?;
        // fd:// borrows the descriptor. Hold the File until after terminate_destroy.
        let fd = CString::new(format!("fd://{}", file.as_raw_fd())).unwrap();
        // SAFETY: the core is private, options are copied C strings, the render
        // parameter list is terminated and all output pointers live through the call.
        unsafe {
            let handle = (api.create)();
            if handle.is_null() {
                return Err(MISSING);
            }
            let mut player = Self {
                api,
                handle,
                render: ptr::null_mut(),
                file,
                dimensions: [0; 2],
                redraw: false,
                paused: false,
                seek_token: FIRST_SEEK,
                seek: Seek::Idle,
                step: None,
                timing: [None; 2],
                cache_end: None,
                buffered_until: None,
                has_audio: None,
                changes: Changes::default(),
                tracks: Tracks::default(),
                selecting: None,
                subtitles: tracks::Subtitles::default(),
                pending_tracks: Default::default(),
                tracks_changed: false,
                track_failed: false,
            };
            let matroska = matches!(format, "webm" | "mkv");
            let probe_duration = matroska && !poster;
            for (key, value) in [
                ("config", "no"),
                ("load-scripts", "no"),
                ("load-auto-profiles", "no"),
                ("osc", "no"),
                ("ytdl", "no"),
                ("input-default-bindings", "no"),
                ("input-builtin-bindings", "no"),
                ("input-terminal", "no"),
                ("terminal", "no"),
                ("osd-level", "0"),
                ("resume-playback", "no"),
                ("save-position-on-quit", "no"),
                ("autoload-files", "no"),
                ("sub-auto", "no"),
                ("audio-file-auto", "no"),
                ("access-references", "no"),
                ("ordered-chapters", "no"),
                ("sid", "no"),
                ("demuxer", if probe_duration { "mkv" } else { "lavf" }),
                // Clipped MKV/WebM files can retain the original segment duration.
                // Use the last video timestamp for seeking. Posters need no tail probe.
                if probe_duration {
                    ("demuxer-mkv-probe-video-duration", "yes")
                } else {
                    (
                        "demuxer-lavf-format",
                        if matroska { "matroska" } else { "mov" },
                    )
                },
                ("demuxer-lavf-o", "protocol_whitelist=none"),
                ("cache", if poster { "no" } else { "yes" }),
                ("cache-on-disk", "no"),
                ("cache-pause", "no"),
                ("cache-secs", "12"),
                ("demuxer-max-bytes", if poster { "4MiB" } else { "16MiB" }),
                ("demuxer-max-back-bytes", "4MiB"),
                ("demuxer-readahead-secs", "0"),
                ("vo", "libmpv"),
                ("hwdec", "no"),
                ("vd-lavc-threads", "2"),
                ("mute", "yes"),
                ("audio-display", "no"),
                #[cfg(test)]
                ("ao", "null"),
                ("audio", if poster { "no" } else { "auto" }),
                ("pause", if poster { "yes" } else { "no" }),
                ("loop-file", "inf"),
            ] {
                let name = CString::new(key).unwrap();
                let val = CString::new(value).unwrap();
                if (api.set_option_string)(handle, name.as_ptr(), val.as_ptr()) < 0 {
                    eprintln!("video: unsupported libmpv option {key}");
                    return Err("Incompatible libmpv options");
                }
            }
            if probe_duration && probe::full(&player.file) {
                // Older libmpv builds retain the "yes" setting if "full" fails.
                (api.set_option_string)(
                    handle,
                    c"demuxer-mkv-probe-video-duration".as_ptr(),
                    c"full".as_ptr(),
                );
            }
            // Built-in helpers vary by version and are separate from user scripts.
            for name in [
                c"load-stats-overlay",
                c"load-console",
                c"load-osd-console",
                c"load-select",
                c"load-positioning",
                c"load-commands",
                c"load-context-menu",
            ] {
                (api.set_option_string)(handle, name.as_ptr(), c"no".as_ptr());
            }
            check((api.initialize)(handle)).map_err(|_| "Cannot initialize libmpv")?;
            // Query synchronously only before creating the render context. The
            // string is owned by mpv and released once we finish inspecting it.
            if cfg!(all(target_os = "macos", not(test))) && !poster {
                let drivers = (api.get_property_string)(handle, c"option-info/ao/choices".as_ptr());
                if !drivers.is_null() {
                    player
                        .changes
                        .pin(CStr::from_ptr(drivers).to_bytes(), |name, value| {
                            (api.set_option_string)(handle, name.as_ptr(), value.as_ptr()) >= 0
                        });
                    (api.free)(drivers.cast());
                }
            }
            let mut params = [Param(API_TYPE, c"sw".as_ptr().cast_mut().cast()), END];
            let mut render = ptr::null_mut();
            check((api.render_context_create)(
                &mut render,
                handle,
                params.as_mut_ptr(),
            ))
            .map_err(|_| "Software video rendering unavailable")?;
            player.render = render;
            for (id, key) in [(0, c"dwidth"), (1, c"dheight")] {
                check((api.observe_property)(handle, id, key.as_ptr(), INT64))?;
            }
            if !poster {
                check((api.observe_property)(
                    handle,
                    TRACK_LIST,
                    c"track-list".as_ptr(),
                    tracks::NODE,
                ))?;
                check((api.observe_property)(handle, 4, c"aid".as_ptr(), STRING))?;
                #[cfg(all(target_os = "macos", not(test)))]
                (api.observe_property)(handle, 5, c"current-ao".as_ptr(), STRING);
                for (id, key) in [
                    (2, c"time-pos"),
                    (3, c"duration"),
                    (CACHE_TIME, c"demuxer-cache-time"),
                ] {
                    check((api.observe_property)(handle, id, key.as_ptr(), DOUBLE))?;
                }
            }
            player.command(0, c"loadfile", &fd, c"replace")?;
            Ok(player)
        }
    }

    fn command(&self, token: u64, cmd: &CStr, arg: &CStr, value: &CStr) -> Result<()> {
        let command = [cmd.as_ptr(), arg.as_ptr(), value.as_ptr(), ptr::null()];
        // SAFETY: null-terminated argv is copied before the async call returns.
        check(unsafe { (self.api.command_async)(self.handle, token, command.as_ptr()) })
    }

    pub fn take_tracks(&mut self) -> Option<Tracks> {
        std::mem::take(&mut self.tracks_changed).then(|| self.tracks.clone())
    }

    pub fn take_track_failure(&mut self) -> bool {
        std::mem::take(&mut self.track_failed)
    }

    pub fn select_track(&mut self, choice: Selection) -> Result<()> {
        // Toggle the latest requested state even if mpv has not delivered
        // its track-list update yet. The menu still uses only observed state.
        let choice = match choice {
            Selection::ToggleSubtitles => {
                Selection::Subtitle(self.subtitles.toggle(&self.tracks.subtitles))
            }
            other => other,
        };
        let available = match choice {
            // Never disable audio. Switching between actual tracks preserves
            // the pinned gapless output and its renderer gain.
            Selection::Audio(id) => self.tracks.audio.iter().any(|t| t.id == id),
            Selection::Subtitle(Some(id)) => self.tracks.subtitles.iter().any(|t| t.id == id),
            Selection::Subtitle(None) => !self.tracks.subtitles.is_empty(),
            Selection::ToggleSubtitles => false,
        };
        if !available {
            return Err("Track unavailable");
        }
        // Async commands may execute out of order. Keep one in flight and
        // only the latest request per kind. Only track-list confirms selection.
        self.pending_tracks
            .retain(|pending| std::mem::discriminant(pending) != std::mem::discriminant(&choice));
        self.pending_tracks.push_back(choice);
        self.send_track()?;
        if let Selection::Subtitle(id) = choice {
            self.subtitles.request(id);
        }
        Ok(())
    }

    fn restore_subtitle_state(&mut self) {
        self.subtitles.reject(&self.tracks.subtitles);
        for &choice in &self.pending_tracks {
            if let Selection::Subtitle(id) = choice {
                self.subtitles.request(id);
            }
        }
    }

    fn send_track(&mut self) -> Result<()> {
        if self.selecting.is_none()
            && let Some(choice) = self.pending_tracks.pop_front()
        {
            let (property, value) = match choice {
                Selection::Audio(id) => (c"aid", id.to_string()),
                Selection::Subtitle(Some(id)) => (c"sid", id.to_string()),
                Selection::Subtitle(None) => (c"sid", "no".into()),
                Selection::ToggleSubtitles => unreachable!(),
            };
            if let Err(error) = self.command(
                SELECT_TRACK,
                c"set",
                property,
                &CString::new(value).unwrap(),
            ) {
                if matches!(choice, Selection::Subtitle(_)) {
                    self.restore_subtitle_state();
                }
                return Err(error);
            }
            self.selecting = Some(choice);
        }
        Ok(())
    }

    pub fn pause(&mut self, pause: bool) -> Result<()> {
        self.paused = pause;
        self.changes.request(Change::Pause(pause));
        self.send_change()
    }

    pub fn set_sound(&mut self, sound: bool) -> Result<()> {
        self.changes.request(Change::Sound(sound));
        self.send_change()
    }

    pub fn set_volume(&mut self, amount: u8) -> Result<()> {
        self.changes.request(Change::Volume(amount));
        self.send_change()
    }

    fn send_change(&mut self) -> Result<()> {
        if let Some(change) = self.changes.next_ready() {
            let (property, value) = change.property();
            self.command(
                SET_PROPERTY,
                c"set",
                property,
                &CString::new(value).unwrap(),
            )?;
        }
        Ok(())
    }

    pub fn ready_to_step(&self) -> bool {
        self.changes.paused() && !self.seeking()
    }

    pub fn step_frame(&mut self, direction: Direction) -> Result<()> {
        self.invalidate_seek();
        let name = match direction {
            Direction::Back => c"frame-back-step",
            Direction::Forward => c"frame-step",
        };
        let command = [name.as_ptr(), ptr::null()];
        // SAFETY: libmpv copies the null-terminated command before returning.
        check(unsafe { (self.api.command_async)(self.handle, self.seek_token, command.as_ptr()) })?;
        self.step = Some(direction);
        self.seek = Seek::Submitted;
        Ok(())
    }

    pub fn can_seek(&self) -> bool {
        // libmpv need not execute asynchronous commands in submission order.
        self.step.is_none() && self.seek != Seek::Submitted
    }

    fn finish_step(&mut self) {
        if self.step.take() == Some(Direction::Forward) {
            // SAFETY: the handle lives through shutdown. Unobserving an
            // unused token (rejected command or missed reply) is harmless.
            unsafe { (self.api.unobserve_property)(self.handle, self.seek_token) };
        }
    }

    fn invalidate_seek(&mut self) {
        self.finish_step();
        // Late replies cannot reactivate a superseded or expired seek.
        self.seek_token += 1;
        self.seek = Seek::Idle;
    }

    pub fn seek_settled(&mut self, elapsed: std::time::Duration) -> bool {
        if self.seeking() && elapsed >= SEEK_TIMEOUT {
            // A forward step may have unpaused without reporting completion.
            self.changes.reassert_pause |= self.step == Some(Direction::Forward);
            self.invalidate_seek();
        } else if !self.seeking() {
            self.finish_step();
        }
        !self.seeking()
    }

    pub fn seek_to(&mut self, seconds: f64) -> Result<()> {
        self.invalidate_seek();
        self.command(
            self.seek_token,
            c"seek",
            &CString::new(format!("{seconds:.6}")).unwrap(),
            c"absolute+exact",
        )?;
        self.cache_end = None;
        self.buffered_until = None;
        self.seek = Seek::Submitted;
        Ok(())
    }

    pub fn seeking(&self) -> bool {
        self.seek != Seek::Idle
    }

    pub fn frame(&mut self, side: usize) -> Result<Option<image::RgbaImage>> {
        // SAFETY: mpv_wait_event owns the returned event until the next call.
        // Each property value is borrowed only after checking its format.
        unsafe {
            // client.h permits only nonblocking event polls on a render thread.
            let event = (self.api.wait_event)(self.handle, 0.0)
                .as_ref()
                .ok_or(INVALID)?;
            match event.id {
                SHUTDOWN | END_FILE => return Err(INVALID),
                COMMAND_REPLY if event.token >= FIRST_SEEK => {
                    if event.token == self.seek_token {
                        self.seek = if event.error < 0 {
                            eprintln!("video seek unavailable");
                            Seek::Idle
                        } else {
                            // Forward stepping briefly plays one frame. Observe
                            // after acceptance to catch even a very short pause cycle.
                            if self.step == Some(Direction::Forward) {
                                check((self.api.observe_property)(
                                    self.handle,
                                    self.seek_token,
                                    c"pause".as_ptr(),
                                    FLAG,
                                ))?;
                            }
                            Seek::Accepted
                        };
                    }
                }
                PROPERTY_CHANGE
                    if event.token == self.seek_token && self.step == Some(Direction::Forward) =>
                {
                    let property = event.data.cast::<Property>().as_ref().ok_or(INVALID)?;
                    if property.format == FLAG
                        && !property.data.is_null()
                        && *property.data.cast::<c_int>() != 0
                    {
                        self.seek = Seek::Restarted;
                    }
                }
                PLAYBACK_RESTART
                    if self.seek == Seek::Accepted && self.step != Some(Direction::Forward) =>
                {
                    self.seek = Seek::Restarted
                }
                // The new time-pos can follow the restart event. Drain pending
                // property changes before handing the clock back to the UI.
                NONE if self.seek == Seek::Restarted => {
                    self.seek = Seek::Idle;
                    // Request a fresh initial event even if a cached seek
                    // left the end timestamp unchanged. Both calls are
                    // render-thread safe and don't wait for the demuxer.
                    (self.api.unobserve_property)(self.handle, CACHE_TIME);
                    (self.api.observe_property)(
                        self.handle,
                        CACHE_TIME,
                        c"demuxer-cache-time".as_ptr(),
                        DOUBLE,
                    );
                }
                COMMAND_REPLY if event.token == SELECT_TRACK => {
                    let choice = self.selecting.take();
                    if event.error < 0 && matches!(choice, Some(Selection::Subtitle(_))) {
                        self.restore_subtitle_state();
                    }
                    self.track_failed |= event.error < 0;
                    // Failed submissions have no reply. Each attempt consumes
                    // a pending choice (at most one per kind). Keep playing.
                    while self.send_track().is_err() {
                        self.track_failed = true;
                    }
                }
                COMMAND_REPLY if event.token == SET_PROPERTY => {
                    if event.error >= 0 {
                        self.changes.complete();
                    } else if !self.changes.recover() {
                        return Err("Cannot apply playback controls");
                    }
                }
                COMMAND_REPLY if event.error < 0 => return Err(INVALID),
                AUDIO_RECONFIG => self.changes.reconfigure(),
                PROPERTY_CHANGE if event.token == TRACK_LIST => {
                    let property = event.data.cast::<Property>().as_ref().ok_or(INVALID)?;
                    let (tracks, default_subtitle) = tracks::read(property);
                    if self.tracks != tracks {
                        self.tracks = tracks;
                        self.tracks_changed = true;
                        if let Some(id) = self
                            .subtitles
                            .observe(&self.tracks.subtitles, default_subtitle)
                            && self.select_track(Selection::Subtitle(Some(id))).is_err()
                        {
                            self.track_failed = true;
                        }
                    }
                }
                PROPERTY_CHANGE if event.token < 2 => {
                    let property = event.data.cast::<Property>().as_ref().ok_or(INVALID)?;
                    if property.format == INT64 && !property.data.is_null() {
                        self.dimensions[event.token as usize] =
                            (*property.data.cast::<i64>()).clamp(1, 65536) as usize;
                    }
                }
                PROPERTY_CHANGE if matches!(event.token, 2 | 3 | CACHE_TIME) => {
                    let property = event.data.cast::<Property>().as_ref().ok_or(INVALID)?;
                    let value = (property.format == DOUBLE && !property.data.is_null())
                        .then(|| *property.data.cast::<f64>())
                        .filter(|v| v.is_finite() && *v >= 0.);
                    if event.token == CACHE_TIME {
                        if !self.seeking() {
                            self.cache_end = value;
                        }
                    } else {
                        self.timing[event.token as usize - 2] = value;
                    }
                }
                PROPERTY_CHANGE if matches!(event.token, 4 | 5) => {
                    let property = event.data.cast::<Property>().as_ref().ok_or(INVALID)?;
                    // MPV_FORMAT_STRING carries a char ** valid until the next event.
                    let value = (property.format == STRING && !property.data.is_null())
                        .then(|| *property.data.cast::<Str>())
                        .filter(|s| !s.is_null())
                        .map(|s| CStr::from_ptr(s).to_bytes());
                    if event.token == 5 {
                        self.changes.output(value);
                    } else {
                        self.has_audio = match value {
                            None | Some(b"auto") => None,
                            Some(b"no") => Some(false),
                            Some(_) => Some(true),
                        };
                    }
                }
                _ => {}
            }
            // This estimate can extend beyond the last video timestamp.
            let [position, duration] = self.timing;
            self.buffered_until = self
                .cache_end
                .zip(duration)
                .map(|(end, duration)| end.min(duration))
                .filter(|&end| position.is_some_and(|pos| pos < end));
            self.changes.poll(
                self.has_audio == Some(false),
                !self.dimensions.contains(&0),
                Instant::now(),
            );
            self.send_change()?;
            let frame = (self.api.render_context_update)(self.render) & 1 != 0;
            if !frame && event.id == NONE && (!self.redraw || self.dimensions.contains(&0)) {
                std::thread::sleep(std::time::Duration::from_millis(
                    if self.paused && !self.seeking() {
                        40
                    } else {
                        6
                    },
                ));
                return Ok(None);
            }
            if self.dimensions.contains(&0) {
                if frame {
                    // The VO may need its first flip before it can publish dimensions.
                    // Accept that frame now, redraw it once both properties arrive.
                    let mut skip = 1i32;
                    let mut wait = 0i32;
                    let mut params = [
                        Param(SKIP_RENDERING, ptr::addr_of_mut!(skip).cast()),
                        Param(BLOCK_FOR_TARGET_TIME, ptr::addr_of_mut!(wait).cast()),
                        END,
                    ];
                    check((self.api.render_context_render)(
                        self.render,
                        params.as_mut_ptr(),
                    ))?;
                    self.redraw = true;
                }
                return Ok(None);
            }
            if !frame && !self.redraw {
                return Ok(None);
            }
            self.redraw = false;
        }
        let side = side.clamp(1, super::MAX_SIDE);
        let max = self.dimensions[0].max(self.dimensions[1]);
        let [w, h] = self.dimensions.map(|d| (d * side.min(max) / max).max(1));
        let mut size = [w as c_int, h as c_int];
        let mut stride = w * 4;
        let mut pixels = vec![0u8; stride * h];
        if !pixels.as_ptr().cast::<u32>().is_aligned() {
            return Err("Unaligned video buffer");
        }
        let mut wait = 0i32;
        let mut params = [
            Param(SW_SIZE, size.as_mut_ptr().cast()),
            Param(SW_FORMAT, c"rgb0".as_ptr().cast_mut().cast()),
            Param(SW_STRIDE, ptr::addr_of_mut!(stride).cast()),
            Param(SW_POINTER, pixels.as_mut_ptr().cast()),
            Param(BLOCK_FOR_TARGET_TIME, ptr::addr_of_mut!(wait).cast()),
            END,
        ];
        // SAFETY: data is pixel-aligned, writable for height * stride bytes and
        // the size, format and stride match. The render call retains no buffers.
        unsafe {
            check((self.api.render_context_render)(
                self.render,
                params.as_mut_ptr(),
            ))?;
        }
        for pixel in pixels.as_chunks_mut::<4>().0 {
            pixel[3] = 255;
        }
        Ok(image::RgbaImage::from_raw(w as u32, h as u32, pixels))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn override_is_exclusive_and_never_resolved_from_the_working_directory() {
        for name in ["", "libmpv.so.2", "./libmpv.2.dylib"] {
            assert!(library_candidates(Some(name.into()), None).is_empty());
        }
        let custom = "/custom/lib/libmpv.so.2";
        assert_eq!(
            library_candidates(Some(custom.into()), None),
            [PathBuf::from(custom)]
        );
    }

    #[test]
    fn environment_then_saved_library_each_replace_all_defaults() {
        let saved = "/custom/lib/libmpv.so.2";
        let env = "/different/libmpv.so.2";
        assert_eq!(
            library_candidates(None, Some(saved)),
            [PathBuf::from(saved)]
        );
        assert_eq!(
            library_candidates(Some(env.into()), Some(saved)),
            [PathBuf::from(env)]
        );
        for invalid in ["", "relative.so"] {
            assert!(library_candidates(None, Some(invalid)).is_empty());
            assert!(library_candidates(Some(invalid.into()), Some(saved)).is_empty());
        }
    }

    #[test]
    fn discovery_searches_only_fixed_install_locations() {
        let paths = library_candidates(None, None);
        assert!(!paths.is_empty());
        assert!(paths.iter().all(|path| path.is_absolute()));
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        assert_eq!(
            paths,
            [PathBuf::from("/opt/homebrew/opt/mpv/lib/libmpv.2.dylib")]
        );
        #[cfg(target_os = "linux")]
        assert!(paths.contains(&PathBuf::from("/usr/lib64/libmpv.so.2")));
    }
}

#[test]
fn video_rapid_controls_wait_for_the_last_reply_and_only_send_the_latest_value() {
    let mut changes = Changes::default();
    changes.request(Change::Sound(true));
    assert_eq!(changes.next_ready(), Some(Change::Sound(true)));
    changes.request(Change::Volume(70));
    changes.request(Change::Sound(false));
    changes.request(Change::Volume(30));
    changes.request(Change::Pause(true));
    assert_eq!(changes.next_ready(), None);
    assert_eq!(changes.complete(), Some(Change::Sound(true)));
    assert_eq!(changes.next_ready(), Some(Change::Sound(false)));
    assert_eq!(changes.complete(), Some(Change::Sound(false)));
    assert_eq!(changes.next_ready(), Some(Change::Volume(30)));
    changes.complete();
    assert_eq!(changes.next_ready(), Some(Change::Pause(true)));
    changes.complete();
    assert_eq!(changes.next_ready(), None);
}

#[test]
#[ignore = "requires libmpv and a multilingual MKV at PUREVIEWER_TEST_TRACKS"]
fn video_rejected_track_switch_reports_once_and_keeps_playing() {
    let path = std::env::var_os("PUREVIEWER_TEST_TRACKS")
        .expect("set PUREVIEWER_TEST_TRACKS to the multilingual MKV fixture");
    let mut player = Player::new(File::open(path).unwrap(), "mkv", false).unwrap();
    let start = Instant::now();
    while player.frame(320).unwrap().is_none() {
        assert!(start.elapsed().as_secs() < 5);
    }
    // Send an invalid value directly to exercise a real asynchronous rejection
    // independent of select_track's early validation against known IDs.
    player
        .command(SELECT_TRACK, c"set", c"aid", c"invalid")
        .unwrap();
    assert!(!player.take_track_failure());
    while !player.take_track_failure() {
        assert!(start.elapsed().as_secs() < 5, "no track failure reported");
        player.frame(320).unwrap();
    }
    assert!(!player.take_track_failure());
    while player.frame(320).unwrap().is_none() {
        assert!(start.elapsed().as_secs() < 5);
    }
    assert!(!player.take_track_failure());
}
