mod heic;
mod reduced;

use crate::memory::{Budget, Reservation};
use image::{ImageDecoder, ImageError};
use std::{
    io::ErrorKind,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

#[cfg(not(heic_decoder))]
const HEIC_DISABLED: &str =
    "HEIC support is disabled in this build. Install a build with HEIC enabled.";

#[cfg(all(not(heic_decoder), feature = "video"))]
pub(crate) use heic::check_video_for_disabled_heic;

fn heic_extension(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("heic") || ext.eq_ignore_ascii_case("heif"))
}

pub fn has_appledouble_name(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|name| name.as_encoded_bytes().starts_with(b"._"))
}

// Keep files with known extensions navigable even if corrupt or unreadable.
pub fn is_candidate(path: &Path, cancelled: &AtomicBool) -> bool {
    check_candidate(path, cancelled).unwrap_or(false)
}

pub fn check_candidate(path: &Path, cancelled: &AtomicBool) -> std::io::Result<bool> {
    if has_appledouble_name(path) {
        return Ok(false);
    }
    if crate::video::format(path).is_some()
        || (cfg!(heic_decoder) && heic_extension(path))
        || image::ImageFormat::from_path(path).is_ok_and(|format| format.reading_enabled())
    {
        return Ok(true);
    }
    detect(path, cancelled).map(|format| match format {
        Some(Format::Heic) => cfg!(heic_decoder),
        other => other.is_some(),
    })
}

enum Format {
    Apng { frames: u32, canvas: [u32; 2] },
    Image(image::ImageFormat),
    AnimatedWebP(Option<[u32; 2]>),
    NoninterlacedPng { width: u32, height: u32 },
    Heic,
}

fn format_for(path: &Path, cancelled: &AtomicBool) -> Option<Format> {
    detect(path, cancelled)
        .ok()
        .flatten()
        .or_else(|| heic_extension(path).then_some(Format::Heic))
}

fn detect(path: &Path, cancelled: &AtomicBool) -> std::io::Result<Option<Format>> {
    use std::io::{Read, Seek, SeekFrom};
    check_cancelled(cancelled)?;
    // Include the complete PNG signature and IHDR, including its CRC.
    const PROBE: usize = 33;
    let mut bytes = Vec::with_capacity(PROBE);
    let mut file = CancelableFile {
        file: std::fs::File::open(path)?,
        cancelled,
    };
    file.by_ref().take(PROBE as u64).read_to_end(&mut bytes)?;
    if let Ok(format) = image::guess_format(&bytes)
        && format.reading_enabled()
    {
        if format == image::ImageFormat::WebP
            && bytes.get(12..16) == Some(b"VP8X")
            && bytes.get(20).is_some_and(|flags| flags & 2 != 0)
        {
            return Ok(Some(Format::AnimatedWebP(
                crate::animation::animated_canvas(&bytes[12..]),
            )));
        }
        // Reuse IHDR for startup and routing. The decoder validates the
        // actual dimensions again before allocating frame buffers.
        if format == image::ImageFormat::Png && bytes.len() == PROBE {
            let width = u32::from_be_bytes(bytes[16..20].try_into().unwrap());
            let height = u32::from_be_bytes(bytes[20..24].try_into().unwrap());
            if let Ok(Some(frames)) = animation_frame_count(file) {
                return Ok(Some(Format::Apng {
                    frames,
                    canvas: [width, height],
                }));
            }
            if bytes[28] == 0 {
                return Ok(Some(Format::NoninterlacedPng { width, height }));
            }
        }
        return Ok(Some(Format::Image(format)));
    }
    if bytes.get(4..8) == Some(b"ftyp") {
        file.seek(SeekFrom::Start(0))?;
        if heic::check_brand(&mut file)? == heic::Brand::Heic {
            return Ok(Some(Format::Heic));
        }
    }
    Ok(None)
}

#[cfg(test)]
pub(crate) const BUDGET: u64 =
    pureviewer::preferences::DEFAULT_MEMORY_BUDGET_MIB * pureviewer::preferences::MIB;

#[cfg(test)]
fn fits_budget(width: u32, height: u32, color: image::ColorType) -> bool {
    estimated_bytes(width, height, color).is_some_and(|bytes| bytes <= BUDGET)
}

fn estimated_bytes(width: u32, height: u32, color: image::ColorType) -> Option<u64> {
    // Allow at least 8 bytes for decoded samples, plus RGBA and texture storage.
    let bytes_per_pixel = u64::from(color.bytes_per_pixel()).max(8) + 8;
    (u64::from(width) * u64::from(height)).checked_mul(bytes_per_pixel)
}

#[derive(Debug)]
pub struct LoadError {
    pub absolute_path: Option<PathBuf>,
    pub filename: String,
    pub reason: &'static str,
    pub budget_shortfall: Option<u64>,
    pub(crate) hard_limit: bool,
}

impl LoadError {
    pub fn new(path: &Path, reason: &'static str) -> Self {
        LoadError {
            absolute_path: std::path::absolute(path).ok(),
            filename: path
                .file_name()
                .unwrap_or(path.as_os_str())
                .to_string_lossy()
                .into_owned(),
            reason,
            budget_shortfall: None,
            hard_limit: false,
        }
    }

    pub(crate) fn too_large(path: &Path) -> Self {
        Self {
            hard_limit: true,
            ..Self::new(path, "Image too large")
        }
    }

    pub fn budget(path: &Path, shortfall: u64) -> Self {
        Self {
            budget_shortfall: Some(shortfall),
            ..Self::new(path, "Image memory budget in use")
        }
    }
}

struct CancelableFile<'a> {
    file: std::fs::File,
    cancelled: &'a AtomicBool,
}

fn check_cancelled(cancelled: &AtomicBool) -> std::io::Result<()> {
    if cancelled.load(Ordering::Relaxed) {
        return Err(std::io::Error::other("Decode cancelled"));
    }
    Ok(())
}

impl std::io::Read for CancelableFile<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        check_cancelled(self.cancelled)?;
        #[cfg(test)]
        crate::gallery_tests::performance::READS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.file.read(buf)
    }
}

impl std::io::Seek for CancelableFile<'_> {
    fn seek(&mut self, pos: std::io::SeekFrom) -> std::io::Result<u64> {
        check_cancelled(self.cancelled)?;
        self.file.seek(pos)
    }
}

// Keep compressed JPEG buffering within the opened file's charged length,
// even if another process extends the file during the read.
struct ChargedInput<R> {
    inner: R,
    limit: Option<u64>,
    remaining: u64,
}

impl<R: std::io::Read> std::io::Read for ChargedInput<R> {
    fn read(&mut self, incoming: &mut [u8]) -> std::io::Result<usize> {
        if self.limit.is_none() {
            return self.inner.read(incoming);
        }
        let count = self.remaining.min(incoming.len() as u64) as usize;
        let got = self.inner.read(&mut incoming[..count])?;
        self.remaining -= got as u64;
        Ok(got)
    }

