#[cfg(unix)]
mod jpeg;
#[cfg(unix)]
pub(super) use jpeg::{JpegTarget, jpeg};

use super::{ImageMetadata, LoadError, check_cancelled, reserve};
use crate::memory::{Budget, Reservation};
use image::{RgbaImage, imageops, metadata::Orientation};
use std::{io::BufReader, path::Path, sync::atomic::AtomicBool};

type Decoded = (RgbaImage, Reservation, ImageMetadata);

fn unsupported(path: &Path) -> LoadError {
    LoadError::too_large(path)
}

fn zeroed(path: &Path, bytes: usize) -> Result<Vec<u8>, LoadError> {
    let mut buffer = Vec::new();
    buffer
        .try_reserve_exact(bytes)
        .map_err(|_| unsupported(path))?;
    buffer.resize(bytes, 0);
    Ok(buffer)
}

fn pixels_bytes(width: u32, height: u32) -> u64 {
    u64::from(width)
        .saturating_mul(u64::from(height))
        .saturating_mul(16)
}

fn metadata(
    path: &Path,
    format: &'static str,
    mut original: [u32; 2],
    orientation: Orientation,
    bytes: Option<u64>,
) -> ImageMetadata {
    if matches!(
        orientation,
        Orientation::Rotate90
            | Orientation::Rotate270
            | Orientation::Rotate90FlipH
            | Orientation::Rotate270FlipH
    ) {
        original.swap(0, 1);
    }
    ImageMetadata {
        version: None,
        modified_local: None,
        absolute_path: std::path::absolute(path).ok(),
        format: Some(format),
        bytes,
        reduced_from: Some(original),
        animation: None,
    }
}

fn output(
    path: &Path,
    mut pixels: RgbaImage,
    orientation: Orientation,
) -> Result<RgbaImage, LoadError> {
    use Orientation::*;
    match orientation {
        NoTransforms => {}
        Rotate180 => imageops::rotate180_in_place(&mut pixels),
        FlipHorizontal => imageops::flip_horizontal_in_place(&mut pixels),
        FlipVertical => imageops::flip_vertical_in_place(&mut pixels),
        Rotate90 | Rotate90FlipH | Rotate270 | Rotate270FlipH => {
            let buffer = zeroed(path, pixels.as_raw().len())?;
            let mut rotated = RgbaImage::from_raw(pixels.height(), pixels.width(), buffer)
                .expect("reserved exact rotated RGBA output");
            let result = if matches!(orientation, Rotate90 | Rotate90FlipH) {
                imageops::rotate90_in(&pixels, &mut rotated)
            } else {
                imageops::rotate270_in(&pixels, &mut rotated)
            };
            result.map_err(|error| super::decode_error(path, error))?;
            if matches!(orientation, Rotate90FlipH | Rotate270FlipH) {
                imageops::flip_horizontal_in_place(&mut rotated);
            }
            pixels = rotated;
        }
    }
    Ok(pixels)
}

#[test]
fn reduced_rotation_and_mirror_preserves_the_oriented_pixels() {
    let source = RgbaImage::from_fn(3, 2, |x, y| image::Rgba([(1 + x + 3 * y) as u8, 0, 0, 255]));
    let oriented = output(Path::new("corners.png"), source, Orientation::Rotate90FlipH).unwrap();
    assert_eq!(oriented.dimensions(), (2, 3));
    assert_eq!(
        oriented.pixels().map(|pixel| pixel[0]).collect::<Vec<_>>(),
        [1, 4, 2, 5, 3, 6]
    );
}

#[test]
fn reduced_raster_allocation_failure_returns_a_loading_error() {
    let result = zeroed(Path::new("huge.png"), usize::MAX);
    assert!(result.unwrap_err().hard_limit);
}

const PNG_METADATA: usize = 256 * 1024;

pub(super) fn png_scratch(width: u32) -> (u64, usize) {
    // Conservatively cover parser metadata, inflater storage, and scanline buffers.
    let width = u64::from(width);
    let codec = PNG_METADATA.saturating_add((width * 8).try_into().unwrap_or(usize::MAX));
    (4 * PNG_METADATA as u64 + width * 64, codec)
}

