//! Register before eframe's clipboard. Hyprland routes drag events to the
//! first data device on the connection, even if it only handles selections.
use std::{
    io::Read,
    os::{fd::AsFd, unix::net::UnixStream},
    path::PathBuf,
    sync::{Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};

use calloop::{EventLoop, channel};
use calloop_wayland_source::WaylandSource;
use eframe::egui;
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum,
    backend::Backend,
    delegate_noop, event_created_child,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{
        wl_data_device::{self, WlDataDevice},
        wl_data_device_manager::{DndAction, WlDataDeviceManager},
        wl_data_offer::{self, WlDataOffer},
        wl_output, wl_registry,
        wl_seat::WlSeat,
    },
};
use winit::{
    event_loop::OwnedDisplayHandle,
    raw_window_handle::{HasDisplayHandle, RawDisplayHandle},
};

mod input;
mod outbound;
mod selection;
pub use outbound::Outbound;
pub use selection::Selection;

const MIME: &str = "text/uri-list";

pub struct Receiver {
    clipboard: selection::Clipboard,
    pub outbound: Option<Outbound>,
    queue: EventQueue<State>,
    connection: Connection,
    display: OwnedDisplayHandle,
}

pub fn setup(display: OwnedDisplayHandle) -> Option<(Option<Output>, Option<Receiver>)> {
    let RawDisplayHandle::Wayland(raw) = display.display_handle().ok()?.as_raw() else {
        return None;
    };
    // SAFETY: the owned winit display outlives the queue and worker.
    let backend = unsafe { Backend::from_foreign_display(raw.display.as_ptr().cast()) };
    let connection = Connection::from_backend(backend);
    let (globals, queue) = registry_queue_init::<State>(&connection).ok()?;
    let output = Output::first(&connection, &globals);
    let drops = listen(display, connection, queue, &globals);
    Some((output, drops))
}

fn listen(
    display: OwnedDisplayHandle,
    connection: Connection,
    queue: EventQueue<State>,
    globals: &wayland_client::globals::GlobalList,
) -> Option<Receiver> {
    let qh = queue.handle();
    let manager: WlDataDeviceManager = globals.bind(&qh, 1..=3, ()).ok()?;
    let seat: WlSeat = globals.bind(&qh, 1..=3, ()).ok()?;
    // Share the first data device across drops, selection and outbound drags.
    let device = manager.get_data_device(&seat, &qh, ());
    let outbound = if manager.version() >= 3 {
        Outbound::bind(
            &connection,
            globals,
            manager.clone(),
            device.clone(),
            qh.clone(),
        )
    } else {
        None
    };
    connection.flush().ok()?;
    Some(Receiver {
        clipboard: selection::Clipboard::new(manager, device, qh, connection.clone()),
        outbound,
        display,
        connection,
        queue,
    })
}

pub struct Listener {
    clipboard: selection::Clipboard,
    paths: mpsc::Receiver<Vec<PathBuf>>,
    stop: channel::Sender<()>,
    worker: Option<thread::JoinHandle<()>>,
    _display: OwnedDisplayHandle,
}

impl Receiver {
    pub fn attach(self, ctx: egui::Context) -> Listener {
        let (send, paths) = mpsc::channel();
        let (stop, shutdown) = channel::channel();
        let clipboard = self.clipboard.clone();
        let worker = thread::spawn(move || {
            let mut state = State {
                send,
                ctx,
                drag: None,
                input: selection::Input::default(),
                clipboard,
            };
            if let Err(error) = state.run(self.connection, self.queue, shutdown) {
                eprintln!("Wayland drop handling stopped: {error}");
            }
        });
        Listener {
            clipboard: self.clipboard,
            paths,
            stop,
            worker: Some(worker),
            _display: self.display,
        }
    }
}