    fn read_to_end(&mut self, buffer: &mut Vec<u8>) -> std::io::Result<usize> {
        if self.limit.is_none() {
            return self.inner.read_to_end(buffer);
        }
        let size = usize::try_from(self.remaining).map_err(|_| std::io::ErrorKind::OutOfMemory)?;
        let start = buffer.len();
        let end = start
            .checked_add(size)
            .ok_or(std::io::ErrorKind::OutOfMemory)?;
        buffer
            .try_reserve_exact(size)
            .map_err(|_| std::io::ErrorKind::OutOfMemory)?;
        buffer.resize(end, 0);
        if let Err(error) = self.read_exact(&mut buffer[start..]) {
            buffer.truncate(start);
            return Err(error);
        }
        Ok(size)
    }
}

impl<R: std::io::Seek> std::io::Seek for ChargedInput<R> {
    fn seek(&mut self, pos: std::io::SeekFrom) -> std::io::Result<u64> {
        let position = self.inner.seek(pos)?;
        if let Some(limit) = self.limit {
            self.remaining = limit.saturating_sub(position);
        }
        Ok(position)
    }
}

const INPUT_BUFFER: usize = 8192;

fn jpeg_input_charge(len: u64) -> Option<u64> {
    len.checked_mul(2)
        .and_then(|bytes| bytes.checked_add(INPUT_BUFFER as u64))
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct SourceVersion {
    device: u64,
    inode: u64,
    length: u64,
    modified: (i64, i64),
    changed: (i64, i64),
}
impl SourceVersion {
    pub fn read(path: &Path) -> Option<Self> {
        Self::from_metadata(&path.metadata().ok()?)
    }

    pub fn from_metadata(m: &std::fs::Metadata) -> Option<Self> {
        use std::os::unix::fs::MetadataExt;
        m.is_file().then(|| Self {
            device: m.dev(),
            inode: m.ino(),
            length: m.len(),
            modified: (m.mtime(), m.mtime_nsec()),
            changed: (m.ctime(), m.ctime_nsec()),
        })
    }

    pub(crate) fn modified_local(self) -> Option<String> {
        let seconds = libc::time_t::try_from(self.modified.0).ok()?;
        let mut local = std::mem::MaybeUninit::uninit();
        // SAFETY: localtime_r writes to our private tm buffer and initializes
        // it on success. A timestamp outside the platform range returns null.
        let local = unsafe {
            if libc::localtime_r(&seconds, local.as_mut_ptr()).is_null() {
                return None;
            }
            local.assume_init()
        };
        let year = local.tm_year.checked_add(1900)?;
        Some(format!(
            "{year:04}-{:02}-{:02} {:02}:{:02}:{:02}",
            local.tm_mon + 1,
            local.tm_mday,
            local.tm_hour,
            local.tm_min,
            local.tm_sec
        ))
    }
}

#[derive(Default)]
pub struct ImageMetadata {
    pub version: Option<SourceVersion>,
    pub modified_local: Option<String>,
    pub animation: Option<crate::animation::Animation>,
    pub absolute_path: Option<PathBuf>,
    pub format: Option<&'static str>,
    pub bytes: Option<u64>,
    pub reduced_from: Option<[u32; 2]>,
}

struct OpenImage<D> {
    decoder: D,
    orientation: image::metadata::Orientation,
    estimate: u64,
    input_reservation: Option<Reservation>,
    metadata: ImageMetadata,
}

fn open<'reader, R: std::io::Read + std::io::Seek + 'reader>(
    path: &Path,
    format: Option<image::ImageFormat>,
    max_side: usize,
    budget: &Budget,
    pixel_request: Option<&LoadMode>,
    cancelled: &AtomicBool,
    read_file: impl Fn(std::fs::File) -> R,
) -> Result<OpenImage<impl ImageDecoder + 'reader>, LoadError> {
    let check = || check_cancelled(cancelled).map_err(|_| LoadError::new(path, "Decode cancelled"));
    let file = std::fs::File::open(path).map_err(|error| decode_error(path, error.into()))?;
    check()?;
    let format = format.or_else(|| image::ImageFormat::from_path(path).ok());
    // The JPEG decoder buffers the compressed input during construction.
    let (input_reservation, bytes) = if format == Some(image::ImageFormat::Jpeg) {
        let len = file
            .metadata()
            .map_err(|error| decode_error(path, error.into()))?
            .len();
        check()?;
        // A sizing probe can follow an extended EXIF header, but may never
        // buffer a whole large JPEG merely because its first 8 KiB are inconclusive.
        let len = if pixel_request.is_none() {
            len.min(256 * 1024)
        } else {
            len
        };
        let bytes = jpeg_input_charge(len)
            .filter(|&bytes| bytes <= budget.limit())
            .ok_or_else(|| LoadError::too_large(path))?;
        (Some(reserve(path, budget, bytes)?), Some(len))
    } else {
        (None, file.metadata().ok().map(|metadata| metadata.len()))
    };
    let limit = bytes.filter(|_| format == Some(image::ImageFormat::Jpeg));
    let mut input = std::io::BufReader::with_capacity(
        INPUT_BUFFER,
        ChargedInput {
            inner: read_file(file),
            limit,
            remaining: limit.unwrap_or_default(),
        },
    );
    let compressed = input_reservation.as_ref().map_or(0, Reservation::bytes);
    let admitted_pixels = |width, height, color| {
        estimated_bytes(width, height, color)
            .filter(|&bytes| {
                bytes
                    .checked_add(compressed)
                    .is_some_and(|total| total <= budget.limit())
            })
            .ok_or_else(|| LoadError::too_large(path))
    };
    // The full decoder buffers its entire input. Try its header parser on
    // just the charged reader buffer first. Leave those bytes in place for
    // ordinary opens, including headers too long to recognize here.
    if matches!(pixel_request, None | Some(LoadMode::Foreground))
        && limit.is_some_and(|len| len > INPUT_BUFFER as u64)
    {
        use std::io::BufRead as _;
        let prefix = loop {
            match input.fill_buf() {
                Ok(bytes) => break bytes,
                Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                Err(error) => return Err(decode_error(path, error.into())),
            }
        };
        check()?;
        if let Ok(header) = image::codecs::jpeg::JpegDecoder::new(std::io::Cursor::new(prefix)) {
            let (width, height) = header.dimensions();
            if width.max(height) as usize > max_side {
                return Err(LoadError::too_large(path));
            }
            admitted_pixels(width, height, header.color_type())?;
            if pixel_request.is_none() {
                // Startup sizing uses this same header parser for dimensions
                // and EXIF. Expose only the already validated buffer to it.
                input.get_mut().remaining = 0;
            }
        }
    }
    let png_scratch = if format == Some(image::ImageFormat::Png) {
        use std::io::Read as _;
        let mut header = [0; 33];
        input.read_exact(&mut header).map_err(|error| {
            if error.kind() == ErrorKind::UnexpectedEof {
                LoadError::new(path, "Invalid or corrupt image")
            } else {
                decode_error(path, error.into())
            }
        })?;
        input
            .seek_relative(-33)
            .map_err(|error| decode_error(path, error.into()))?;
        let mut header_decoder = png::Decoder::new(std::io::Cursor::new(header));
        let info = header_decoder
            .read_header_info()
            .map_err(|_| LoadError::new(path, "Invalid or corrupt image"))?;
        let (width, height) = (info.width, info.height);
        let output = estimated_bytes(width, height, image::ColorType::Rgba8)
            .ok_or_else(|| LoadError::too_large(path))?;
        let (scratch, codec) = reduced::png_scratch(width);
        if width.max(height) as usize > max_side
            || output
                .checked_add(scratch)
                .is_none_or(|total| total > budget.limit())
        {
            return Err(LoadError::too_large(path));
        }
        Some((reserve(path, budget, scratch)?, codec))
    } else {
        None
    };
    check()?;
    let mut reader = image::ImageReader::new(input);
    if let Some(format) = format {
        reader.set_format(format);
    }
    let side = u32::try_from(max_side).unwrap_or(u32::MAX);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(side);
    limits.max_image_height = Some(side);
    limits.max_alloc = Some(budget.limit());
    let mut setup_limits = limits.clone();
    if let Some((_, codec)) = &png_scratch {
        setup_limits.max_alloc = Some(*codec as u64);
    }
    reader.limits(setup_limits);
    let mut decoder = reader
        .into_decoder()
        .map_err(|error| decode_error(path, error))?;
    let (width, height) = decoder.dimensions();
    let estimate = admitted_pixels(width, height, decoder.color_type())?;
    limits
        .reserve(decoder.total_bytes())
        .map_err(|error| decode_error(path, error))?;
    decoder
        .set_limits(limits)
        .map_err(|error| decode_error(path, error))?;
    let orientation = decoder
        .orientation()
        .unwrap_or(image::metadata::Orientation::NoTransforms);
    let format = format.and_then(|format| match format {
        image::ImageFormat::Jpeg => Some("JPEG"),
        image::ImageFormat::Png => Some("PNG"),
        image::ImageFormat::WebP => Some("WebP"),
        image::ImageFormat::Bmp => Some("BMP"),
        image::ImageFormat::Tiff => Some("TIFF"),
        image::ImageFormat::Ico => Some("ICO"),
        image::ImageFormat::Gif => Some("GIF"),
        _ => None,
    });
    Ok(OpenImage {
        decoder,
        orientation,
        estimate,
        input_reservation: input_reservation
            .or_else(|| png_scratch.map(|(reservation, _)| reservation)),
        metadata: ImageMetadata {
            version: None,
            modified_local: None,
            absolute_path: std::path::absolute(path).ok(),
            format,
            bytes,
            animation: None,
            reduced_from: None,
        },
    })
}

