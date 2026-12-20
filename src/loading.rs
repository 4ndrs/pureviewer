mod heic;

use image::{ImageDecoder, ImageError};
use std::{io::ErrorKind, path::Path};

fn heic_extension(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("heic") || ext.eq_ignore_ascii_case("heif"))
}

// Keep files with known extensions navigable even if corrupt or unreadable.
pub fn is_candidate(path: &Path) -> bool {
    heic_extension(path)
        || image::ImageFormat::from_path(path).is_ok_and(|format| format.reading_enabled())
        || matches!(detect(path), Ok(Some(_)))
}

enum Format {
    Image(image::ImageFormat),
    Heic,
}

fn format_for(path: &Path) -> Option<Format> {
    detect(path)
        .ok()
        .flatten()
        .or_else(|| heic_extension(path).then_some(Format::Heic))
}

fn detect(path: &Path) -> std::io::Result<Option<Format>> {
    use std::io::Read;
    let mut bytes = Vec::with_capacity(32);
    std::fs::File::open(path)?
        .take(32)
        .read_to_end(&mut bytes)?;
    if let Ok(format) = image::guess_format(&bytes)
        && format.reading_enabled()
    {
        return Ok(Some(Format::Image(format)));
    }
    if bytes.get(4..8) == Some(b"ftyp") && heic::check_brand(path).is_ok() {
        return Ok(Some(Format::Heic));
    }
    Ok(None)
}

const BUDGET: u64 = 512 * 1024 * 1024;

pub fn fits_budget(width: u32, height: u32, color: image::ColorType) -> bool {
    // Allow at least 8 bytes for decoded samples, plus RGBA and texture storage.
    let bytes_per_pixel = u64::from(color.bytes_per_pixel()).max(8) + 8;
    (u64::from(width) * u64::from(height))
        .checked_mul(bytes_per_pixel)
        .is_some_and(|bytes| bytes <= BUDGET)
}

#[derive(Debug)]
pub struct LoadError {
    pub filename: String,
    pub reason: &'static str,
}

impl LoadError {
    pub fn new(path: &Path, reason: &'static str) -> Self {
        LoadError {
            filename: path
                .file_name()
                .unwrap_or(path.as_os_str())
                .to_string_lossy()
                .into_owned(),
            reason,
        }
    }
}

fn open(
    path: &Path,
    format: Option<image::ImageFormat>,
    max_side: usize,
) -> image::ImageResult<(impl ImageDecoder, image::metadata::Orientation)> {
    image::ImageReader::open(path)
        .map_err(ImageError::IoError)
        .and_then(|mut reader| {
            if let Some(format) = format {
                reader.set_format(format);
            }
            let side = u32::try_from(max_side).unwrap_or(u32::MAX);
            let mut limits = image::Limits::default();
            limits.max_image_width = Some(side);
            limits.max_image_height = Some(side);
            limits.max_alloc = Some(BUDGET);
            reader.limits(limits.clone());
            let mut decoder = reader.into_decoder()?;
            let (width, height) = decoder.dimensions();
            if !fits_budget(width, height, decoder.color_type()) {
                return Err(ImageError::Limits(image::error::LimitError::from_kind(
                    image::error::LimitErrorKind::InsufficientMemory,
                )));
            }
            limits.reserve(decoder.total_bytes())?;
            decoder.set_limits(limits)?;
            let orientation = decoder
                .orientation()
                .unwrap_or(image::metadata::Orientation::NoTransforms);
            Ok((decoder, orientation))
        })
}

#[cfg(any(test, target_os = "linux"))]
pub fn display_dimensions(path: &Path) -> Option<[f32; 2]> {
    use image::metadata::Orientation::*;
    if !path.is_file() {
        return None;
    }
    let format = match format_for(path) {
        Some(Format::Image(format)) => Some(format),
        None => None,
        Some(Format::Heic) => {
            return Some(heic::Source::open(path, usize::MAX).ok()?.dimensions());
        }
    };
    let (decoder, orientation) = open(path, format, usize::MAX).ok()?;
    let (width, height) = decoder.dimensions();
    let dimensions = match orientation {
        Rotate90 | Rotate270 | Rotate90FlipH | Rotate270FlipH => [height, width],
        _ => [width, height],
    };
    Some(dimensions.map(|side| side as f32))
}

