//! Hyprland can advertise tiled edges and maximization even for floating
//! windows. Observe the compositor's actual layout off the UI thread.
use crate::window::{Layout, Pin};
use eframe::egui::{Context, ViewportId};
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::net::{self, AddressFamily, SocketAddrUnix, SocketFlags, SocketType};

#[derive(Default)]
pub struct Tiling {
    state: Arc<Mutex<State>>,
    // A byte wakes the listener for a request. Dropping this end stops it.
    wake: Option<UnixStream>,
}

#[derive(Default)]
struct State {
    layout: Layout,
    pin: Option<Pin>,
    requested: Option<Pin>,
}

struct Observer {
    state: Arc<Mutex<State>>,
    ctx: Context,
}

impl Observer {
    fn publish(&self, layout: Layout, pin: Option<Pin>) {
        let mut state = self.state.lock().unwrap();
        if (state.layout, state.pin) != (layout, pin) {
            state.layout = layout;
            state.pin = pin;
            drop(state);
            self.ctx.request_repaint_of(ViewportId::ROOT);
        }
    }
}

impl Tiling {
    pub fn start(ctx: Context) -> Self {
        let (Some(runtime), Ok(signature)) = (
            std::env::var_os("XDG_RUNTIME_DIR"),
            std::env::var("HYPRLAND_INSTANCE_SIGNATURE"),
        ) else {
            return Self::default();
        };
        let runtime = PathBuf::from(runtime);
        if !runtime.is_absolute() || Path::new(&signature).file_name() != Some(signature.as_ref()) {
            return Self::default();
        }
        Self::observe(
            runtime.join("hypr").join(signature),
            std::process::id(),
            ctx,
        )
    }

    fn observe(dir: PathBuf, pid: u32, ctx: Context) -> Self {
        let Ok((stop, mut done)) = UnixStream::pair() else {
            return Self::default();
        };
        if stop.set_nonblocking(true).is_err() {
            return Self::default();
        }
        let state = Self {
            wake: Some(stop),
            ..Self::default()
        };
        let observer = Observer {
            state: state.state.clone(),
            ctx,
        };
        let _ = thread::Builder::new().spawn(move || {
            loop {
                let _ = watch(&dir, pid, &done, &observer);
                observer.publish(Layout::Unknown, None);
                let retry = Timespec {
                    tv_sec: 1,
                    tv_nsec: 0,
                };
                // A request queued while a snapshot failed belongs to the old
                // connection. Drain its wake byte without stopping the worker.
                observer.state.lock().unwrap().requested = None;
                match poll(&mut [PollFd::new(&done, PollFlags::IN)], Some(&retry)) {
                    Ok(0) => {}
                    Ok(_) if matches!(done.read(&mut [0]), Ok(1)) => {}
                    _ => break,
                }
            }
        });
        state
    }

    pub fn pin(&self) -> Option<Pin> {
        let state = self.state.lock().unwrap();
        state.pin.filter(|_| state.requested.is_none())
    }

    pub fn toggle_pin(&self, pin: Pin) {
        let mut state = self.state.lock().unwrap();
        if state.pin == Some(pin)
            && state.requested.is_none()
            && let Some(mut wake) = self.wake.as_ref()
            && wake.write_all(&[1]).is_ok()
        {
            state.requested = Some(pin);
        }
    }

    pub fn layout(&self) -> Layout {
        self.state.lock().unwrap().layout
    }
}

struct ViewerWindow {
    visible: bool,
    pin: Option<Pin>,
    id: u64,
    floating: bool,
    fullscreen: Option<u8>,
}

impl ViewerWindow {
    fn layout(&self) -> Layout {
        if !self.floating {
            return Layout::Tiled;
        }
        // "fullscreen" is the internal layout mode. "fullscreenClient"
        // describes the independent state reported to the client.
        match self.fullscreen {
            Some(0) => Layout::Floating,
            Some(_) => Layout::MaximizedOrFullscreen,
            None => Layout::Unknown,
        }
    }
}