#[cfg(test)]
pub fn display_dimensions(path: &Path, budget: &Budget) -> Option<[f32; 2]> {
    probe_dimensions(path, budget, &AtomicBool::new(false))
}

pub fn probe_dimensions(path: &Path, budget: &Budget, cancelled: &AtomicBool) -> Option<[f32; 2]> {
    use image::metadata::Orientation::*;
    if cancelled.load(Ordering::Relaxed) || !path.is_file() {
        return None;
    }
    check_cancelled(cancelled).ok()?;
    let format = match format_for(path, cancelled) {
        // APNG playback uses the encoded canvas even when eXIf requests rotation.
        Some(Format::Apng { canvas, .. }) => return Some(canvas.map(|side| side as f32)),
        // Use the playback canvas directly. The still decoder would scan every
        // frame and apply EXIF orientation that playback does not use.
        Some(Format::AnimatedWebP(canvas)) => return Some(canvas?.map(|side| side as f32)),
        Some(Format::NoninterlacedPng { .. }) => Some(image::ImageFormat::Png),
        Some(Format::Image(format)) => Some(format),
        None => None,
        #[cfg(not(heic_decoder))]
        Some(Format::Heic) => return None,
        #[cfg(heic_decoder)]
        Some(Format::Heic) => {
            return Some(
                heic::Source::open(path, usize::MAX, budget, cancelled)
                    .ok()?
                    .0
                    .dimensions(),
            );
        }
    };
    check_cancelled(cancelled).ok()?;
    let source = open(path, format, usize::MAX, budget, None, cancelled, |file| {
        CancelableFile { file, cancelled }
    })
    .ok()?;
    let (width, height) = source.decoder.dimensions();
    let dimensions = match source.orientation {
        Rotate90 | Rotate270 | Rotate90FlipH | Rotate270FlipH => [height, width],
        _ => [width, height],
    };
    Some(dimensions.map(|side| side as f32))
}

#[cfg(test)]
pub fn load(path: &Path, max_side: usize) -> Result<image::RgbaImage, LoadError> {
    load_reserved(path, max_side, &Budget::new(BUDGET)).map(|(pixels, _, _)| pixels)
}

#[cfg(test)]
fn load_reserved(
    path: &Path,
    max_side: usize,
    budget: &Budget,
) -> Result<(image::RgbaImage, Reservation, ImageMetadata), LoadError> {
    load_foreground(path, max_side, budget, &AtomicBool::new(false))
}

enum LoadMode {
    Foreground,
    Background,
    Thumbnail(u32),
}

pub fn load_foreground(
    path: &Path,
    max_side: usize,
    budget: &Budget,
    cancelled: &AtomicBool,
) -> Result<(image::RgbaImage, Reservation, ImageMetadata), LoadError> {
    // The full decoder uses the plain File fast path. Reduced decoding
    // observes the cancellation flag while reading PNG and producing rows.
    load_with_reader(
        path,
        max_side,
        budget,
        cancelled,
        LoadMode::Foreground,
        std::convert::identity,
    )
}

pub fn load_cancelable(
    path: &Path,
    max_side: usize,
    budget: &Budget,
    cancelled: &AtomicBool,
) -> Result<(image::RgbaImage, Reservation, ImageMetadata), LoadError> {
    load_with_reader(
        path,
        max_side,
        budget,
        cancelled,
        LoadMode::Background,
        |file| CancelableFile { file, cancelled },
    )
}

/// Return oriented pixels with enough detail for a square center crop when possible.
pub fn load_thumbnail(
    path: &Path,
    edge: u32,
    max_side: usize,
    budget: &Budget,
    cancelled: &AtomicBool,
) -> Result<(image::RgbaImage, Reservation, ImageMetadata), LoadError> {
    if let Some(format) = crate::video::format(path) {
        let version = SourceVersion::read(path);
        let side = (edge as usize * 2).min(max_side).min(512);
        let hold = reserve(path, budget, 8 * (side as u64).pow(2))?;
        let image = crate::video::poster(path, format, side, cancelled)
            .map_err(|why| LoadError::new(path, why))?;
        return Ok((
            image,
            hold,
            ImageMetadata {
                version,
                ..Default::default()
            },
        ));
    }
    load_with_reader(
        path,
        max_side,
        budget,
        cancelled,
        LoadMode::Thumbnail(edge),
        |file| CancelableFile { file, cancelled },
    )
}