impl Listener {
    pub fn forward(&self, input: &mut egui::RawInput) {
        if let Some(paths) = self.paths.try_iter().last() {
            input
                .dropped_files
                .extend(paths.into_iter().map(crate::session::dropped));
        }
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        let _ = self.stop.send(());
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

struct State {
    input: selection::Input,
    clipboard: selection::Clipboard,
    send: mpsc::Sender<Vec<PathBuf>>,
    ctx: egui::Context,
    drag: Option<WlDataOffer>,
}

impl State {
    fn run(
        &mut self,
        connection: Connection,
        queue: EventQueue<Self>,
        shutdown: channel::Channel<()>,
    ) -> calloop::Result<()> {
        let mut events = EventLoop::try_new()?;
        let signal = events.get_signal();
        events
            .handle()
            .insert_source(shutdown, move |_, _, _| signal.stop())?;
        WaylandSource::new(connection, queue).insert(events.handle())?;
        events.run(None, self, |_| {})
    }
}

delegate_noop!(State: WlDataDeviceManager);
impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

#[derive(Clone, Copy, Default)]
struct Offer {
    files: bool,
    own: bool,
    supports_copy: Option<bool>,
    action: Option<WEnum<DndAction>>,
}

impl Offer {
    fn accepts_files(&self) -> bool {
        self.files && !self.own && self.supports_copy != Some(false)
    }
}

impl Dispatch<WlDataOffer, Mutex<Offer>> for State {
    fn event(
        _: &mut Self,
        _: &WlDataOffer,
        event: wl_data_offer::Event,
        data: &Mutex<Offer>,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let mut offer = data.lock().unwrap();
        match event {
            wl_data_offer::Event::Offer { mime_type } => {
                offer.files |= mime_type == MIME;
                offer.own |= mime_type == outbound::marker();
            }
            wl_data_offer::Event::SourceActions { source_actions } => {
                offer.supports_copy = Some(
                    matches!(source_actions, WEnum::Value(actions) if actions.contains(DndAction::Copy)),
                )
            }
            wl_data_offer::Event::Action { dnd_action } => offer.action = Some(dnd_action),
            _ => {}
        }
    }
}

impl Dispatch<WlDataDevice, ()> for State {
    event_created_child!(State, WlDataDevice, [
        wl_data_device::EVT_DATA_OFFER_OPCODE => (WlDataOffer, Mutex::<Offer>::default())
    ]);

    fn event(
        state: &mut Self,
        _: &WlDataDevice,
        event: wl_data_device::Event,
        _: &(),
        conn: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use wl_data_device::Event;
        match event {
            Event::Selection { id } => {
                state.clipboard.changed();
                if let Some(offer) = id {
                    offer.destroy();
                }
            }
            Event::Enter {
                id: Some(offer),
                serial,
                ..
            } => {
                let mut data = offer.data::<Mutex<Offer>>().unwrap().lock().unwrap();
                if data.accepts_files() {
                    offer.accept(serial, Some(MIME.into()));
                    if offer.version() >= 3 {
                        // Hyprland can send its initial Move before Enter and never
                        // send another action. Only trust actions after negotiation.
                        data.action = None;
                        offer.set_actions(DndAction::Copy, DndAction::Copy);
                    }
                } else {
                    // The drag begins over our own window. Destroying a rejected
                    // offer before Leave or Drop can cancel the source on Sway.
                    offer.accept(serial, None);
                }
                drop(data);
                state.drag = Some(offer);
            }
            Event::Leave => {
                if let Some(offer) = state.drag.take() {
                    offer.destroy();
                }
            }
            Event::Drop => {
                let Some(offer) = state.drag.take() else {
                    return;
                };
                let data = *offer.data::<Mutex<Offer>>().unwrap().lock().unwrap();
                let confirmed = data.action == Some(WEnum::Value(DndAction::Copy));
                if data.accepts_files()
                    && (confirmed || data.action.is_none())
                    && let Some(paths) = receive(conn, &offer)
                {
                    // Never acknowledge an unconfirmed action as a successful move.
                    if confirmed {
                        offer.finish();
                    }
                    let _ = state.send.send(paths);
                    state.ctx.request_repaint();
                }
                offer.destroy();
            }
            _ => {}
        }
    }
}

fn receive(conn: &Connection, offer: &WlDataOffer) -> Option<Vec<PathBuf>> {
    let (mut reader, writer) = UnixStream::pair().ok()?;
    offer.receive(MIME.into(), writer.as_fd());
    drop(writer);
    conn.flush().ok()?;
    // Bound a stalled or oversized transfer on the dedicated drop thread.
    let deadline = Instant::now() + Duration::from_secs(2);
    let mut bytes = Vec::new();
    let mut buf = [0; 4096];
    loop {
        reader
            .set_read_timeout(Some(deadline.checked_duration_since(Instant::now())?))
            .ok()?;
        let n = reader.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        bytes.extend_from_slice(&buf[..n]);
        if bytes.len() > 65536 {
            return None;
        }
    }
    local_paths(&bytes)
}

fn local_paths(bytes: &[u8]) -> Option<Vec<PathBuf>> {
    let paths = std::str::from_utf8(bytes)
        .ok()?
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|uri| {
            if !uri.get(..6)?.eq_ignore_ascii_case("file:/") {
                return None;
            }
            let url = url::Url::parse(uri).ok()?;
            if url.query().is_some() || url.fragment().is_some() {
                return None;
            }
            url.to_file_path().ok()
        })
        .collect::<Option<Vec<_>>>()?;
    (!paths.is_empty()).then_some(paths)
}

#[test]
fn wayland_drop_keeps_local_paths_in_offer_order() {
    assert_eq!(
        local_paths(b"# comment\r\nfile:///tmp/one%20image.png\r\nfile:///tmp/album\r\nfile:///tmp/one%20image.png\r\n"),
        Some(vec![
            "/tmp/one image.png".into(),
            "/tmp/album".into(),
            "/tmp/one image.png".into(),
        ])
    );
    for list in [
        "",
        "# comment only\r\n",
        "file:///tmp/a.png\ninvalid",
        "file://remote/tmp/a.png",
        "https://localhost/tmp/a.png",
        "file:relative.png",
    ] {
        assert_eq!(local_paths(list.as_bytes()), None, "{list}");
    }
}

// Before the first surface enters a monitor, Wayland only advertises outputs.
// Use the first one for the initial hint. The mapped window can refine it.
#[derive(Default)]
pub struct Output {
    pub display: [f32; 2],
    pub scale: f32,
    pub rotated: bool,
}

impl Output {
    fn first(
        connection: &Connection,
        globals: &wayland_client::globals::GlobalList,
    ) -> Option<Self> {
        let mut queue = connection.new_event_queue();
        let proxy: wl_output::WlOutput = globals.bind(&queue.handle(), 3..=4, ()).ok()?;
        let mut output = Self {
            scale: 1.,
            ..Default::default()
        };
        let result = queue.roundtrip(&mut output);
        proxy.release();
        result.ok()?;
        if output.rotated {
            output.display.swap(0, 1);
        }
        output.display = output.display.map(|side| side / output.scale);
        output
            .display
            .iter()
            .all(|side| *side > 0.)
            .then_some(output)
    }
}

impl Dispatch<wl_output::WlOutput, ()> for Output {
    fn event(
        state: &mut Self,
        _: &wl_output::WlOutput,
        event: wl_output::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use wl_output::{Event, Mode, Transform};
        match event {
            Event::Mode {
                flags: WEnum::Value(flags),
                width,
                height,
                ..
            } if flags.contains(Mode::Current) => {
                state.display = [width as f32, height as f32];
            }
            Event::Scale { factor } => state.scale = factor.max(1) as f32,
            Event::Geometry {
                transform: WEnum::Value(transform),
                ..
            } => {
                state.rotated = matches!(
                    transform,
                    Transform::_90 | Transform::_270 | Transform::Flipped90 | Transform::Flipped270
                );
            }
            _ => {}
        }
    }
}