pub(super) fn png(
    path: &Path,
    max_side: usize,
    budget: &Budget,
    cancelled: &AtomicBool,
    thumbnail: Option<u32>,
) -> Result<Decoded, LoadError> {
    let file =
        std::fs::File::open(path).map_err(|error| super::decode_error(path, error.into()))?;
    let bytes = file.metadata().ok().map(|metadata| metadata.len());
    let input = BufReader::new(super::CancelableFile { file, cancelled });
    let bad_image = |_| LoadError::new(path, "Invalid or corrupt image");
    let mut scratch_reservation = reserve(path, budget, 4 * PNG_METADATA as u64)?;
    let mut decoder = png::Decoder::new(input);
    decoder.set_limits(png::Limits {
        bytes: PNG_METADATA,
    });
    let width = decoder.read_header_info().map_err(bad_image)?.width;
    let (scratch, codec) = png_scratch(width);
    scratch_reservation
        .try_resize(scratch)
        .map_err(|shortfall| LoadError::budget(path, shortfall))?;
    decoder.set_limits(png::Limits { bytes: codec });
    decoder.set_ignore_text_chunk(true);
    decoder.set_ignore_iccp_chunk(true);
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().map_err(bad_image)?;
    let info = reader.info();
    if info.interlaced || info.animation_control.is_some() {
        return Err(unsupported(path));
    }
    let (width, height) = (info.width, info.height);
    let long = width.max(height);
    let mut side = if let Some(edge) = thumbnail {
        let short = width.min(height);
        let edge = edge.clamp(1, short);
        let scaled = (u64::from(long) * u64::from(edge)).div_ceil(u64::from(short));
        (scaled as usize).min(max_side) as u32
    } else if max_side < long as usize {
        max_side as u32
    } else {
        long / 2
    };
    let (out_w, out_h, reservation, row_memory) = loop {
        if side == 0 {
            return Err(unsupported(path));
        }
        let scaled = |n| {
            ((u64::from(side) * u64::from(n) + u64::from(long) / 2) / u64::from(long)).max(1) as u32
        };
        let (w, h) = (scaled(width), scaled(height));
        let row_bytes = if thumbnail.is_some() {
            u64::from(w) * size_of::<[u64; 4]>() as u64
        } else {
            0
        };
        let needed = pixels_bytes(w, h).saturating_add(row_bytes);
        match reserve(path, budget, needed) {
            Ok(mut reservation) => {
                let row_memory = reservation.split_off(row_bytes);
                break (w, h, reservation, row_memory);
            }
            Err(error)
                if side == 1
                    || (thumbnail.is_some()
                        && needed.saturating_add(scratch) <= budget.limit()) =>
            {
                return Err(error);
            }
            Err(_) => side /= 2,
        }
    };
    let sample = |from: u32, to: u32, index: u32| {
        ((u64::from(index) * u64::from(from) + u64::from(from) / 2) / u64::from(to)) as usize
    };
    let len = (u64::from(out_w) * u64::from(out_h) * 4)
        .try_into()
        .map_err(|_| unsupported(path))?;
    let mut pixels = zeroed(path, len)?;
    let (color, _) = reader.output_color_type();
    let mut sums = Vec::<[u64; 4]>::new();
    if thumbnail.is_some() {
        // One alpha-weighted accumulator per output column. Bound each
        // channel's worst case even for very large declared dimensions.
        if u64::from(width) * u64::from(height) > u64::MAX / 65536 {
            return Err(unsupported(path));
        }
        sums.try_reserve_exact(out_w as usize)
            .map_err(|_| unsupported(path))?;
        sums.resize(out_w as usize, [0; 4]);
    }
    let mut out_y = 0;
    for y in 0..height {
        check_cancelled(cancelled).map_err(|_| LoadError::new(path, "Decode cancelled"))?;
        let row = reader
            .next_row()
            .map_err(bad_image)?
            .ok_or_else(|| LoadError::new(path, "Invalid or corrupt image"))?;
        let rgba = |x: usize| {
            let from = x * color.samples();
            Ok(match color {
                png::ColorType::Grayscale => {
                    let g = row.data()[from];
                    [g, g, g, 255]
                }
                png::ColorType::GrayscaleAlpha => {
                    let g = row.data()[from];
                    [g, g, g, row.data()[from + 1]]
                }
                png::ColorType::Rgb => [
                    row.data()[from],
                    row.data()[from + 1],
                    row.data()[from + 2],
                    255,
                ],
                png::ColorType::Rgba => row.data()[from..from + 4].try_into().unwrap(),
                png::ColorType::Indexed => return Err(unsupported(path)),
            })
        };
        if out_y >= out_h {
            continue;
        }
        let start = out_y as usize * out_w as usize * 4;
        let (output_row, _) = pixels[start..start + out_w as usize * 4].as_chunks_mut::<4>();
        if thumbnail.is_some() {
            let boundary = |n: u32, from: u32, to: u32| {
                (u64::from(n) * u64::from(from) / u64::from(to)) as u32
            };
            let bottom = boundary(out_y + 1, height, out_h);
            let top = boundary(out_y, height, out_h);
            let mut left = 0;
            for (x, (sum, pixel)) in sums.iter_mut().zip(output_row).enumerate() {
                let right = boundary(x as u32 + 1, width, out_w);
                for src in left..right {
                    let [r, g, b, a] = rgba(src as usize)?.map(u64::from);
                    sum[0] += r * a;
                    sum[1] += g * a;
                    sum[2] += b * a;
                    sum[3] += a;
                }
                if y + 1 == bottom {
                    let count = u64::from(right - left) * u64::from(bottom - top);
                    let [r, g, b, a] = std::mem::take(sum);
                    let straight = |c: u64| ((c + a / 2) / a.max(1)) as u8;
                    *pixel = [
                        straight(r),
                        straight(g),
                        straight(b),
                        ((a + count / 2) / count) as u8,
                    ];
                }
                left = right;
            }
            if y + 1 != bottom {
                continue;
            }
        } else {
            if sample(height, out_h, out_y) != y as usize {
                continue;
            }
            for (x, pixel) in output_row.iter_mut().enumerate() {
                *pixel = rgba(sample(width, out_w, x as u32))?;
            }
        }
        out_y += 1;
    }
    reader.next_row().map_err(bad_image)?;
    reader.finish().map_err(bad_image)?;
    let orientation = reader
        .info()
        .exif_metadata
        .as_deref()
        .and_then(Orientation::from_exif_chunk)
        .unwrap_or(Orientation::NoTransforms);
    drop(reader);
    drop(sums);
    drop(row_memory);
    drop(scratch_reservation);
    let pixels = RgbaImage::from_raw(out_w, out_h, pixels).expect("reserved exact RGBA output");
    Ok((
        output(path, pixels, orientation)?,
        reservation,
        metadata(path, "PNG", [width, height], orientation, bytes),
    ))
}
