mod metadata;
use super::{LoadError, estimated_bytes};
use image::metadata::Orientation;
use std::{
    io::{ErrorKind, Read},
    path::Path,
};

#[cfg(heic_decoder)]
use super::{Budget, Reservation, reserve};
#[cfg(heic_decoder)]
use image::{DynamicImage, RgbaImage};
#[cfg(heic_decoder)]
use std::{
    ffi::{CString, c_char, c_void},
    ptr::NonNull,
};

#[cfg(heic_decoder)]
unsafe extern "C" {
    fn pv_open(path: *const c_char, info: &mut Info) -> *mut c_void;
    fn pv_close(source: *mut c_void);
    fn pv_decode(source: *mut c_void, width: u32, height: u32, rgba: *mut u8) -> i32;
}

#[cfg(heic_decoder)]
#[repr(C)]
#[derive(Default)]
struct Info {
    width: u32,
    height: u32,
    orientation: u32,
    premultiplied: u32,
    coded_width: u32,
    coded_height: u32,
}

#[cfg(heic_decoder)]
pub(super) struct Source {
    handle: NonNull<c_void>,
    info: Info,
    orientation: Orientation,
}

#[cfg(heic_decoder)]
impl Drop for Source {
    fn drop(&mut self) {
        // SAFETY: this is the unique owner of the retained native source.
        unsafe { pv_close(self.handle.as_ptr()) };
    }
}

// HEIF also carries AV1 and video. Only accept still-image HEVC brands.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Brand {
    Heic,
    Unsupported,
    Invalid,
}

pub(super) fn check_brand(file: &mut impl Read) -> std::io::Result<Brand> {
    match read_brand(file) {
        Err(error) if error.kind() == ErrorKind::UnexpectedEof => Ok(Brand::Invalid),
        result => result,
    }
}

fn read_brand(file: &mut impl Read) -> std::io::Result<Brand> {
    let mut header = [0; 16];
    file.read_exact(&mut header)?;
    let size = u32::from_be_bytes(header[..4].try_into().unwrap());
    if &header[4..8] != b"ftyp" || !(16..=4096).contains(&size) || !size.is_multiple_of(4) {
        return Ok(Brand::Invalid);
    }
    let mut brands = vec![0; size as usize - 16];
    file.read_exact(&mut brands)?;
    let hevc = |brand: &[u8]| matches!(brand, b"heic" | b"heix");
    if hevc(&header[8..12])
        || (&header[8..12] == b"mif1" && brands.as_chunks::<4>().0.iter().any(|brand| hevc(brand)))
    {
        Ok(Brand::Heic)
    } else {
        Ok(Brand::Unsupported)
    }
}

#[test]
fn brand_probe_distinguishes_a_failed_read_from_truncated_or_unsupported_data() {
    struct Denied;
    impl Read for Denied {
        fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
            Err(ErrorKind::PermissionDenied.into())
        }
    }
    let bytes = b"\0\0\0\x14ftypmif1\0\0\0\0heic";
    for n in [8, 16, 18] {
        assert_eq!(
            check_brand(&mut bytes[..n].chain(Denied))
                .unwrap_err()
                .kind(),
            ErrorKind::PermissionDenied
        );
        assert_eq!(check_brand(&mut &bytes[..n]).unwrap(), Brand::Invalid);
    }
    assert_eq!(check_brand(&mut &bytes[..]).unwrap(), Brand::Heic);
    assert_eq!(
        check_brand(&mut &b"\0\0\0\x10ftypavif\0\0\0\0"[..]).unwrap(),
        Brand::Unsupported
    );
}

// Video extensions route directly to the playback worker. Check its already
// opened descriptor before passing a renamed HEIC still to libmpv.
#[cfg(all(not(heic_decoder), feature = "video"))]
pub(crate) fn check_video_for_disabled_heic(
    mut file: &std::fs::File,
    path: &Path,
) -> Result<(), &'static str> {
    use std::io::Seek;
    if matches!(check_brand(&mut file), Ok(Brand::Heic)) {
        metadata::inspect(&mut file, path, usize::MAX, u64::MAX).map_err(|error| error.reason)?;
        return Err(super::HEIC_DISABLED);
    }
    file.rewind().map_err(|_| "Cannot read clip metadata")
}

