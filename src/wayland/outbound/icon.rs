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
        let (width, height, bytes) = icon_pixels(image)?;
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

fn icon_pixels(image: &egui::ColorImage) -> Option<(usize, usize, Vec<u8>)> {
    // Use two pixels per logical unit, including on fractional outputs.
    // Round in surface coordinates so each dimension divides by the scale.
    let [w, h] = image.resolution();
    if w == 0 || h == 0 {
        return None;
    }
    let longest = w.max(h);
    let [width, height] = [w, h].map(|n| ((n * EDGE + longest / 2) / longest).max(1) * SCALE);
    // Use overlapping filter taps on the cached premultiplied pixels.
    // Rounding disjoint sample bounds can skip a whole source column.
    let source =
        image::ImageBuffer::<image::Rgba<u8>, _>::from_raw(w as u32, h as u32, image.as_raw())?;
    let mut bytes = image::imageops::resize(
        &source,
        width as u32,
        height as u32,
        image::imageops::FilterType::Triangle,
    )
    .into_raw();
    for pixel in bytes.as_chunks_mut::<4>().0 {
        let [r, g, b, a] = *pixel;
        let argb = u32::from_be_bytes([a, r, g, b]);
        *pixel = argb.to_ne_bytes();
    }
    Some((width, height, bytes))
}

#[test]
fn thin_strokes_remain_visible_on_a_transparent_drag_icon() {
    for (size, strokes, expected) in [
        (
            [256, 256],
            (3..256).step_by(4).collect::<Vec<_>>(),
            (192, 192),
        ),
        ([416, 256], vec![117], (192, 118)),
    ] {
        let mut image = egui::ColorImage::filled(size, egui::Color32::TRANSPARENT);
        for y in 0..size[1] {
            for &x in &strokes {
                image[(x, y)] = egui::Color32::RED;
            }
        }
        let (width, height, bytes) = icon_pixels(&image).unwrap();
        assert_eq!((width, height), expected);
        for row in bytes.chunks_exact(width * 4) {
            assert!(row.as_chunks::<4>().0.iter().any(|pixel| {
                let [a, r, g, b] = u32::from_ne_bytes(*pixel).to_be_bytes();
                a > 0 && a == r && g == 0 && b == 0
            }));
        }
    }
}