// acTL must precede IDAT. Skip chunk payloads without allocating or
// scanning image data. The decoder validates the header before allocation.
fn animation_frame_count(file: CancelableFile<'_>) -> std::io::Result<Option<u32>> {
    use std::io::{BufReader, Read};
    let cancelled = file.cancelled;
    let mut reader = BufReader::new(file);
    loop {
        check_cancelled(cancelled)?;
        let mut header = [0; 8];
        reader.read_exact(&mut header)?;
        match &header[4..] {
            b"acTL" => {
                let mut count = [0; 4];
                reader.read_exact(&mut count)?;
                return Ok(Some(u32::from_be_bytes(count)));
            }
            b"IDAT" | b"IEND" => return Ok(None),
            _ => {
                let len = u32::from_be_bytes(header[..4].try_into().unwrap());
                reader.seek_relative(i64::from(len) + 4)?;
            }
        }
    }
}

fn load_animation(
    path: &Path,
    max_side: usize,
    budget: &Budget,
    cancelled: &AtomicBool,
    format: crate::animation::Format,
) -> Result<(image::RgbaImage, Reservation, ImageMetadata), LoadError> {
    let check = || check_cancelled(cancelled).map_err(|_| LoadError::new(path, "Decode cancelled"));
    use crate::animation::{Failure, first};
    let file =
        std::fs::File::open(path).map_err(|_| LoadError::new(path, "Could not open image"))?;
    let bytes = file.metadata().ok().map(|m| m.len());
    let (pixels, hold, animation) =
        first(format, CancelableFile { file, cancelled }, max_side, budget).map_err(|error| {
            match error {
                Failure::Large => LoadError::too_large(path),
                Failure::Busy(bytes) => LoadError::budget(path, bytes),
                Failure::Invalid => LoadError::new(
                    path,
                    match format {
                        crate::animation::Format::Apng { .. } => "Invalid APNG data",
                        crate::animation::Format::Gif => "Invalid GIF data",
                        crate::animation::Format::WebP => "Invalid WebP data",
                    },
                ),
            }
        })?;
    check()?;
    Ok((
        pixels,
        hold,
        ImageMetadata {
            version: None,
            modified_local: None,
            animation,
            absolute_path: std::path::absolute(path).ok(),
            format: Some(format.name()),
            bytes,
            reduced_from: None,
        },
    ))
}

fn load_with_reader<R: std::io::Read + std::io::Seek>(
    path: &Path,
    max_side: usize,
    budget: &Budget,
    cancelled: &AtomicBool,
    mode: LoadMode,
    read_file: impl Fn(std::fs::File) -> R,
) -> Result<(image::RgbaImage, Reservation, ImageMetadata), LoadError> {
    // Capture on the decoder thread, including reduced images and thumbnails.
    let before = SourceVersion::read(path);
    let thumbnail = matches!(mode, LoadMode::Thumbnail(_));
    let (pixels, hold, mut metadata) =
        decode_with_reader(path, max_side, budget, cancelled, mode, read_file)?;
    metadata.version = before.filter(|stamp| Some(*stamp) == SourceVersion::read(path));
    if !thumbnail {
        metadata.modified_local = metadata.version.and_then(SourceVersion::modified_local);
    }
    Ok((pixels, hold, metadata))
}

fn decode_with_reader<R: std::io::Read + std::io::Seek>(
    path: &Path,
    max_side: usize,
    budget: &Budget,
    cancelled: &AtomicBool,
    mode: LoadMode,
    read_file: impl Fn(std::fs::File) -> R,
) -> Result<(image::RgbaImage, Reservation, ImageMetadata), LoadError> {
    let check = || check_cancelled(cancelled).map_err(|_| LoadError::new(path, "Decode cancelled"));
    check()?;
    let detected = format_for(path, cancelled);
    check()?;
    let format = match detected {
        Some(Format::Apng { frames, canvas }) => {
            if canvas.iter().any(|&side| side as usize > max_side) {
                return Err(LoadError::too_large(path));
            }
            return load_animation(
                path,
                max_side,
                budget,
                cancelled,
                crate::animation::Format::Apng { frames },
            );
        }
        Some(Format::NoninterlacedPng { width, height }) => {
            if let LoadMode::Thumbnail(edge) = mode {
                // Keep the normal fast path for small images and modest
                // resizes. Stream larger reductions and oversized sources.
                let (scratch, _) = reduced::png_scratch(width);
                let full = estimated_bytes(width, height, image::ColorType::Rgba8)
                    .and_then(|bytes| bytes.checked_add(scratch));
                if width.max(height) as usize > max_side
                    || full.is_none_or(|bytes| bytes > budget.limit())
                    || (u64::from(width) * u64::from(height) >= 1024 * 1024
                        && width.min(height) / 2 >= edge)
                {
                    match reduced::png(path, max_side, budget, cancelled, Some(edge)) {
                        // Fall back to the full decoder when reduction is unavailable.
                        Err(error) if error.hard_limit => check()?,
                        result => return result,
                    }
                }
            }
            Some(image::ImageFormat::Png)
        }
        Some(Format::AnimatedWebP(None)) => return Err(LoadError::new(path, "Invalid WebP data")),
        Some(Format::AnimatedWebP(Some(_))) => {
            return load_animation(
                path,
                max_side,
                budget,
                cancelled,
                crate::animation::Format::WebP,
            );
        }
        Some(Format::Image(image::ImageFormat::Gif)) => {
            return load_animation(
                path,
                max_side,
                budget,
                cancelled,
                crate::animation::Format::Gif,
            );
        }
        Some(Format::Image(format)) => Some(format),
        None => None,
        #[cfg(not(heic_decoder))]
        Some(Format::Heic) => {
            heic::inspect(path, usize::MAX, u64::MAX, cancelled)?;
            return Err(LoadError::new(path, HEIC_DISABLED));
        }
        #[cfg(heic_decoder)]
        Some(Format::Heic) => {
            let (source, reservation) = heic::Source::open(path, max_side, budget, cancelled)?;
            check()?;
            let pixels = source.decode(path)?;
            let bytes = std::fs::metadata(path).ok().map(|metadata| metadata.len());
            check()?;
            return Ok((
                pixels,
                reservation,
                ImageMetadata {
                    version: None,
                    modified_local: None,
                    absolute_path: std::path::absolute(path).ok(),
                    format: Some("HEIC"),
                    bytes,
                    animation: None,
                    reduced_from: None,
                },
            ));
        }
    };
    #[cfg(unix)]
    if let LoadMode::Thumbnail(edge) = mode
        && format == Some(image::ImageFormat::Jpeg)
    {
        // The full decoder buffers the entire compressed file, so try scaled
        // decoding immediately. Multiscan and CMYK headers need the full path.
        match reduced::jpeg(
            path,
            max_side,
            budget,
            cancelled,
            reduced::JpegTarget::Thumbnail(edge),
        ) {
            Err(error) if error.hard_limit => check()?,
            result => return result,
        }
    }
    let source = match open(
        path,
        format,
        max_side,
        budget,
        Some(&mode),
        cancelled,
        &read_file,
    ) {
        Ok(source) => source,
        #[cfg(unix)]
        Err(error)
            if matches!(mode, LoadMode::Foreground)
                && format == Some(image::ImageFormat::Jpeg)
                && (error.hard_limit || error.budget_shortfall.is_some()) =>
        {
            check()?;
            let target = if error.hard_limit {
                reduced::JpegTarget::Reduced
            } else {
                reduced::JpegTarget::CheckFull
            };
            return reduced::jpeg(path, max_side, budget, cancelled, target).map_err(|fallback| {
                if error.budget_shortfall.is_some() && fallback.hard_limit {
                    error
                } else {
                    fallback
                }
            });
        }
        Err(error)
            if matches!(mode, LoadMode::Foreground)
                && error.hard_limit
                && format == Some(image::ImageFormat::Png) =>
        {
            check()?;
            return reduced::png(path, max_side, budget, cancelled, None);
        }
        Err(error) => return Err(error),
    };
    check()?;
    let reservation = reserve(path, budget, source.estimate)?;
    let pixels = image::DynamicImage::from_decoder(source.decoder)
        .map_err(|error| decode_error(path, error))?
        .into_rgba8();
    drop(source.input_reservation);
    check()?;
    let mut image = image::DynamicImage::ImageRgba8(pixels);
    image.apply_orientation(source.orientation);
    Ok((image.into_rgba8(), reservation, source.metadata))
}

