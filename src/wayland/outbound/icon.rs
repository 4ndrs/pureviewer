use super::*;
use rustix::fs::{MemfdFlags, memfd_create};
use wayland_client::{
    globals::GlobalList,
    protocol::{
        wl_buffer::WlBuffer,
        wl_compositor::WlCompositor,
        wl_shm::{Format, WlShm},
        wl_shm_pool::WlShmPool,
    },
};

delegate_noop!(State: WlCompositor);
delegate_noop!(State: ignore WlShm);
delegate_noop!(State: WlShmPool);
delegate_noop!(State: ignore WlBuffer);
delegate_noop!(State: ignore WlSurface);

const EDGE: usize = 96;
const SCALE: usize = 2;

pub(super) struct Factory {
    compositor: WlCompositor,
    shm: WlShm,
}

pub(super) struct Icon {
    pub surface: WlSurface,
    buffer: WlBuffer,
}

impl Factory {
    pub fn bind(globals: &GlobalList, qh: &QueueHandle<State>) -> Option<Self> {
        Some(Self {
            compositor: globals.bind(qh, 3..=4, ()).ok()?,
            shm: globals.bind(qh, 1..=1, ()).ok()?,
        })
    }

    pub fn create(&self, image: &egui::ColorImage, qh: &QueueHandle<State>) -> Option<Icon> {
        // Use two pixels per logical unit, including on fractional outputs.
        // Round in surface coordinates so each dimension divides by the scale.
        let [w, h] = image.resolution();
        if w == 0 || h == 0 {
            return None;
        }
        let longest = w.max(h);
        let [width, height] = [w, h].map(|n| ((n * EDGE + longest / 2) / longest).max(1) * SCALE);
        let mut bytes = Vec::with_capacity(width * height * 4);
        for y in 0..height {
            for x in 0..width {
                let [r, g, b, a] = image[(x * w / width, y * h / height)].to_array();
                // Both formats are premultiplied. Wayland uses native-endian ARGB.
                bytes.extend(u32::from_be_bytes([a, r, g, b]).to_ne_bytes());
            }
        }
        let mut file = std::fs::File::from(memfd_create(c"drag-icon", MemfdFlags::CLOEXEC).ok()?);
        file.write_all(&bytes).ok()?;
        let pool = self
            .shm
            .create_pool(file.as_fd(), bytes.len() as i32, qh, ());
        let buffer = pool.create_buffer(
            0,
            width as i32,
            height as i32,
            (width * 4) as i32,
            Format::Argb8888,
            qh,
            (),
        );
        pool.destroy();
        Some(Icon {
            surface: self.compositor.create_surface(qh, ()),
            buffer,
        })
    }
}

impl Icon {
    pub fn show(&self) {
        // start_drag assigns the icon role before its first commit. With
        // surface versions 3–4, attach supplies the pointer-relative offset.
        self.surface.set_buffer_scale(SCALE as i32);
        self.surface.attach(Some(&self.buffer), 12, 12);
        self.surface.damage(0, 0, EDGE as i32, EDGE as i32);
        self.surface.commit();
    }
}

impl Drop for Icon {
    fn drop(&mut self) {
        self.surface.destroy();
        self.buffer.destroy();
    }
}