fn watch(dir: &Path, pid: u32, mut done: &UnixStream, observer: &Observer) -> io::Result<()> {
    // Subscribe before requesting the snapshot so changes in flight are queued.
    let mut events = BufReader::new(connect(&dir.join(".socket2.sock"))?);
    let mut cached_support = None;
    let mut refresh = || -> io::Result<_> {
        let viewer = snapshot(dir, pid)?;
        // Cache only a definite version. Retry a lost reply on the next
        // relevant snapshot, even if the viewer started out tiled.
        if cached_support.is_none()
            && viewer
                .as_ref()
                .is_some_and(|w| w.layout() == Layout::Floating && w.pin.is_some())
        {
            observer.publish(Layout::Floating, None);
            cached_support = supports_pin(dir);
        }
        Ok((viewer, cached_support == Some(true)))
    };
    let (mut viewer, mut supported) = refresh()?;
    // Socket2 does not acknowledge subscriptions. Reconcile once even if
    // already mapped, in case a change preceded the compositor's accept.
    let mut retry = Some(Instant::now() + Duration::from_secs(1));
    loop {
        if retry.is_some_and(|deadline| Instant::now() >= deadline) {
            retry = None;
            (viewer, supported) = refresh()?;
        }
        let layout = viewer
            .as_ref()
            .map_or(Layout::Unknown, ViewerWindow::layout);
        let pin = viewer
            .as_ref()
            .and_then(|v| v.pin)
            .filter(|_| supported && layout == Layout::Floating);
        observer.publish(layout, pin);
        if events.buffer().is_empty() {
            let mut fds = [
                PollFd::new(done, PollFlags::IN),
                PollFd::new(events.get_ref(), PollFlags::IN),
            ];
            let timeout = retry.and_then(|deadline| {
                Timespec::try_from(deadline.saturating_duration_since(Instant::now())).ok()
            });
            if poll(&mut fds, timeout.as_ref())? == 0 {
                continue;
            }
            if fds[1].revents().is_empty() {
                if done.read(&mut [0])? == 0 {
                    return Ok(());
                }
                let requested = {
                    let mut state = observer.state.lock().unwrap();
                    state.pin = None;
                    state.requested.take()
                };
                if let Some(request) = requested.filter(|r| Some(*r) == pin) {
                    viewer = change_pin(dir, pid, request, events.get_ref(), done)?;
                }
                continue;
            }
        }
        let mut line = Vec::new();
        (&mut events).take(2048).read_until(b'\n', &mut line)?;
        if !line.ends_with(b"\n") {
            return Ok(());
        }
        let Ok(event) = std::str::from_utf8(&line) else {
            continue;
        };
        let Some((kind, data)) = event.trim_end().split_once(">>") else {
            continue;
        };
        match kind {
            "pin" | "changefloatingmode"
                if viewer.as_ref().is_some_and(|window| {
                    window.pin.is_some()
                        && data.split_once(',').and_then(|(target, _)| address(target))
                            == Some(window.id)
                }) =>
            {
                observer.publish(layout, None);
                (viewer, supported) = refresh()?;
            }
            "changefloatingmode" => {
                if let Some(window) = &mut viewer
                    && let Some((target, floating @ ("0" | "1"))) = data.split_once(',')
                    && address(target) == Some(window.id)
                {
                    window.floating = floating == "1";
                }
            }
            // This event covers both maximization and fullscreen and has no
            // window ID. Never infer our own mode from its global on/off bit.
            "fullscreen" if viewer.is_some() => {
                if viewer
                    .as_ref()
                    .is_some_and(|window| window.layout() == Layout::Floating)
                {
                    // Stop overriding XDG maximization while we wait for IPC.
                    observer.publish(Layout::Unknown, None);
                }
                (viewer, supported) = refresh()?;
            }
            "openwindow" if viewer.is_none() || data.split(',').nth(2) == Some("pureviewer") => {
                (viewer, supported) = refresh()?;
            }
            "closewindow" if viewer.is_none() => (viewer, supported) = refresh()?,
            "closewindow" if address(data) == viewer.as_ref().map(|w| w.id) => viewer = None,
            _ => {}
        }
    }
}

fn connect(path: &Path) -> io::Result<UnixStream> {
    let fd = net::socket_with(
        AddressFamily::UNIX,
        SocketType::STREAM,
        SocketFlags::CLOEXEC | SocketFlags::NONBLOCK,
        None,
    )?;
    net::connect(&fd, &SocketAddrUnix::new(path)?)?;
    let socket = UnixStream::from(fd);
    socket.set_nonblocking(false)?;
    socket.set_read_timeout(Some(Duration::from_secs(1)))?;
    socket.set_write_timeout(Some(Duration::from_secs(1)))?;
    Ok(socket)
}

