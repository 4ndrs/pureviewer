mod metadata;
use super::{Budget, LoadError, Reservation, estimated_bytes, reserve};
use image::{DynamicImage, RgbaImage, metadata::Orientation};
use std::{
    ffi::{CString, c_char, c_void},
    io::{ErrorKind, Read},
    path::Path,
    ptr::NonNull,
};

unsafe extern "C" {
    fn pv_open(path: *const c_char, info: &mut Info) -> *mut c_void;
    fn pv_close(source: *mut c_void);
    fn pv_decode(source: *mut c_void, width: u32, height: u32, rgba: *mut u8) -> i32;
}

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

pub(super) struct Source {
    handle: NonNull<c_void>,
    info: Info,
    orientation: Orientation,
}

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
            Ok(Brand::Invalid) | Err(_) => return Err(invalid()),
        }
        let (exif, mut estimate) = metadata::inspect(&mut file, path, max_side, budget.limit())?;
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
