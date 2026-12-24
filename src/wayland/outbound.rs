use super::*;
use std::{
    io::Write,
    os::fd::OwnedFd,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use wayland_client::protocol::{
    wl_data_source::{self, WlDataSource},
    wl_pointer::{self, WlPointer},
    wl_seat::{self, Capability},
    wl_surface::WlSurface,
};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

mod pairing;

struct DragOffer {
    payload: String,
    dragging: Arc<AtomicBool>,
}

pub struct Outbound {
    dragging: Arc<AtomicBool>,
    manager: WlDataDeviceManager,
    device: WlDataDevice,
    transfers: QueueHandle<State>,
    queue: EventQueue<Pointer>,
    pointer: Pointer,
    window: Option<usize>,
}

#[derive(Default)]
pub(super) struct Pointer {
    device: Option<WlPointer>,
    focus: Option<WlSurface>,
    pos: egui::Pos2,
    press: Option<(u32, egui::Pos2)>,
    presses: pairing::Presses,
}

#[test]
fn sends_one_original_file_for_each_request_and_tolerates_closed_receivers() {
    assert!(uri_list(Path::new("/tmp/symlink/../other.gif")).is_none());
    let path = Path::new("/tmp/雪 #50%.gif");
    let payload = uri_list(path).unwrap();
    assert!(payload.ends_with("\r\n"));
    assert_eq!(local_paths(payload.as_bytes()), Some(vec![path.to_owned()]));
    for _ in 0..2 {
        let (mut reader, writer) = UnixStream::pair().unwrap();
        send(writer.into(), &payload).unwrap();
        let mut bytes = String::new();
        reader.read_to_string(&mut bytes).unwrap();
        assert_eq!(bytes, payload);
    }
    let (reader, writer) = UnixStream::pair().unwrap();
    drop(reader);
    assert!(send(writer.into(), &payload).is_err());
}

// Keep the pointer on its own queue. winit reads the shared socket and
// we dispatch pending events on the UI thread, without a round trip or
// relying on the transfer worker to wake before a redraw.
impl Outbound {
    pub(super) fn bind(
        connection: &Connection,
        globals: &wayland_client::globals::GlobalList,
        manager: WlDataDeviceManager,
        device: WlDataDevice,
        transfers: QueueHandle<State>,
    ) -> Option<Self> {
        let queue = connection.new_event_queue();
        let _: WlSeat = globals.bind(&queue.handle(), 3..=5, ()).ok()?;
        Some(Self {
            dragging: Arc::default(),
            manager,
            device,
            transfers,
            queue,
            pointer: Default::default(),
            window: None,
        })
    }

    pub fn update(&mut self, frame: &eframe::Frame, ctx: &egui::Context) {
        self.window = match frame.window_handle().map(|h| h.as_raw()) {
            Ok(RawWindowHandle::Wayland(raw)) => Some(raw.surface.as_ptr() as usize),
            _ => None,
        };
        // A new physical press or release also ends an ignored request
        // if the compositor never started a drag or sent a cancellation.
        if self.active()
            && ctx.input(|i| {
                i.events.iter().any(|e| {
                    matches!(
                        e,
                        egui::Event::PointerButton {
                            button: egui::PointerButton::Primary,
                            ..
                        }
                    )
                })
            })
        {
            self.dragging.store(false, Ordering::Relaxed);
        }
        // The observer can run ahead of winit. Reject a release/repress at
        // the same coordinates if the two queues disagree on the batch.
        if self.queue.dispatch_pending(&mut self.pointer).is_err()
            || !ctx.input(|i| self.pointer.presses.paired(&i.events))
        {
            self.pointer.press = None;
        }
    }

    pub fn press(&self, pos: egui::Pos2) -> Option<u64> {
        let (serial, origin) = self.pointer.press?;
        (origin.distance(pos) <= 1.).then_some(serial.into())
    }

    pub fn active(&self) -> bool {
        self.dragging.load(Ordering::Relaxed)
    }

    pub fn start(&mut self, token: u64, path: &Path) -> bool {
        if self.queue.dispatch_pending(&mut self.pointer).is_err() {
            return false;
        }
        let Some((serial, _)) = self.pointer.press else {
            return false;
        };
        let Some(surface) = self.pointer.focus.as_ref() else {
            return false;
        };
        if u64::from(serial) != token || Some(surface.id().as_ptr() as usize) != self.window {
            return false;
        }
        let Some(payload) = uri_list(path) else {
            return false;
        };
        self.pointer.press = None;
        self.dragging = Arc::new(AtomicBool::new(true));
        let offer = DragOffer {
            payload,
            dragging: self.dragging.clone(),
        };
        let source = self.manager.create_data_source(&self.transfers, offer);
        source.offer(MIME.to_owned());
        source.offer(marker());
        source.set_actions(DndAction::Copy);
        self.device.start_drag(Some(&source), surface, None, serial);
        true
    }
}

impl Dispatch<WlSeat, ()> for Pointer {
    fn event(
        state: &mut Self,
        seat: &WlSeat,
        event: wl_seat::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(caps),
        } = event
        {
            if caps.contains(Capability::Pointer) {
                state.device.get_or_insert_with(|| seat.get_pointer(qh, ()));
            } else if let Some(device) = state.device.take() {
                device.release();
                *state = Self::default();
            }
        }
    }
}

