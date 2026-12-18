use image::ImageError;
use std::{io::ErrorKind, path::Path};

#[derive(Debug)]
pub struct LoadError {
    pub filename: String,
    pub reason: &'static str,
}

pub fn load(path: &Path) -> Result<image::RgbaImage, LoadError> {
    image::open(path)
        .map(|img| img.into_rgba8())
        .map_err(|error| {
            let reason = match error {
                ImageError::IoError(e) if e.kind() == ErrorKind::NotFound => "File not found",
                ImageError::IoError(e) if e.kind() == ErrorKind::PermissionDenied => {
                    "Permission denied"
                }
                ImageError::Unsupported(_) => "Unsupported image format",
                ImageError::Decoding(_) => "Invalid or corrupt image",
                _ => "Could not read image",
            };
            LoadError {
                filename: path
                    .file_name()
                    .unwrap_or(path.as_os_str())
                    .to_string_lossy()
                    .into_owned(),
                reason,
            }
        })
}

#[test]
fn opens_supported_images_including_only_the_first_gif_frame() {
    for extension in ["jpg", "png", "webp", "bmp", "tiff", "ico", "gif"] {
        let path = format!("tests/images/red.{extension}");
        let image = load(Path::new(&path)).unwrap();
        assert_eq!(image.dimensions(), (4, 4));
        let [r, g, b, a] = image.get_pixel(0, 0).0;
        assert!(r > 240 && g < 15 && b < 15 && a == 255, "{path}");
    }
}

#[test]
fn missing_image_names_the_file_without_exposing_its_directory() {
    let error = load(Path::new("tests/images/missing.png")).unwrap_err();
    assert_eq!(error.reason, "File not found");
    assert_eq!(error.filename, "missing.png");
}

#[test]
fn unsupported_file_reports_its_format_is_not_supported() {
    let error = load(Path::new("Cargo.toml")).unwrap_err();
    assert_eq!(error.reason, "Unsupported image format");
}

#[test]
fn corrupt_png_reports_invalid_data() {
    let error = load(Path::new("tests/images/corrupt.png")).unwrap_err();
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
    let result = load(&path);
    std::fs::remove_file(path).unwrap();
    assert_eq!(result.unwrap_err().reason, "Permission denied");
}
