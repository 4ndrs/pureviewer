//! Hyprland can advertise tiled edges and maximization even for floating
//! windows. Observe the compositor's actual layout off the UI thread.
use crate::window::Layout;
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
    layout: Arc<Mutex<Layout>>,
    // Dropping this end wakes the listener even if the compositor is idle.
    _stop: Option<UnixStream>,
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
        let Ok((stop, done)) = UnixStream::pair() else {
            return Self::default();
        };
        let state = Self {
            _stop: Some(stop),
            ..Self::default()
        };
        let layout = state.layout.clone();
        let publish = move |next| {
            let previous = std::mem::replace(&mut *layout.lock().unwrap(), next);
            if previous != next {
                // A late snapshot can enable resize tracking on an idle window.
                ctx.request_repaint_of(ViewportId::ROOT);
            }
        };
        let _ = thread::Builder::new().spawn(move || {
            loop {
                let _ = watch(&dir, pid, &done, &publish);
                publish(Layout::Unknown);
                let retry = Timespec {
                    tv_sec: 1,
                    tv_nsec: 0,
                };
                if !matches!(
                    poll(&mut [PollFd::new(&done, PollFlags::IN)], Some(&retry)),
                    Ok(0)
                ) {
                    break;
                }
            }
        });
        state
    }

    pub fn layout(&self) -> Layout {
        *self.layout.lock().unwrap()
    }
}

struct ViewerWindow {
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

fn watch(dir: &Path, pid: u32, done: &UnixStream, publish: &impl Fn(Layout)) -> io::Result<()> {
    // Subscribe before requesting the snapshot so changes in flight are queued.
    let mut events = BufReader::new(connect(&dir.join(".socket2.sock"))?);
    let mut viewer = snapshot(dir, pid)?;
    // Socket2 does not acknowledge subscriptions. Reconcile once even if
    // already mapped, in case a change preceded the compositor's accept.
    let mut retry = Some(Instant::now() + Duration::from_secs(1));
    loop {
        if retry.is_some_and(|deadline| Instant::now() >= deadline) {
            retry = None;
            viewer = snapshot(dir, pid)?;
        }
        publish(
            viewer
                .as_ref()
                .map_or(Layout::Unknown, ViewerWindow::layout),
        );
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
            if !fds[0].revents().is_empty() {
                return Ok(());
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
                    publish(Layout::Unknown);
                }
                viewer = snapshot(dir, pid)?;
            }
            "openwindow" if viewer.is_none() || data.split(',').nth(2) == Some("pureviewer") => {
                viewer = snapshot(dir, pid)?;
            }
            "closewindow" if viewer.is_none() => viewer = snapshot(dir, pid)?,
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

fn snapshot(dir: &Path, pid: u32) -> io::Result<Option<ViewerWindow>> {
    #[derive(serde::Deserialize)]
    struct Client<'a> {
        pid: i64,
        address: &'a str,
        mapped: bool,
        xwayland: bool,
        floating: bool,
        fullscreen: Option<u8>,
    }

    let mut command = connect(&dir.join(".socket.sock"))?;
    command.write_all(b"j/clients")?;
    let mut reply = Vec::new();
    const LIMIT: u64 = 4 * 1024 * 1024;
    command.take(LIMIT).read_to_end(&mut reply)?;
    if reply.len() as u64 == LIMIT {
        return Err(io::ErrorKind::InvalidData.into());
    }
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
        floating: client.floating,
        fullscreen: client.fullscreen,
    }))
}

#[cfg(test)]
mod tests {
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