fn reserve(path: &Path, budget: &Budget, estimate: u64) -> Result<Reservation, LoadError> {
    budget
        .try_reserve(estimate)
        .map_err(|shortfall| LoadError::budget(path, shortfall))
}

fn decode_error(path: &Path, error: ImageError) -> LoadError {
    let reason = match error {
        ImageError::IoError(e) if e.kind() == ErrorKind::NotFound => "File not found",
        ImageError::IoError(e) if e.kind() == ErrorKind::PermissionDenied => "Permission denied",
        ImageError::Limits(_) => return LoadError::too_large(path),
        ImageError::Unsupported(_) => "Unsupported image format",
        ImageError::Decoding(_) => "Invalid or corrupt image",
        _ => "Could not read image",
    };
    LoadError::new(path, reason)
}

#[test]
fn an_oversized_png_loads_within_the_texture_limit() {
    let path = Path::new("tests/images/red.png");
    let budget = Budget::new(BUDGET);
    let (full, _, full_metadata) = load_reserved(path, 4, &budget).unwrap();
    assert_eq!(full.dimensions(), (4, 4));
    assert_eq!(full_metadata.reduced_from, None);
    let (pixels, _, metadata) = load_reserved(path, 2, &budget).unwrap();
    assert_eq!(pixels.dimensions(), (2, 2));
    assert_eq!(metadata.reduced_from, Some([4, 4]));
    assert_eq!(pixels.get_pixel(1, 1).0, [255, 0, 0, 255]);
}

#[test]
fn reduced_png_keeps_exif_orientation_and_oriented_source_dimensions() {
    let path = Path::new("tests/images/corners-rotate.png");
    let (pixels, _, metadata) = load_reserved(path, 2, &Budget::new(BUDGET)).unwrap();
    assert_eq!(pixels.dimensions(), (1, 2));
    assert_eq!(metadata.reduced_from, Some([2, 3]));
    assert_eq!(pixels.get_pixel(0, 0)[0], 40);
    assert_eq!(pixels.get_pixel(0, 1)[0], 60);
}

#[test]
fn reduced_decode_respects_a_budget_too_small_for_codec_buffers() {
    let budget = Budget::new(1 << 20);
    for filename in ["tests/images/red.jpg", "tests/images/red.png"] {
        let path = Path::new(filename);
        let error = load_reserved(path, 2, &budget).err().unwrap();
        assert!(error.budget_shortfall.is_some(), "{filename}: {error:?}");
        assert!(budget.try_reserve(budget.limit()).is_ok());
    }
}

#[test]
fn an_oversized_jpeg_decodes_scaled_to_the_texture_limit() {
    let path = Path::new("tests/images/red.jpg");
    let (pixels, _, metadata) = load_reserved(path, 2, &Budget::new(BUDGET)).unwrap();
    assert_eq!(pixels.dimensions(), (2, 2));
    assert_eq!(metadata.reduced_from, Some([4, 4]));
    let [red, green, blue, alpha] = pixels.get_pixel(1, 1).0;
    assert!(red > 240 && green < 15 && blue < 15 && alpha == 255);
}

#[test]
fn jpeg_input_read_stops_at_the_charged_capture_length() {
    use std::io::{Cursor, Read as _};
    let mut src = ChargedInput {
        inner: Cursor::new(b"original appended"),
        limit: Some(8),
        remaining: 8,
    };
    let mut bytes = vec![];
    assert_eq!(src.read_to_end(&mut bytes).unwrap(), 8);
    assert_eq!(bytes, b"original");
    assert_eq!(src.read_to_end(&mut bytes).unwrap(), 0);
}

#[cfg(unix)]
#[test]
fn foreground_reduced_jpeg_reads_only_a_header_before_scaled_decode() {
    use std::{
        cell::Cell,
        fs::File,
        io::{Read, Seek, SeekFrom},
    };

    struct Counted<'a>(File, &'a Cell<usize>, &'a Cell<Option<ErrorKind>>);
    impl Read for Counted<'_> {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            if let Some(kind) = self.2.take() {
                return Err(kind.into());
            }
            let count = self.0.read(buf)?;
            self.1.set(self.1.get() + count);
            Ok(count)
        }
    }
    impl Seek for Counted<'_> {
        fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
            self.0.seek(pos)
        }
    }

    let fixture = tempfile::Builder::new().suffix(".jpg").tempfile().unwrap();
    let path = fixture.path();
    image::RgbImage::from_fn(800, 600, |x, y| {
        image::Rgb([(x * y) as u8, (x ^ y) as u8, (x + y) as u8])
    })
    .save(path)
    .unwrap();
    let len = fixture.as_file().metadata().unwrap().len();
    assert!(len > 128 * 1024);
    let read = Cell::new(0);
    let failure = Cell::new(None);
    let load = |side, budget: &Budget| {
        read.set(0);
        load_with_reader(
            path,
            side,
            budget,
            &AtomicBool::new(false),
            LoadMode::Foreground,
            |file| Counted(file, &read, &failure),
        )
    };
    let full = 800 * 600 * 16 + 2 * len + 8192;
    failure.set(Some(ErrorKind::PermissionDenied));
    assert_eq!(
        load(799, &Budget::new(full)).err().unwrap().reason,
        "Permission denied"
    );
    failure.set(Some(ErrorKind::Interrupted));
    for (side, limit) in [(799, full), (800, full - 1)] {
        let (pixels, _, metadata) = load(side, &Budget::new(limit)).unwrap();
        assert_eq!(pixels.dimensions(), (400, 300));
        assert_eq!(metadata.bytes, Some(len));
        assert!(
            read.get() <= 8192,
            "read {} bytes before scaled decode",
            read.get()
        );
    }
    let budget = Budget::new(full);
    let competing = budget.reserve(1).unwrap();
    let error = load(800, &budget).err().unwrap();
    assert_eq!(error.budget_shortfall, Some(1));
    drop(competing);
    let (pixels, _, metadata) = load(800, &budget).unwrap();
    assert_eq!(pixels.dimensions(), (800, 600));
    assert_eq!(metadata.reduced_from, None);
    assert_eq!(read.get() as u64, len);
    read.set(0);
    let source = open(
        path,
        Some(image::ImageFormat::Jpeg),
        usize::MAX,
        &budget,
        None,
        &AtomicBool::new(false),
        |file| Counted(file, &read, &failure),
    )
    .unwrap();
    assert_eq!(source.decoder.dimensions(), (800, 600));
    assert!(
        read.get() <= 8192,
        "startup sizing read {} bytes",
        read.get()
    );
}

