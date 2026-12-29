use eframe::egui::{Context, ViewportId};
use std::sync::{Arc, OnceLock, Weak};

#[derive(Clone, Copy)]
pub(super) enum Sample {
    Picked([u8; 3]),
    Cancelled,
    Unavailable,
}

pub(super) struct Request(Arc<OnceLock<Sample>>);

pub(super) struct Reply {
    result: Weak<OnceLock<Sample>>,
    ctx: Context,
    viewport: ViewportId,
}

impl Request {
    pub(super) fn new(ctx: &Context, start: fn(Reply)) -> Self {
        let request = Self(Arc::default());
        start(Reply {
            result: Arc::downgrade(&request.0),
            ctx: ctx.clone(),
            viewport: ctx.viewport_id(),
        });
        request
    }

    pub(super) fn result(&self) -> Option<Sample> {
        self.0.get().copied()
    }
}

impl Reply {
    pub(super) fn finish(self, sample: Sample) {
        // Each draft owns its request. Replies after cancellation are harmless.
        if let Some(result) = self.result.upgrade() {
            let _ = result.set(sample);
            self.ctx.request_repaint_of(self.viewport);
        }
    }
}

impl Sample {
    fn srgb(rgb: [f64; 3]) -> Self {
        if rgb.iter().all(|v| (0.0..=1.0).contains(v)) {
            Self::Picked(rgb.map(|v| (v * 255.).round() as u8))
        } else {
            Self::Unavailable
        }
    }
}

#[cfg(target_os = "macos")]
pub(super) fn start(reply: Reply) {
    unsafe extern "C" {
        fn pureviewer_sample_color(
            context: *mut std::ffi::c_void,
            callback: unsafe extern "C" fn(*mut std::ffi::c_void, i32, f64, f64, f64),
        );
    }
    unsafe extern "C" fn complete(
        context: *mut std::ffi::c_void,
        status: i32,
        r: f64,
        g: f64,
        b: f64,
    ) {
        // SAFETY: the bridge calls this exactly once with the box passed below.
        let reply = unsafe { Box::from_raw(context.cast::<Reply>()) };
        reply.finish(match status {
            0 => Sample::srgb([r, g, b].map(|v| v.clamp(0., 1.))),
            1 => Sample::Cancelled,
            _ => Sample::Unavailable,
        });
    }
    // SAFETY: the bridge only passes this opaque pointer back to complete.
    unsafe { pureviewer_sample_color(Box::into_raw(Box::new(reply)).cast(), complete) };
}

#[test]
fn desktop_samples_round_to_srgb_bytes_and_reject_invalid_replies() {
    assert!(matches!(
        Sample::srgb([0., 0.5, 1.]),
        Sample::Picked([0, 128, 255])
    ));
    assert!(matches!(
        Sample::srgb([38. / 255., 89. / 255., 190. / 255.]),
        Sample::Picked([38, 89, 190])
    ));
    for channel in [f64::NAN, f64::INFINITY, -0.01, 1.01] {
        assert!(matches!(
            Sample::srgb([0., channel, 0.]),
            Sample::Unavailable
        ));
    }
}

#[cfg(target_os = "linux")]
mod portal;

#[cfg(target_os = "linux")]
pub(super) fn start(reply: Reply) {
    let result = reply.result.clone();
    if std::thread::Builder::new()
        .name("screen-color".into())
        .spawn(move || {
            let sample = portal::pick(&reply).unwrap_or(Sample::Unavailable);
            reply.finish(sample);
        })
        .is_err()
        && let Some(slot) = result.upgrade()
    {
        let _ = slot.set(Sample::Unavailable);
    }
}
