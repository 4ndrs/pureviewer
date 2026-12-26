use super::Preview;
#[cfg(test)]
use eframe::egui;

pub struct Icon {
    pub edge: i32,
    pub offset: [i32; 2],
    pub bytes: Vec<u8>,
}

impl Icon {
    pub const SCALE: i32 = 2;

    pub fn new(Preview { image, bounds, uv }: Preview<'_>) -> Option<Self> {
        // A single column can stretch to 1.5 times the largest 512-point
        // setting. Limit the shared buffer to 1536² ARGB pixels (9 MiB).
        if !bounds.is_finite() || !bounds.is_positive() || bounds.width() > 768. {
            return None;
        }
        // Round in surface coordinates so the buffer divides by its integer
        // scale, including when the compositor uses fractional scaling.
        let edge = bounds.width().round().max(1.) as i32;
        let offset = [bounds.left(), bounds.top()].map(|n| n.round() as i32);
        let size = (edge * Self::SCALE) as u32;
        let [w, h] = image.resolution();
        if w == 0 || h == 0 {
            return None;
        }
        let source =
            image::ImageBuffer::<image::Rgba<u8>, _>::from_raw(w as u32, h as u32, image.as_raw())?;
        // Prefilter large reductions so bilinear samples cannot skip thin
        // strokes. Keep normalized UVs even when the cache rounded up.
        let reduction = w.min(h) as u32 / size;
        let filtered;
        let source = if reduction >= 2 {
            filtered = image::imageops::resize(
                &source,
                source.width() / reduction,
                source.height() / reduction,
                image::imageops::FilterType::Triangle,
            );
            image::ImageBuffer::<image::Rgba<u8>, _>::from_raw(
                filtered.width(),
                filtered.height(),
                filtered.as_raw().as_slice(),
            )?
        } else {
            source
        };
        let coord = |i: u32| (i as f32 + 0.5) / size as f32;
        let mut bytes = image::RgbaImage::from_fn(size, size, |x, y| {
            let u = uv.left() + coord(x) * uv.width();
            let v = uv.top() + coord(y) * uv.height();
            image::imageops::sample_bilinear(&source, u, v).unwrap()
        })
        .into_raw();
        for pixel in bytes.as_chunks_mut::<4>().0 {
            let [r, g, b, a] = *pixel;
            *pixel = u32::from_be_bytes([a, r, g, b]).to_ne_bytes();
        }
        Some(Self {
            edge,
            offset,
            bytes,
        })
    }
}

#[test]
fn thin_strokes_remain_visible_on_a_transparent_drag_icon() {
    for (size, strokes) in [
        ([256, 256], (3..256).step_by(4).collect::<Vec<_>>()),
        ([416, 256], vec![117]),
    ] {
        let mut image = egui::ColorImage::filled(size, egui::Color32::TRANSPARENT);
        for y in 0..size[1] {
            for &x in &strokes {
                image[(x, y)] = egui::Color32::RED;
            }
        }
        let bounds = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::splat(96.));
        let icon = Icon::new(Preview {
            image: &image,
            bounds,
            uv: crate::gallery::center_crop(image.source_size()),
        })
        .unwrap();
        assert_eq!(icon.bytes.len(), 192 * 192 * 4);
        for row in icon.bytes.as_chunks::<{ 192 * 4 }>().0 {
            assert!(row.as_chunks::<4>().0.iter().any(|pixel| {
                let [a, r, g, b] = u32::from_ne_bytes(*pixel).to_be_bytes();
                a > 0 && a == r && g == 0 && b == 0
            }));
        }
    }
}

#[test]
fn the_wayland_icon_shows_the_square_center_of_a_wide_or_tall_thumbnail() {
    for size in [[48, 16], [16, 48]] {
        let mut image = egui::ColorImage::filled(size, egui::Color32::BLUE);
        for y in 0..size[1] {
            for x in 0..size[0] {
                if (16..32).contains(&x.max(y)) {
                    image[(x, y)] = egui::Color32::from_rgba_premultiplied(128, 0, 0, 128);
                }
            }
        }
        let bounds = egui::Rect::from_min_size(egui::pos2(-3.75, -1.25), egui::Vec2::splat(7.5));
        let icon = Icon::new(Preview {
            image: &image,
            bounds,
            uv: crate::gallery::center_crop(image.source_size()),
        })
        .unwrap();
        assert_eq!((icon.edge, icon.offset), (8, [-4, -1]));
        assert_eq!(icon.bytes, 0x80800000_u32.to_ne_bytes().repeat(16 * 16));
    }
}

#[test]
fn invalid_or_oversized_tiles_do_not_allocate_a_drag_buffer() {
    let image = egui::ColorImage::filled([1, 1], egui::Color32::RED);
    for edge in [0., f32::NAN, f32::INFINITY, 100000.] {
        let bounds = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::splat(edge));
        assert!(
            Icon::new(Preview {
                image: &image,
                bounds,
                uv: crate::gallery::center_crop(image.source_size())
            })
            .is_none()
        );
    }
}

#[test]
fn the_wayland_crop_stays_centered_between_two_source_pixels() {
    let mut image = egui::ColorImage::filled([2, 1], egui::Color32::RED);
    image[(1, 0)] = egui::Color32::BLUE;
    let bounds = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::splat(2.));
    let icon = Icon::new(Preview {
        image: &image,
        bounds,
        uv: crate::gallery::center_crop(image.source_size()),
    })
    .unwrap();
    // In a 4-pixel row sampled across the middle half of the texture,
    // the outer samples lie 1/8 and 7/8 of the way from red to blue.
    let row = icon.bytes.as_chunks::<4>().0;
    assert_eq!(u32::from_ne_bytes(row[0]), 0xffdf0020);
    assert_eq!(u32::from_ne_bytes(row[3]), 0xff2000df);
}

#[test]
fn the_wayland_icon_uses_the_gallery_crop_even_when_the_cache_rounded_up() {
    // A 10:9 original reduced to four pixels high gets a five-pixel-wide
    // texture. The gallery still samples the middle 90% of that width.
    let mut image = egui::ColorImage::filled([5, 4], egui::Color32::BLUE);
    for y in 0..4 {
        image[(0, y)] = egui::Color32::RED;
        image[(4, y)] = egui::Color32::RED;
    }
    let bounds = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::splat(2.));
    let icon = Icon::new(Preview {
        image: &image,
        bounds,
        uv: crate::gallery::center_crop(egui::vec2(10., 9.)),
    })
    .unwrap();
    let row = icon.bytes.as_chunks::<4>().0;
    assert_eq!(u32::from_ne_bytes(row[0]), 0xffaf0050);
    assert_eq!(row[0], row[3]);
}