#[test]
fn jpeg_reduces_when_the_file_and_full_pixels_exceed_the_budget_together() {
    let fixture = tempfile::Builder::new().suffix(".jpg").tempfile().unwrap();
    let path = fixture.path();
    image::RgbImage::from_pixel(640, 320, image::Rgb([200, 30, 50]))
        .save(path)
        .unwrap();
    // Trailing bytes are legal after JPEG's EOI but the full decoder keeps them.
    fixture.as_file().set_len(600_000).unwrap();
    let budget = Budget::new(4 << 20);
    assert!(estimated_bytes(640, 320, image::ColorType::Rgb8).unwrap() < budget.limit());
    assert!(fixture.as_file().metadata().unwrap().len() * 2 < budget.limit());
    let (pixels, _, metadata) = load_reserved(path, 8192, &budget).unwrap();
    assert_eq!(pixels.dimensions(), (320, 160));
    assert_eq!(metadata.reduced_from, Some([640, 320]));
}

#[test]
fn speculative_capacity_does_not_create_a_reduced_image() {
    let path = Path::new("tests/images/red.jpg");
    let budget = Budget::new(BUDGET);
    let error = load_cancelable(path, 2, &budget, &AtomicBool::new(false))
        .err()
        .unwrap();
    assert_eq!(error.reason, "Image too large");
    let (_, _, metadata) = load_reserved(path, 2, &budget).unwrap();
    assert_eq!(metadata.reduced_from, Some([4, 4]));
}

#[test]
fn reduced_jpeg_and_png_reject_truncated_pixels() {
    for (name, data) in [
        (
            "red.jpg",
            include_bytes!("../tests/images/red.jpg").as_slice(),
        ),
        (
            "red.png",
            include_bytes!("../tests/images/red.png").as_slice(),
        ),
    ] {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join(name);
        std::fs::write(&path, &data[..data.len() - 13]).unwrap();
        assert!(load(&path, 2).is_err(), "{name}");
    }
}