// Keep container validation independent of the native decoder so a bad
// extension or truncated header does not suggest installing another build.
pub(super) fn inspect(
    path: &Path,
    max_side: usize,
    budget_limit: u64,
    cancelled: &super::AtomicBool,
) -> Result<(Option<Orientation>, u64), LoadError> {
    let file = std::fs::File::open(path).map_err(|error| {
        LoadError::new(
            path,
            match error.kind() {
                ErrorKind::NotFound => "File not found",
                ErrorKind::PermissionDenied => "Permission denied",
                _ => "Could not read image",
            },
        )
    })?;
    let mut file = super::CancelableFile { file, cancelled };
    match check_brand(&mut file) {
        Ok(Brand::Heic) => {}
        Ok(Brand::Unsupported) => return Err(LoadError::new(path, "Unsupported image format")),
        Ok(Brand::Invalid) | Err(_) => {
            return Err(LoadError::new(path, "Invalid or corrupt image"));
        }
    }
    metadata::inspect(&mut file, path, max_side, budget_limit)
}

#[cfg(heic_decoder)]
impl Source {
    pub(super) fn open(
        path: &Path,
        max_side: usize,
        budget: &Budget,
        cancelled: &super::AtomicBool,
    ) -> Result<(Self, Reservation), LoadError> {
        let invalid = || LoadError::new(path, "Invalid or corrupt image");
        let check = || {
            super::check_cancelled(cancelled).map_err(|_| LoadError::new(path, "Decode cancelled"))
        };
        check()?;
        let (exif, mut estimate) = inspect(path, max_side, budget.limit(), cancelled)?;
        check()?;
        let mut reservation = reserve(path, budget, estimate)?;
        let name = CString::new(path.as_os_str().as_encoded_bytes()).map_err(|_| invalid())?;
        let mut info = Info::default();
        check()?;
        // SAFETY: name and info are valid for this call and neither pointer is retained.
        let handle =
            NonNull::new(unsafe { pv_open(name.as_ptr(), &mut info) }).ok_or_else(invalid)?;
        let orientation = exif
            .or_else(|| Orientation::from_exif(info.orientation as u8))
            .unwrap_or(Orientation::NoTransforms);
        let source = Self {
            handle,
            info,
            orientation,
        };
        check()?;
        let (w, h) = (source.info.width, source.info.height);
        if w == 0 || h == 0 {
            return Err(invalid());
        }
        let (cw, ch) = (source.info.coded_width, source.info.coded_height);
        let large = || LoadError::new(path, "Image too large");
        if w.max(h).max(cw).max(ch) as usize > max_side {
            return Err(large());
        }
        for (width, height) in [(w, h), (cw, ch)] {
            let bytes = estimated_bytes(width, height, image::ColorType::Rgba8)
                .filter(|&bytes| bytes <= budget.limit())
                .ok_or_else(large)?;
            estimate = estimate.max(bytes);
        }
        reservation
            .try_resize(estimate)
            .map_err(|shortfall| LoadError::budget(path, shortfall))?;
        Ok((source, reservation))
    }

    pub(super) fn dimensions(&self) -> [f32; 2] {
        let (w, h) = (self.info.width as f32, self.info.height as f32);
        if self.orientation.to_exif() >= 5 {
            [h, w]
        } else {
            [w, h]
        }
    }

    pub(super) fn decode(self, path: &Path) -> Result<RgbaImage, LoadError> {
        let (w, h) = (self.info.width, self.info.height);
        let mut pixels = RgbaImage::new(w, h);
        // SAFETY: the live source writes at most w*h RGBA pixels into this buffer.
        let result = unsafe { pv_decode(self.handle.as_ptr(), w, h, pixels.as_mut_ptr()) };
        if result != 0 {
            return Err(LoadError::new(
                path,
                if result == 2 {
                    "HEVC decoder unavailable"
                } else {
                    "Invalid or corrupt image"
                },
            ));
        }
        if self.info.premultiplied != 0 {
            for pixel in pixels.pixels_mut() {
                let alpha = u32::from(pixel[3]);
                if (1..255).contains(&alpha) {
                    for value in &mut pixel.0[..3] {
                        *value = ((u32::from(*value) * 255 + alpha / 2) / alpha).min(255) as u8;
                    }
                }
            }
        }
        let mut image = DynamicImage::ImageRgba8(pixels);
        image.apply_orientation(self.orientation);
        Ok(image.into_rgba8())
    }
}