fn address(text: &str) -> Option<u64> {
    let hex = text
        .strip_prefix("0x")
        .or_else(|| text.strip_prefix("0X"))
        .unwrap_or(text);
    u64::from_str_radix(hex, 16)
        .ok()
        .filter(|&value| value != 0)
}

fn supports_pin(dir: &Path) -> Option<bool> {
    #[derive(serde::Deserialize)]
    struct Version {
        version: String,
    }
    query(dir, "j/version")
        .ok()
        .and_then(|reply| serde_json::from_slice::<Version>(&reply).ok())
        .map(|v| v.version == "0.57.2")
}

fn change_pin(
    dir: &Path,
    pid: u32,
    request: Pin,
    events: &UnixStream,
    done: &UnixStream,
) -> io::Result<Option<ViewerWindow>> {
    let current = snapshot(dir, pid)?;
    // Pinning can assign the window to the active workspace. Recheck
    // visibility here, since switching workspaces need not change layout.
    if !current
        .as_ref()
        .is_some_and(|w| w.visible && w.layout() == Layout::Floating && w.pin == Some(request))
    {
        return Ok(current);
    }
    // A queued event can invalidate the snapshot or mask a disconnect.
    // Abort and resubscribe before accepting any more requests.
    let mut fds = [
        PollFd::new(events, PollFlags::IN),
        PollFd::new(done, PollFlags::IN),
    ];
    if poll(&mut fds, Some(&Timespec::default()))? != 0 {
        return Err(io::ErrorKind::NotConnected.into());
    }
    let action = if request.checked { "disable" } else { "enable" };
    let command = format!(
        r#"/dispatch hl.dsp.window.pin({{window="stableid:{:x}",action="{action}"}})"#,
        request.stable_id
    );
    if query(dir, &command)? != b"ok" {
        return Err(io::ErrorKind::InvalidData.into());
    }
    // A missing target can return "ok". Only trust the same stable ID.
    let confirmed = snapshot(dir, pid)?;
    let expected = Pin {
        checked: !request.checked,
        ..request
    };
    if confirmed.as_ref().and_then(|w| w.pin) != Some(expected) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(confirmed)
}

fn query(dir: &Path, request: &str) -> io::Result<Vec<u8>> {
    let mut command = connect(&dir.join(".socket.sock"))?;
    command.write_all(request.as_bytes())?;
    let mut reply = Vec::new();
    const LIMIT: u64 = 4 * 1024 * 1024;
    command.take(LIMIT).read_to_end(&mut reply)?;
    if reply.len() as u64 == LIMIT {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(reply)
}

fn snapshot(dir: &Path, pid: u32) -> io::Result<Option<ViewerWindow>> {
    #[derive(serde::Deserialize)]
    struct Client<'a> {
        pid: i64,
        address: &'a str,
        mapped: bool,
        xwayland: bool,
        floating: bool,
        fullscreen: Option<u8>,
        #[serde(rename = "stableId")]
        stable_id: Option<&'a str>,
        pinned: Option<bool>,
        visible: Option<bool>,
    }

    let reply = query(dir, "j/clients")?;
    let clients: Vec<Client> = serde_json::from_slice(&reply)?;
    let mut own = clients
        .iter()
        .filter(|c| c.pid == i64::from(pid) && c.mapped && !c.xwayland);
    let Some(client) = own.next() else {
        return Ok(None);
    };
    if own.next().is_some() {
        return Ok(None);
    }
    Ok(address(client.address).map(|id| ViewerWindow {
        id,
        pin: client.stable_id.and_then(|text| {
            let stable_id = u64::from_str_radix(text, 16).ok()?;
            // Hyprland matches the lowercase hexadecimal string literally.
            if stable_id == 0
                || format!("{stable_id:x}") != text
                || clients.iter().filter(|c| c.stable_id == Some(text)).count() != 1
            {
                return None;
            }
            Some(Pin {
                stable_id,
                checked: client.pinned?,
            })
        }),
        floating: client.floating,
        visible: client.visible == Some(true),
        fullscreen: client.fullscreen,
    }))
}