#[test]
fn budget_limited_png_reduces_at_full_texture_capacity() {
    let fixture = tempfile::Builder::new().suffix(".png").tempfile().unwrap();
    let path = fixture.path();
    image::RgbaImage::from_pixel(800, 200, image::Rgba([90, 60, 200, 127]))
        .save(path)
        .unwrap();
    let (pixels, reservation, metadata) = load_reserved(path, 8192, &Budget::new(2 << 20)).unwrap();
    assert_eq!(metadata.reduced_from, Some([800, 200]));
    assert_eq!(pixels.width(), 4 * pixels.height());
    assert!(pixels.width() < 800);
    assert_eq!(pixels.get_pixel(0, 0).0, [90, 60, 200, 127]);
    assert!(reservation.bytes() <= 2 << 20);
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
    let path = Path::new("tests/images/red.bmp");
    assert!(load(path, 4).is_ok());
    let error = load(path, 3).unwrap_err();
    assert_eq!(error.filename, "red.bmp");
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

#[cfg(heic_decoder)]
#[test]
fn decodes_primary_heic_still_at_its_display_size() {
    let path = Path::new("tests/heic/split.heic");
    let image = load(path, 96).unwrap();
    assert_eq!(image.dimensions(), (96, 64));
    assert!(image.get_pixel(8, 8)[0] > 220);
    assert!(image.get_pixel(80, 8)[2] > 220);
    assert_eq!(
        display_dimensions(path, &Budget::new(BUDGET)),
        Some([96., 64.])
    );
}

#[cfg(heic_decoder)]
#[test]
fn rejects_heic_above_the_texture_limit() {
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
}

#[test]
fn rejects_malformed_heic_even_without_a_decoder() {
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

#[cfg(heic_decoder)]
#[test]
fn heic_orientation_is_applied_once_and_alpha_is_straight() {
    for name in ["portrait.heic", "exif.heic", "other-transform.heic"] {
        let path = Path::new("tests/heic").join(name);
        let image = load(&path, 8192).unwrap();
        assert_eq!(image.dimensions(), (64, 96), "{name}");
        assert_eq!(
            display_dimensions(&path, &Budget::new(BUDGET)),
            Some([64., 96.])
        );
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

#[cfg(heic_decoder)]
#[test]
fn heic_primary_can_follow_another_still() {
    let image = load(Path::new("tests/heic/primary.heic"), 8192).unwrap();
    assert!(image.get_pixel(8, 8)[0] > 220);
    assert!(image.get_pixel(80, 8)[2] > 220);
}

#[test]
fn decoded_results_hold_shared_capacity_until_they_are_dropped() {
    let path = Path::new("tests/images/red.bmp");
    let budget = crate::memory::Budget::new(4 * 4 * 16);
    let image = load_reserved(path, 8192, &budget).unwrap();
    let error = std::thread::scope(|scope| {
        scope
            .spawn(|| load_reserved(path, 8192, &budget).err().unwrap())
            .join()
            .unwrap()
    });
    assert_eq!(error.reason, "Image memory budget in use");
    drop(image);
    assert!(load_reserved(path, 8192, &budget).is_ok());
}

#[test]
fn loaded_metadata_reports_content_format_and_size_for_a_misleading_name() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("photo é.jpg");
    let png = include_bytes!("../tests/images/red.png");
    std::fs::write(&path, png).unwrap();
    let (_, _, source) = load_reserved(&path, 8192, &Budget::new(BUDGET)).unwrap();
    assert_eq!(source.format, Some("PNG"));
    assert_eq!(source.bytes, Some(png.len() as u64));

    let relative = Path::new("tests/images/red.png");
    let (_, _, source) = load_reserved(relative, 8192, &Budget::new(BUDGET)).unwrap();
    assert_eq!(
        source.absolute_path.unwrap(),
        std::env::current_dir().unwrap().join(relative)
    );
}

#[cfg(all(test, unix))]
pub(crate) fn rotated_jpeg() -> tempfile::NamedTempFile {
    use image::ImageEncoder as _;
    let fixture = tempfile::Builder::new().suffix(".jpg").tempfile().unwrap();
    let exif = image::ImageReader::open("tests/images/corners-rotate.png")
        .unwrap()
        .into_decoder()
        .unwrap()
        .exif_metadata()
        .unwrap()
        .unwrap();
    let mut encoder = image::codecs::jpeg::JpegEncoder::new(fixture.as_file());
    encoder.set_exif_metadata(exif).unwrap();
    encoder
        .encode_image(&image::RgbImage::new(1200, 800))
        .unwrap();
    fixture
}

#[cfg(unix)]
#[test]
fn jpeg_sizing_and_reduction_keep_orientation_even_with_a_long_header() {
    let fixture = rotated_jpeg();
    let path = fixture.path();
    let mut data = std::fs::read(path).unwrap();
    assert!(data.len() > 8192);
    for long_header in [false, true] {
        if long_header {
            // A legal APP2 segment pushes the EXIF and frame past the probe.
            data.splice(
                2..2,
                [0xff, 0xe2, 0x40, 0x02]
                    .into_iter()
                    .chain(std::iter::repeat_n(0, 16384)),
            );
            std::fs::write(path, &data).unwrap();
        }
        let budget = Budget::new(BUDGET);
        assert_eq!(display_dimensions(path, &budget), Some([800., 1200.]));
        let (pixels, _, metadata) = load_reserved(path, 600, &budget).unwrap();
        assert_eq!(pixels.dimensions(), (400, 600));
        assert_eq!(metadata.reduced_from, Some([800, 1200]));
        assert_eq!(metadata.format, Some("JPEG"));
        assert_eq!(metadata.bytes, Some(data.len() as u64));
    }
}

#[cfg(unix)]
#[test]
fn foreground_jpeg_keeps_corrupt_input_and_cancellation_errors() {
    let fixture = rotated_jpeg();
    let path = fixture.path();
    let cancelled = AtomicBool::new(false);
    let budget = Budget::new(BUDGET);
    let result = load_with_reader(
        path,
        600,
        &budget,
        &cancelled,
        LoadMode::Foreground,
        |file| {
            cancelled.store(true, Ordering::Relaxed);
            file
        },
    );
    assert_eq!(result.err().unwrap().reason, "Decode cancelled");
    fixture.as_file().set_len(9000).unwrap();
    assert_eq!(
        load(path, 600).unwrap_err().reason,
        "Invalid or unsupported reduced JPEG"
    );
    let mut invalid = vec![0; 9000];
    invalid[..4].copy_from_slice(&[0xff, 0xd8, 0xff, 0xe1]);
    std::fs::write(path, invalid).unwrap();
    assert_eq!(
        load(path, 600).unwrap_err().reason,
        "Invalid or corrupt image"
    );
}

#[cfg(unix)]
#[test]
fn progressive_and_cmyk_jpegs_still_require_full_quality() {
    for name in ["red-progressive.jpg", "red-cmyk.jpg"] {
        let fixture = tempfile::Builder::new().suffix(".jpg").tempfile().unwrap();
        let path = fixture.path();
        std::fs::copy(Path::new("tests/images").join(name), path).unwrap();
        fixture.as_file().set_len(16384).unwrap();
        assert_eq!(load(path, 4).unwrap().dimensions(), (4, 4));
        assert!(load(path, 2).unwrap_err().hard_limit);
    }
}

#[cfg(unix)]
#[test]
fn gallery_jpeg_decodes_just_enough_detail_for_a_center_crop() {
    let fixture = rotated_jpeg();
    let path = fixture.path();
    let budget = Budget::new(BUDGET);
    let (pixels, reservation, metadata) =
        load_thumbnail(path, 192, 8192, &budget, &AtomicBool::new(false)).unwrap();
    assert_eq!(pixels.dimensions(), (200, 300));
    assert_eq!(metadata.reduced_from, Some([800, 1200]));
    assert_eq!(reservation.bytes(), 300 * 200 * 16);
    assert!(
        budget
            .try_reserve(budget.limit() - reservation.bytes())
            .is_ok()
    );
}

#[test]
fn gallery_png_reduces_fine_detail_without_bleeding_transparent_colors() {
    let fixture = tempfile::Builder::new().suffix(".png").tempfile().unwrap();
    let path = fixture.path();
    image::RgbaImage::from_fn(1600, 800, |x, y| {
        if (x + y) % 2 == 0 {
            image::Rgba([255, 0, 0, 0])
        } else {
            image::Rgba([0, 0, 255, 255])
        }
    })
    .save(path)
    .unwrap();
    for limit in [BUDGET, 4 << 20] {
        let budget = Budget::new(limit);
        let (pixels, reservation, metadata) =
            load_thumbnail(path, 200, 8192, &budget, &AtomicBool::new(false)).unwrap();
        assert_eq!(pixels.dimensions(), (400, 200));
        assert_eq!(metadata.reduced_from, Some([1600, 800]));
        assert_eq!(pixels.get_pixel(100, 100).0, [0, 0, 255, 128]);
        assert_eq!(reservation.bytes(), 400 * 200 * 16);
        assert!(budget.try_reserve(limit - reservation.bytes()).is_ok());
    }
}

#[cfg(unix)]
#[test]
fn gallery_jpeg_retries_temporary_pressure_instead_of_losing_crop_detail() {
    let fixture = tempfile::Builder::new().suffix(".jpg").tempfile().unwrap();
    let path = fixture.path();
    image::RgbImage::new(1200, 800).save(path).unwrap();
    let budget = Budget::new(4 << 20);
    let hold = budget.reserve(1 << 20).unwrap();
    let decode = || load_thumbnail(path, 192, 8192, &budget, &AtomicBool::new(false));
    assert!(decode().err().unwrap().budget_shortfall.is_some());
    drop(hold);
    assert_eq!(decode().unwrap().0.dimensions(), (300, 200));
    assert!(budget.try_reserve(budget.limit()).is_ok());
}

#[test]
fn gallery_keeps_small_jpegs_available_below_scaled_decoder_overhead() {
    let path = Path::new("tests/images/red.jpg");
    for mib in [1, 2] {
        let budget = Budget::new(mib << 20);
        let (pixels, _, _) =
            load_thumbnail(path, 256, 8192, &budget, &AtomicBool::new(false)).unwrap();
        assert_eq!(pixels.dimensions(), (4, 4));
    }
}

#[test]
fn gallery_keeps_full_jpeg_detail_when_only_the_standard_decoder_fits() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("square.jpg");
    image::RgbImage::new(512, 512).save(&path).unwrap();
    let (pixels, _, _) = load_thumbnail(
        &path,
        512,
        8192,
        &Budget::new(5 << 20),
        &AtomicBool::new(false),
    )
    .unwrap();
    assert_eq!(pixels.dimensions(), (512, 512));
}

#[test]
fn appledouble_names_are_excluded_before_probing_unknown_extensions() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("._missing");
    assert!(!check_candidate(&missing, &AtomicBool::new(false)).unwrap());
}

#[cfg(not(heic_decoder))]
#[test]
fn disabled_heic_rejects_missing_or_partial_primary_data() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("photo.heic");
    let still = include_bytes!("../tests/heic/split.heic");
    // The metadata ends at 370. The primary extent is bytes 378..533.
    for end in [370, 378, 400, 532] {
        std::fs::write(&path, &still[..end]).unwrap();
        assert_eq!(
            load(&path, 8192).unwrap_err().reason,
            "Invalid or corrupt image",
            "{end}"
        );
    }
    // Widen the iloc base offset from four to eight bytes and force
    // base + extent length to overflow.
    let mut overflow = still.to_vec();
    overflow[28..32].copy_from_slice(&346u32.to_be_bytes());
    overflow[73..77].copy_from_slice(&38u32.to_be_bytes());
    overflow[86] = 0x80;
    overflow.splice(93..97, u64::MAX.to_be_bytes());
    std::fs::write(&path, &overflow).unwrap();
    assert_eq!(
        load(&path, 8192).unwrap_err().reason,
        "Invalid or corrupt image"
    );
    // The widened base plus a nonzero relative offset must not wrap either.
    overflow[103..107].copy_from_slice(&1u32.to_be_bytes());
    std::fs::write(&path, overflow).unwrap();
    assert_eq!(
        load(&path, 8192).unwrap_err().reason,
        "Invalid or corrupt image"
    );
    for name in ["split.heic", "portrait.heic", "primary.heic", "mirror.heif"] {
        let path = Path::new("tests/heic").join(name);
        assert_eq!(
            load(&path, 8192).unwrap_err().reason,
            HEIC_DISABLED,
            "{name}"
        );
    }
}

