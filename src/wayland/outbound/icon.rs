use super::*;
use crate::file_drag::Icon as Pixels;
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

pub(super) struct Factory {
    compositor: WlCompositor,
    shm: WlShm,
}

pub(super) struct Icon {
    pub surface: WlSurface,
    buffer: Option<WlBuffer>,
}

impl Factory {
    pub fn bind(globals: &GlobalList, qh: &QueueHandle<State>) -> Option<Self> {
        Some(Self {
            compositor: globals.bind(qh, 3..=4, ()).ok()?,
            shm: globals.bind(qh, 1..=1, ()).ok()?,
        })
    }

    pub fn create(&self, qh: &QueueHandle<State>) -> Icon {
        Icon {
            surface: self.compositor.create_surface(qh, ()),
            buffer: None,
        }
    }

    pub fn show(&self, icon: &mut Icon, pixels: Pixels, qh: &QueueHandle<State>) -> Option<()> {
        let Pixels {
            edge,
            offset,
            bytes,
        } = pixels;
        let size = edge * Pixels::SCALE;
        let mut file = std::fs::File::from(memfd_create(c"drag-icon", MemfdFlags::CLOEXEC).ok()?);
        file.write_all(&bytes).ok()?;
        let pool = self
            .shm
            .create_pool(file.as_fd(), bytes.len() as i32, qh, ());
        let buffer = pool.create_buffer(0, size, size, size * 4, Format::Argb8888, qh, ());
        pool.destroy();
        // With surface versions 3–4, attach supplies the pointer-relative offset.
        icon.surface.set_buffer_scale(Pixels::SCALE);
        icon.surface.attach(Some(&buffer), offset[0], offset[1]);
        icon.surface.damage(0, 0, edge, edge);
        icon.surface.commit();
        icon.buffer = Some(buffer);
        Some(())
    }
}

impl Drop for Icon {
    fn drop(&mut self) {
        self.surface.destroy();
        if let Some(buffer) = &self.buffer {
            buffer.destroy();
        }
    }
}