pub fn load(path: &Path, max_side: usize) -> Result<image::RgbaImage, LoadError> {
    let format = match format_for(path) {
        Some(Format::Image(format)) => Some(format),
        None => None,
        Some(Format::Heic) => {
            return heic::Source::open(path, max_side)?.decode(path);
        }
    };
    open(path, format, max_side)
        .and_then(|(decoder, orientation)| {
            let pixels = image::DynamicImage::from_decoder(decoder)?.into_rgba8();
            let mut image = image::DynamicImage::ImageRgba8(pixels);
            image.apply_orientation(orientation);
            Ok(image.into_rgba8())
        })
        .map_err(|error| {
            let reason = match error {
                ImageError::IoError(e) if e.kind() == ErrorKind::NotFound => "File not found",
                ImageError::IoError(e) if e.kind() == ErrorKind::PermissionDenied => {
                    "Permission denied"
                }
                ImageError::Limits(_) => "Image too large",
                ImageError::Unsupported(_) => "Unsupported image format",
                ImageError::Decoding(_) => "Invalid or corrupt image",
                _ => "Could not read image",
            };
            LoadError::new(path, reason)
        })
}

#[test]
fn opens_supported_images_including_only_the_first_gif_frame() {
    for extension in ["jpg", "png", "webp", "bmp", "tiff", "ico", "gif"] {
        let path = format!("tests/images/red.{extension}");
        let image = load(Path::new(&path), 8192).unwrap();
        assert_eq!(image.dimensions(), (4, 4));
        let [r, g, b, a] = image.get_pixel(0, 0).0;
        assert!(r > 240 && g < 15 && b < 15 && a == 255, "{path}");
    }
}

#[test]
fn missing_image_names_the_file_without_exposing_its_directory() {
    let error = load(Path::new("tests/images/missing.png"), 8192).unwrap_err();
    assert_eq!(error.reason, "File not found");
    assert_eq!(error.filename, "missing.png");
}

#[test]
fn unsupported_file_reports_its_format_is_not_supported() {
    let error = load(Path::new("Cargo.toml"), 8192).unwrap_err();
    assert_eq!(error.reason, "Unsupported image format");
}

#[test]
fn corrupt_png_reports_invalid_data() {
    let error = load(Path::new("tests/images/corrupt.png"), 8192).unwrap_err();
    assert_eq!(error.reason, "Invalid or corrupt image");
}

#[cfg(unix)]
#[test]
fn unreadable_file_reports_permission_denied() {
    use std::os::unix::fs::OpenOptionsExt;
    let path =
        std::env::temp_dir().join(format!("pureviewer-{}-unreadable.png", std::process::id()));
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o000)
        .open(&path)
        .unwrap();
    // Privileged users can bypass mode bits.
    if std::fs::File::open(&path).is_ok() {
        std::fs::remove_file(path).unwrap();
        return;
    }
    let result = load(&path, 8192);
    std::fs::remove_file(path).unwrap();
    assert_eq!(result.unwrap_err().reason, "Permission denied");
}

#[test]
fn peak_buffer_budget_includes_the_boundary_and_rejects_overflow() {
    assert!(fits_budget(8192, 4096, image::ColorType::Rgba8));
    assert!(!fits_budget(8192, 4097, image::ColorType::Rgba8));
    assert!(!fits_budget(1 << 31, 1 << 31, image::ColorType::Rgba8));
    assert!(!fits_budget(u32::MAX, u32::MAX, image::ColorType::Rgba8));
}

#[test]
fn device_limit_is_inclusive_and_reports_oversized_images() {
    let path = Path::new("tests/images/red.png");
    assert!(load(path, 4).is_ok());
    let error = load(path, 3).unwrap_err();
    assert_eq!(error.filename, "red.png");
    assert_eq!(error.reason, "Image too large");
}

