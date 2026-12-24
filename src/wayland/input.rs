//! Keep one input object per active seat capability.
pub(super) fn update_device<T>(
    current: &mut Option<T>,
    available: bool,
    bind: impl FnOnce() -> T,
) -> Option<T> {
    if !available {
        return current.take();
    }
    if current.is_none() {
        *current = Some(bind());
    }
    None
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Device {
    Pointer,
    Keyboard,
}

#[derive(Clone, Copy)]
pub(super) struct Serial {
    device: Device,
    generation: u64,
    pub(super) value: u32,
}

#[derive(Default)]
pub(super) struct Serials {
    generations: [u64; 2],
    pub(super) latest: Option<Serial>,
}

impl Serials {
    pub(super) fn record(&mut self, device: Device, value: u32) {
        self.latest = Some(Serial {
            device,
            value,
            generation: self.generations[device as usize],
        });
    }

    pub(super) fn disconnect(&mut self, device: Device) {
        // A queued copy may have captured this device even if a different
        // device has since supplied the latest serial.
        self.generations[device as usize] += 1;
        if self.latest.is_some_and(|s| s.device == device) {
            self.latest = None;
        }
    }

    pub(super) fn valid(&self, serial: Serial) -> bool {
        self.generations[serial.device as usize] == serial.generation
    }
}

#[test]
fn seat_reconnect_retires_old_input_and_binds_once_per_gain() {
    let mut device = None;
    assert_eq!(update_device(&mut device, true, || 1), None);
    assert_eq!(
        update_device(&mut device, true, || panic!("duplicate bind")),
        None
    );
    assert_eq!(
        update_device(&mut device, false, || unreachable!()),
        Some(1)
    );
    assert_eq!(device, None);
    assert_eq!(update_device(&mut device, false, || unreachable!()), None);
    assert_eq!(update_device(&mut device, true, || 2), None);
    assert_eq!(device, Some(2));
}

#[test]
fn unplugging_the_activating_device_invalidates_an_in_flight_copy() {
    let mut serials = Serials::default();
    serials.record(Device::Pointer, 7);
    let old = serials.latest.unwrap();
    serials.record(Device::Keyboard, 8);
    let keyboard = serials.latest.unwrap();
    serials.disconnect(Device::Pointer);
    assert!(!serials.valid(old));
    assert!(serials.valid(keyboard));
    serials.record(Device::Pointer, 9);
    assert!(!serials.valid(old));
    let fresh = serials.latest.unwrap();
    assert!(serials.valid(fresh));
    assert_eq!(fresh.value, 9);
    serials.disconnect(Device::Pointer);
    assert!(serials.latest.is_none());
}