#[cfg(all(not(heic_decoder), feature = "video"))]
#[test]
fn disabled_heic_renamed_as_mp4_reports_the_build_requirement_before_playback() {
    if !crate::video::test_process(false) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("photo.mp4");
    let still = include_bytes!("../tests/heic/split.heic");
    for end in [370, 532] {
        std::fs::write(&path, &still[..end]).unwrap();
        let error = load_thumbnail(&path, 128, 8192, &Budget::new(BUDGET), &false.into())
            .err()
            .unwrap();
        assert_eq!(error.reason, "Invalid or corrupt image", "{end}");
    }
    std::fs::write(&path, still).unwrap();
    let error = load_thumbnail(&path, 128, 8192, &Budget::new(BUDGET), &false.into())
        .err()
        .unwrap();
    assert_eq!(
        error.reason,
        "HEIC support is disabled in this build. Install a build with HEIC enabled."
    );
}

#[test]
fn video_discovery_requires_opt_in() {
    let enabled = crate::video::test_process(false) && pureviewer::preferences::VIDEO_SUPPORTED;
    let dir = tempfile::tempdir().unwrap();
    let cancelled = AtomicBool::new(false);
    for extension in ["WEBM", "Mov", "mkv", "mp4"] {
        let path = dir.path().join(format!("clip.{extension}"));
        std::fs::write(&path, b"broken clip").unwrap();
        assert_eq!(is_candidate(&path, &cancelled), enabled);
    }
    assert!(is_candidate(Path::new("still.png"), &cancelled));
}

#[cfg(any(target_os = "macos", feature = "video"))]
#[test]
#[ignore = "requires PUREVIEWER_LIBMPV and synthetic PUREVIEWER_TEST_CLIPS"]
fn video_posters_are_real_frames() {
    if !crate::video::test_process(true) {
        return;
    }
    let dir = PathBuf::from(std::env::var_os("PUREVIEWER_TEST_CLIPS").unwrap());
    for ext in ["webm", "mkv", "mp4", "mov"] {
        let path = dir.join(format!("bars.{ext}"));
        let cancelled = AtomicBool::new(false);
        assert!(is_candidate(&path, &cancelled), "{ext} missing");
        let (pixels, _, _) =
            load_thumbnail(&path, 90, 1024, &Budget::new(BUDGET), &cancelled).unwrap();
        assert_eq!(pixels.dimensions(), (160, 90));
        assert!(
            pixels
                .pixels()
                .any(|p| p[0] > 170 && p[1] < 60 && p[3] == 255)
        );
    }
}

#[cfg(any(target_os = "macos", feature = "video"))]
#[test]
#[ignore = "requires trusted PUREVIEWER_TEST_LIBMPV and synthetic PUREVIEWER_TEST_CLIPS/bars.webm"]
fn video_poster_uses_saved_libmpv_after_restart() {
    use pureviewer::preferences::Store;
    const CHILD: &str = "PUREVIEWER_TEST_SAVED_LIBRARY_CHILD";
    let Ok(case) = std::env::var(CHILD) else {
        for case in ["missing", "installed"] {
            let thread = std::thread::current();
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", thread.name().unwrap(), "--ignored"])
                .env(CHILD, case)
                .env_remove("PUREVIEWER_LIBMPV")
                .status()
                .unwrap();
            assert!(status.success());
        }
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("preferences.toml"));
    let prefs = store.read().unwrap();
    let mut settings = prefs.settings();
    settings.video_playback = true;
    let library = if case == "missing" {
        dir.path()
            .join("missing")
            .into_os_string()
            .into_string()
            .unwrap()
    } else {
        std::env::var("PUREVIEWER_TEST_LIBMPV").unwrap()
    };
    store
        .save_dialog(
            prefs.settings(),
            settings,
            &prefs.shortcuts,
            &prefs.shortcuts,
            None,
            Some(&library),
        )
        .unwrap();
    let saved = store.read().unwrap();
    crate::video::configure(
        saved.video_playback,
        saved.limit_video_resolution,
        saved.libmpv_path,
    );
    // Resetting the preference should affect only the next process.
    store
        .save_dialog(
            settings,
            settings,
            &prefs.shortcuts,
            &prefs.shortcuts,
            Some(&library),
            None,
        )
        .unwrap();
    let path = PathBuf::from(std::env::var_os("PUREVIEWER_TEST_CLIPS").unwrap()).join("bars.webm");
    let poster = load_thumbnail(
        &path,
        90,
        1024,
        &Budget::new(BUDGET),
        &AtomicBool::new(false),
    );
    if case == "missing" {
        assert!(matches!(poster, Err(error) if error.reason.contains("Video unavailable")));
        return;
    }
    let (pixels, _, _) = poster.unwrap();
    assert_eq!(pixels.dimensions(), (160, 90));
    assert!(
        pixels
            .pixels()
            .any(|p| p[0] > 170 && p[1] < 60 && p[3] == 255)
    );
}