#[test]
fn over_budget_header_is_rejected_before_reading_pixels() {
    // A logical screen of 8192 × 4097, with no frame data.
    let path = std::env::temp_dir().join(format!("pureviewer-{}-large.gif", std::process::id()));
    let mut header = include_bytes!("../tests/images/red.gif")[..57].to_vec();
    header[6..10].copy_from_slice(&[0, 32, 1, 16]);
    std::fs::write(&path, header).unwrap();
    let result = load(&path, 8192);
    std::fs::remove_file(path).unwrap();
    assert_eq!(result.unwrap_err().reason, "Image too large");
}

#[test]
fn float_rgba_samples_count_toward_the_budget() {
    assert!(!fits_budget(8192, 4096, image::ColorType::Rgba32F));
}

#[test]
fn exif_orientation_sets_display_dimensions_and_corner_positions_once() {
    // Each 3 × 2 source has grayscale rows [10, 20, 30] and [40, 50, 60].
    for (tag, size, corners) in [
        ("rotate", (2, 3), [40, 10, 60, 30]),
        ("mirror", (3, 2), [30, 10, 60, 40]),
        ("untagged", (3, 2), [10, 30, 40, 60]),
        ("invalid", (3, 2), [10, 30, 40, 60]),
    ] {
        let path = format!("tests/images/corners-{tag}.png");
        let image = load(Path::new(&path), 3).unwrap();
        assert_eq!(image.dimensions(), size, "{tag}");
        let (right, bottom) = (image.width() - 1, image.height() - 1);
        let actual = [(0, 0), (right, 0), (0, bottom), (right, bottom)]
            .map(|(x, y)| image.get_pixel(x, y)[0]);
        assert_eq!(actual, corners, "{tag}");
    }
}

#[test]
fn decodes_primary_heic_still_at_its_display_size() {
    let path = Path::new("tests/heic/split.heic");
    let image = load(path, 96).unwrap();
    assert_eq!(image.dimensions(), (96, 64));
    assert!(image.get_pixel(8, 8)[0] > 220);
    assert!(image.get_pixel(80, 8)[2] > 220);
    assert_eq!(display_dimensions(path), Some([96., 64.]));
}

#[test]
fn rejects_heic_above_the_texture_limit_and_malformed_input() {
    assert_eq!(
        load(Path::new("tests/heic/oversized.heic"), 8192)
            .unwrap_err()
            .reason,
        "Image too large"
    );
    assert_eq!(
        load(Path::new("tests/heic/split.heic"), 95)
            .unwrap_err()
            .reason,
        "Image too large"
    );
    assert_eq!(
        load(Path::new("tests/heic/invalid.heif"), 8192)
            .unwrap_err()
            .reason,
        "Invalid or corrupt image"
    );
}

#[test]
fn distinguishes_missing_heic_from_an_unrelated_format() {
    assert_eq!(
        load(Path::new("tests/heic/missing.heic"), 8192)
            .unwrap_err()
            .reason,
        "File not found"
    );
    assert_eq!(
        load(Path::new("tests/heic/other.heic"), 8192)
            .unwrap_err()
            .reason,
        "Unsupported image format"
    );
}

#[test]
fn heic_orientation_is_applied_once_and_alpha_is_straight() {
    for name in ["portrait.heic", "exif.heic", "other-transform.heic"] {
        let path = Path::new("tests/heic").join(name);
        let image = load(&path, 8192).unwrap();
        assert_eq!(image.dimensions(), (64, 96), "{name}");
        assert_eq!(display_dimensions(&path), Some([64., 96.]));
        let top = image.get_pixel(8, 8);
        assert!(
            top[0] > 220 && (120..=135).contains(&top[3]),
            "{name}: {top:?}"
        );
        assert!(image.get_pixel(8, 80)[2] > 220);
    }
    for name in ["mirror.heif", "exif-mirror.heic"] {
        let mirrored = load(&Path::new("tests/heic").join(name), 8192).unwrap();
        assert!(mirrored.get_pixel(8, 8)[2] > 220);
        assert!(mirrored.get_pixel(80, 8)[0] > 220);
    }
}

#[test]
fn heic_primary_can_follow_another_still() {
    let image = load(Path::new("tests/heic/primary.heic"), 8192).unwrap();
    assert!(image.get_pixel(8, 8)[0] > 220);
    assert!(image.get_pixel(80, 8)[2] > 220);
}