impl Dispatch<WlPointer, ()> for Pointer {
    fn event(
        state: &mut Self,
        device: &WlPointer,
        event: wl_pointer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if state.device.as_ref() != Some(device) {
            return;
        }
        use wl_pointer::Event;
        match event {
            Event::Enter {
                surface,
                surface_x,
                surface_y,
                ..
            } => {
                state.focus = Some(surface);
                state.pos = egui::pos2(surface_x as f32, surface_y as f32);
                state.press = None;
            }
            Event::Motion {
                surface_x,
                surface_y,
                ..
            } => state.pos = egui::pos2(surface_x as f32, surface_y as f32),
            Event::Button {
                button: 0x110,
                state: button_state,
                serial,
                ..
            } => {
                let down = button_state == WEnum::Value(wl_pointer::ButtonState::Pressed);
                if down {
                    state.presses.observe();
                }
                state.press = down.then_some((serial, state.pos));
            }
            Event::Leave { .. } => {
                state.focus = None;
                state.press = None;
            }
            _ => {}
        }
    }
}

pub(super) fn marker() -> String {
    format!("application/x-pureviewer-drag-{}", std::process::id())
}

fn uri_list(path: &Path) -> Option<String> {
    let url = url::Url::from_file_path(path).ok()?;
    // Avoid offering a different file if URL normalization changes the path.
    let decoded = url::Url::parse(url.as_str()).ok()?.to_file_path().ok()?;
    (decoded == path).then(|| format!("{url}\r\n"))
}

fn send(fd: OwnedFd, payload: &str) -> std::io::Result<()> {
    // A receiver may close the pipe or never read. Keep dispatch responsive.
    rustix::io::ioctl_fionbio(&fd, true)?;
    std::fs::File::from(fd).write_all(payload.as_bytes())
}

impl Dispatch<WlDataSource, DragOffer> for State {
    fn event(
        _: &mut Self,
        source: &WlDataSource,
        event: wl_data_source::Event,
        offer: &DragOffer,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use wl_data_source::Event;
        match event {
            Event::Send { mime_type, fd } if mime_type == MIME => {
                let _ = send(fd, &offer.payload);
            }
            // DropPerformed can precede one or more requests for the URI.
            Event::DndDropPerformed => offer.dragging.store(false, Ordering::Relaxed),
            Event::Cancelled | Event::DndFinished => {
                offer.dragging.store(false, Ordering::Relaxed);
                source.destroy();
            }
            _ => {}
        }
    }
}
