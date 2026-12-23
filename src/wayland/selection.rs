//! Share the drop listener's seat and regular data device. No data-control
//! extension, X11 fallback or separate connection is needed.
use super::{Listener, State};
use crate::clipboard::Png;
use std::{
    os::fd::OwnedFd,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};
use wayland_client::{
    Connection, Dispatch, QueueHandle, WEnum,
    protocol::{
        wl_data_device::WlDataDevice,
        wl_data_device_manager::WlDataDeviceManager,
        wl_data_source::{self, WlDataSource},
        wl_keyboard::{self, WlKeyboard},
        wl_pointer::{self, WlPointer},
        wl_seat::{self, WlSeat},
    },
};

const PNG: &str = "image/png";

#[derive(Default)]
struct Activation {
    // Compositors can silently ignore stale serials without ever sending
    // cancelled. Only our latest submitted source retains clipboard bytes.
    active: Option<(WlDataSource, Arc<Png>)>,
    serial: Option<u32>,
    generation: u64,
}

#[derive(Clone)]
pub(super) struct Clipboard {
    manager: WlDataDeviceManager,
    device: WlDataDevice,
    queue: QueueHandle<State>,
    connection: Connection,
    activation: Arc<Mutex<Activation>>,
}

impl Clipboard {
    pub(super) fn new(
        manager: WlDataDeviceManager,
        device: WlDataDevice,
        queue: QueueHandle<State>,
        connection: Connection,
    ) -> Self {
        Self {
            manager,
            device,
            queue,
            connection,
            activation: Default::default(),
        }
    }

    pub(super) fn changed(&self) {
        self.activation.lock().unwrap().generation += 1;
    }
}

pub struct Selection {
    clipboard: Clipboard,
    generation: u64,
    serial: u32,
}

impl Listener {
    pub fn selection(&self) -> Option<Selection> {
        if self.worker.as_ref()?.is_finished() {
            return None;
        }
        let current = self.clipboard.activation.lock().unwrap();
        Some(Selection {
            clipboard: self.clipboard.clone(),
            generation: current.generation,
            serial: current.serial?,
        })
    }
}

impl Selection {
    pub fn publish(&self, png: Png) -> bool {
        let c = &self.clipboard;
        let mut current = c.activation.lock().unwrap();
        if self.generation != current.generation {
            return false;
        }
        let source = c.manager.create_data_source(&c.queue, ());
        source.offer(PNG.into());
        c.device.set_selection(Some(&source), self.serial);
        if c.connection.flush().is_err() {
            source.destroy();
            return false;
        }
        if let Some((previous, _)) = current.active.replace((source, Arc::new(png))) {
            previous.destroy();
        }
        true
    }
}

#[derive(Default)]
pub(super) struct Input {
    pointer: Option<WlPointer>,
    keyboard: Option<WlKeyboard>,
}

impl Dispatch<WlSeat, ()> for State {
    fn event(
        state: &mut Self,
        seat: &WlSeat,
        event: wl_seat::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(capabilities),
        } = event
        {
            if capabilities.contains(wl_seat::Capability::Pointer) && state.input.pointer.is_none()
            {
                state.input.pointer = Some(seat.get_pointer(qh, ()));
            }
            if capabilities.contains(wl_seat::Capability::Keyboard)
                && state.input.keyboard.is_none()
            {
                state.input.keyboard = Some(seat.get_keyboard(qh, ()));
            }
        }
    }
}

impl Dispatch<WlPointer, ()> for State {
    fn event(
        state: &mut Self,
        _: &WlPointer,
        event: wl_pointer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_pointer::Event::Button { serial, .. } = event {
            state.clipboard.activation.lock().unwrap().serial = Some(serial);
        }
    }
}

impl Dispatch<WlKeyboard, ()> for State {
    fn event(
        state: &mut Self,
        _: &WlKeyboard,
        event: wl_keyboard::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let mut current = state.clipboard.activation.lock().unwrap();
        match event {
            wl_keyboard::Event::Key { serial, .. } => current.serial = Some(serial),
            wl_keyboard::Event::Leave { .. } => {
                current.serial = None;
                current.generation += 1;
            }
            _ => {}
        }
    }
}

impl Dispatch<WlDataSource, ()> for State {
    fn event(
        state: &mut Self,
        source: &WlDataSource,
        event: wl_data_source::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let mut current = state.clipboard.activation.lock().unwrap();
        let Some((active, png)) = &current.active else {
            return;
        };
        if active != source {
            return;
        }
        match event {
            wl_data_source::Event::Cancelled => {
                current.active = None;
                source.destroy();
            }
            wl_data_source::Event::Send { mime_type, fd } if mime_type == PNG => {
                let png = png.clone();
                drop(current);
                transfer(fd, png)
            }
            _ => {}
        }
    }
}

// A stalled receiver must never block drop handling or spawn unbounded writers.
fn transfer(fd: OwnedFd, png: Arc<Png>) {
    static ACTIVE: AtomicUsize = AtomicUsize::new(0);
    if ACTIVE
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
            (n < 4).then_some(n + 1)
        })
        .is_err()
    {
        return;
    }
    let started = std::thread::Builder::new()
        .name("send PNG".into())
        .spawn(move || {
            let _ = write_png(fd, &png.bytes);
            ACTIVE.fetch_sub(1, Ordering::Relaxed);
        });
    if started.is_err() {
        ACTIVE.fetch_sub(1, Ordering::Relaxed);
    }
}

fn write_png(fd: OwnedFd, mut bytes: &[u8]) -> rustix::io::Result<()> {
    use rustix::io::{Errno, ioctl_fionbio, write};
    ioctl_fionbio(&fd, true)?;
    let deadline = Instant::now() + Duration::from_secs(10);
    while !bytes.is_empty() && Instant::now() < deadline {
        match write(&fd, bytes) {
            Ok(0) => break,
            Ok(n) => bytes = &bytes[n..],
            Err(Errno::AGAIN) => std::thread::sleep(Duration::from_millis(1)),
            Err(Errno::INTR) => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

#[test]
fn repeated_receivers_get_complete_bytes_and_eof() {
    use std::{io::Read, os::unix::net::UnixStream};
    let bytes = vec![47; 2 << 20];
    for _ in 0..2 {
        let (mut reader, writer) = UnixStream::pair().unwrap();
        std::thread::scope(|scope| {
            let sending = scope.spawn(|| write_png(writer.into(), &bytes));
            let mut received = Vec::new();
            reader.read_to_end(&mut received).unwrap();
            sending.join().unwrap().unwrap();
            assert_eq!(received, bytes);
        });
    }
}