#[cfg(test)]
mod tests {
    mod pin;
    use super::*;
    use std::{os::unix::net::UnixListener, time::Instant};

    fn wait_for(mut condition: impl FnMut() -> bool) {
        let start = Instant::now();
        while !condition() {
            assert!(start.elapsed() < Duration::from_secs(3), "IPC timeout");
            thread::sleep(Duration::from_millis(5));
        }
    }

    fn accept(listener: &UnixListener) -> UnixStream {
        let timeout = Timespec {
            tv_sec: 3,
            tv_nsec: 0,
        };
        assert_eq!(
            poll(&mut [PollFd::new(listener, PollFlags::IN)], Some(&timeout)).unwrap(),
            1
        );
        listener.accept().unwrap().0
    }

    fn client_query(listener: &UnixListener) -> UnixStream {
        let mut command = accept(listener);
        command
            .set_read_timeout(Some(Duration::from_secs(1)))
            .unwrap();
        let mut request = [0; 9];
        command.read_exact(&mut request).unwrap();
        assert_eq!(&request, b"j/clients");
        command
    }

    fn reply(listener: &UnixListener, clients: &str) {
        client_query(listener)
            .write_all(clients.as_bytes())
            .unwrap();
    }

    const VIEWER: &str =
        r#"{"pid":42,"address":"0x00aB","mapped":true,"xwayland":false,"floating":false}"#;

