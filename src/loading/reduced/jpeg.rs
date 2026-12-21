use super::{Decoded, metadata, output, pixels_bytes, unsupported, zeroed};
use crate::{
    loading::{LoadError, check_cancelled, reserve},
    memory::Budget,
};
use image::{RgbaImage, metadata::Orientation};
use std::{path::Path, sync::atomic::AtomicBool};

pub(in crate::loading) enum JpegTarget {
    Reduced,
    CheckFull,
    Thumbnail(u32),
}

pub(in crate::loading) fn jpeg(
    path: &Path,
    max_side: usize,
    budget: &Budget,
    cancelled: &AtomicBool,
    target: JpegTarget,
) -> Result<Decoded, LoadError> {
    use std::{
        ffi::{CString, c_char, c_int, c_uint, c_void},
        os::unix::ffi::OsStrExt,
        ptr::NonNull,
    };

    unsafe extern "C" {
        fn pv_jpeg_open(path: *const c_char, allowance: usize, dims: *mut u32) -> *mut c_void;
        fn pv_jpeg_exif(jpeg: *mut c_void, length: *mut usize) -> *const u8;
        fn pv_jpeg_decode(
            jpeg: *mut c_void,
            divisor: c_uint,
            allowance: usize,
            width: u32,
            height: u32,
            rgba: *mut u8,
            len: usize,
            cancelled: extern "C" fn(*const c_void) -> c_int,
            token: *const c_void,
        ) -> c_int;
        fn pv_jpeg_close(jpeg: *mut c_void);
    }

    struct Source(NonNull<c_void>);
    impl Drop for Source {
        fn drop(&mut self) {
            // SAFETY: this is the unique owner of the opaque C decoder.
            unsafe { pv_jpeg_close(self.0.as_ptr()) };
        }
    }

    extern "C" fn is_cancelled(token: *const c_void) -> c_int {
        // SAFETY: the synchronous caller passes a non-null pointer to its live flag.
        let flag = unsafe { &*token.cast::<AtomicBool>() };
        c_int::from(check_cancelled(flag).is_err())
    }

    const HEADER_ALLOWANCE: usize = 256 * 1024;
    // The fixed reserve covers the decoder wrapper, stdio and codec bootstrap,
    // including the first permanent and image pools (1,600 and 16,000 slop
    // bytes). The C adapter also charges for later allocations before asking
    // the codec for them. The 4× multiplier leaves space beyond those charges.
    let header_bytes = 4 * (HEADER_ALLOWANCE as u64) + 128 * 1024;
    let thumbnail = matches!(target, JpegTarget::Thumbnail(_));
    if thumbnail && header_bytes > budget.limit() {
        return Err(unsupported(path));
    }
    let header = reserve(path, budget, header_bytes)?;
    let c_path = CString::new(path.as_os_str().as_bytes()).map_err(|_| unsupported(path))?;
    let mut original = [0; 2];
    // SAFETY: c_path is NUL-terminated and original has space for both dimensions.
    let jpeg = unsafe { pv_jpeg_open(c_path.as_ptr(), HEADER_ALLOWANCE, original.as_mut_ptr()) };
    let jpeg = Source(NonNull::new(jpeg).ok_or_else(|| unsupported(path))?);
    let [original_width, original_height] = original;
    let bytes = std::fs::metadata(path).ok().map(|metadata| metadata.len());
    let full_fits = original_width.max(original_height) as usize <= max_side
        && bytes
            .and_then(crate::loading::jpeg_input_charge)
            .and_then(|input| input.checked_add(pixels_bytes(original_width, original_height)))
            .is_some_and(|total| total <= budget.limit());
    if matches!(target, JpegTarget::CheckFull) && full_fits {
        return Err(unsupported(path));
    }
    let mut exif_len = 0;
    // SAFETY: the context is live, and the borrowed marker remains valid until decode.
    let orientation = unsafe {
        let exif = pv_jpeg_exif(jpeg.0.as_ptr(), &mut exif_len);
        if exif.is_null() {
            None
        } else {
            Orientation::from_exif_chunk(std::slice::from_raw_parts(exif, exif_len))
        }
    }
    .unwrap_or(Orientation::NoTransforms);

    let mut last_error = unsupported(path);
    let start = match target {
        JpegTarget::Thumbnail(edge) => [8u32, 4, 2]
            .into_iter()
            .find(|&divisor| original_width.min(original_height).div_ceil(divisor) >= edge)
            .unwrap_or(1),
        _ => 2,
    };
    for divisor in [1u32, 2, 4, 8].into_iter().filter(|&d| d >= start) {
        let (width, height) = (
            original_width.div_ceil(divisor),
            original_height.div_ceil(divisor),
        );
        if width.max(height) as usize > max_side || (divisor != 1 && [width, height] == original) {
            continue;
        }
        let allowance = (256 * 1024 + u64::from(width) * 128) as usize;
        let pixels_size = pixels_bytes(width, height);
        let needed = 4 * allowance as u64 + pixels_size;
        // A small JPEG can cost less to decode normally than the streaming
        // decoder's fixed buffers. Fall back before sacrificing crop detail.
        if thumbnail && header_bytes + needed > budget.limit() {
            if full_fits {
                return Err(unsupported(path));
            }
            continue;
        }
        let mut scratch = match reserve(path, budget, needed) {
            Ok(reservation) => reservation,
            Err(error) if thumbnail => return Err(error),
            Err(error) => {
                last_error = error;
                continue;
            }
        };
        let raster = scratch.split_off(pixels_size);
        let len = (u64::from(width) * u64::from(height) * 4)
            .try_into()
            .map_err(|_| unsupported(path))?;
        let mut pixels = zeroed(path, len)?;
        // SAFETY: pixels is writable for exactly len bytes. The live decoder
        // and cancellation flag remain valid for the duration of this call.
        let decoded = unsafe {
            pv_jpeg_decode(
                jpeg.0.as_ptr(),
                divisor,
                allowance,
                width,
                height,
                pixels.as_mut_ptr(),
                len,
                is_cancelled,
                std::ptr::from_ref(cancelled).cast(),
            )
        };
        drop(jpeg);
        drop(scratch);
        drop(header);
        if decoded == 0 {
            let reason = if check_cancelled(cancelled).is_err() {
                "Decode cancelled"
            } else {
                "Invalid or unsupported reduced JPEG"
            };
            return Err(LoadError::new(path, reason));
        }
        let pixels =
            RgbaImage::from_raw(width, height, pixels).expect("reserved exact RGBA output");
        let mut metadata = metadata(path, "JPEG", original, orientation, bytes);
        if divisor == 1 {
            metadata.reduced_from = None;
        }
        return Ok((output(path, pixels, orientation)?, raster, metadata));
    }
    Err(last_error)
}