    #[test]
    fn only_a_unique_mapped_native_viewer_can_be_tiled() {
        let dir = tempfile::tempdir().unwrap();
        let events = UnixListener::bind(dir.path().join(".socket2.sock")).unwrap();
        let commands = UnixListener::bind(dir.path().join(".socket.sock")).unwrap();
        let tiling = Tiling::observe(dir.path().to_owned(), 42, Context::default());
        let _events = accept(&events);
        assert_eq!(tiling.layout(), Layout::Unknown);
        reply(
            &commands,
            &format!(
                r#"[
            {{"pid":41,"address":"0xcd","mapped":true,"xwayland":false,"floating":true}},
            {{"pid":42,"address":"0xad","mapped":false,"xwayland":false,"floating":false}},
            {{"pid":42,"address":"0xae","mapped":true,"xwayland":true,"floating":true}},
            {VIEWER}
        ]"#
            ),
        );
        wait_for(|| tiling.layout() == Layout::Tiled);
    }

    #[test]
    fn tracks_floating_events_queued_during_startup_and_forgets_disconnected_state() {
        let dir = tempfile::tempdir().unwrap();
        let events = UnixListener::bind(dir.path().join(".socket2.sock")).unwrap();
        let commands = UnixListener::bind(dir.path().join(".socket.sock")).unwrap();
        let tiling = Tiling::observe(dir.path().to_owned(), 42, Context::default());
        let mut events = accept(&events);
        events.write_all(b"changefloatingmode>>ab,0\n").unwrap();
        let floating = VIEWER.replace(r#""floating":false"#, r#""floating":true,"fullscreen":0"#);
        reply(&commands, &format!("[{floating}]"));
        wait_for(|| tiling.layout() == Layout::Tiled);
        events.write_all(b"changefloatingmode>>0xAB,1\n").unwrap();
        wait_for(|| tiling.layout() == Layout::Floating);
        events.write_all(b"changefloatingmode>>ab,0\n").unwrap();
        wait_for(|| tiling.layout() == Layout::Tiled);
        drop(events);
        wait_for(|| tiling.layout() == Layout::Unknown);
    }

    #[test]
    fn resolves_mapping_and_ambiguity_again_after_a_disconnect() {
        let dir = tempfile::tempdir().unwrap();
        let events = UnixListener::bind(dir.path().join(".socket2.sock")).unwrap();
        let commands = UnixListener::bind(dir.path().join(".socket.sock")).unwrap();
        let tiling = Tiling::observe(dir.path().to_owned(), 42, Context::default());
        let mut first = accept(&events);
        reply(&commands, "[]");
        first
            .write_all(b"openwindow>>ab,1,pureviewer,title\n")
            .unwrap();
        reply(&commands, &format!("[{VIEWER}]"));
        wait_for(|| tiling.layout() == Layout::Tiled);
        first
            .write_all(b"openwindow>>cd,1,pureviewer,other\n")
            .unwrap();
        reply(
            &commands,
            &format!("[{VIEWER},{}]", VIEWER.replace("00aB", "cd")),
        );
        wait_for(|| tiling.layout() == Layout::Unknown);
        first.write_all(b"closewindow>>cd\n").unwrap();
        reply(&commands, &format!("[{VIEWER}]"));
        wait_for(|| tiling.layout() == Layout::Tiled);
        drop(first);
        let _second = accept(&events);
        assert_eq!(tiling.layout(), Layout::Unknown);
        reply(&commands, &format!("[{VIEWER}]"));
        wait_for(|| tiling.layout() == Layout::Tiled);
    }

    #[test]
    fn corrects_a_missed_floating_change_after_the_initial_snapshot() {
        let dir = tempfile::tempdir().unwrap();
        let events = UnixListener::bind(dir.path().join(".socket2.sock")).unwrap();
        let commands = UnixListener::bind(dir.path().join(".socket.sock")).unwrap();
        let tiling = Tiling::observe(dir.path().to_owned(), 42, Context::default());
        reply(&commands, &format!("[{VIEWER}]"));
        wait_for(|| tiling.layout() == Layout::Tiled);
        // The compositor floated this window before accepting the subscription.
        // Without an internal fullscreen mode, do not override the XDG flag.
        let _events = accept(&events);
        let floating = VIEWER.replace("\"floating\":false", "\"floating\":true");
        reply(&commands, &format!("[{floating}]"));
        wait_for(|| tiling.layout() == Layout::Unknown);
    }

    #[test]
    fn recovers_if_the_first_snapshot_precedes_mapping_and_no_open_event_arrives() {
        let dir = tempfile::tempdir().unwrap();
        let events = UnixListener::bind(dir.path().join(".socket2.sock")).unwrap();
        let commands = UnixListener::bind(dir.path().join(".socket.sock")).unwrap();
        let tiling = Tiling::observe(dir.path().to_owned(), 42, Context::default());
        let mut events = accept(&events);
        reply(&commands, "[]");
        reply(&commands, &format!("[{VIEWER}]"));
        wait_for(|| tiling.layout() == Layout::Tiled);
        events
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        drop(tiling);
        assert_eq!(events.read(&mut [0]).unwrap(), 0);
    }

    #[test]
    fn late_floating_snapshot_wakes_the_viewer_and_fullscreen_events_refresh_its_layout() {
        let dir = tempfile::tempdir().unwrap();
        let events = UnixListener::bind(dir.path().join(".socket2.sock")).unwrap();
        let commands = UnixListener::bind(dir.path().join(".socket.sock")).unwrap();
        let ctx = Context::default();
        let (wake, repaint) = std::sync::mpsc::channel();
        ctx.set_request_repaint_callback(move |request| wake.send(request.viewport_id).unwrap());
        let tiling = Tiling::observe(dir.path().to_owned(), 42, ctx);
        let mut events = accept(&events);
        reply(&commands, "[]");
        events
            .write_all(b"openwindow>>ab,1,pureviewer,title\n")
            .unwrap();
        let floating = VIEWER.replace(
            r#""floating":false"#,
            r#""floating":true,"fullscreen":0,"fullscreenClient":1"#,
        );
        reply(&commands, &format!("[{floating}]"));
        assert_eq!(
            repaint.recv_timeout(Duration::from_secs(2)).unwrap(),
            ViewportId::ROOT
        );
        assert_eq!(tiling.layout(), Layout::Floating);

        // Events do not identify their window. Read our own internal mode.
        for mode in [1, 0, 2, 0] {
            writeln!(events, "fullscreen>>{}", u8::from(mode != 0)).unwrap();
            let client = floating.replace(r#""fullscreen":0"#, &format!(r#""fullscreen":{mode}"#));
            let mut query = client_query(&commands);
            // While IPC is busy, the previous floating state cannot authorize
            // saving a real maximize as a manual resize.
            assert_ne!(tiling.layout(), Layout::Floating);
            write!(query, "[{client}]").unwrap();
            drop(query);
            let expected = if mode == 0 {
                Layout::Floating
            } else {
                Layout::MaximizedOrFullscreen
            };
            wait_for(|| tiling.layout() == expected);
        }
        drop(events);
        wait_for(|| tiling.layout() == Layout::Unknown);
    }
}
