// Decode one ANMF rectangle at a time. Opening the full file through
// WebPDecoder would scan every frame before returning the thumbnail.
use super::{Budget, Failure, Frame, Repeat, Reservation};
use image::{ImageDecoder, RgbaImage};
use std::io::{self, Cursor, Read};
use std::time::Duration;

impl From<io::Error> for Failure {
    fn from(_: io::Error) -> Self {
        Self::Invalid
    }
}
fn read<const N: usize>(r: &mut impl Read) -> io::Result<[u8; N]> {
    let mut data = [0; N];
    r.read_exact(&mut data)?;
    Ok(data)
}
fn u24(data: &[u8]) -> u32 {
    u32::from_le_bytes([data[0], data[1], data[2], 0])
}
fn length(header: &[u8]) -> u32 {
    u32::from_le_bytes(header[4..8].try_into().unwrap())
}
pub(crate) fn animated_canvas(ext: &[u8]) -> Option<[u32; 2]> {
    if ext.len() < 18 || &ext[..4] != b"VP8X" || length(ext) != 10 || ext[8] & 2 == 0 {
        return None;
    }
    Some([u24(&ext[12..]) + 1, u24(&ext[15..]) + 1])
}
fn compressed(pixels: u64) -> u64 {
    (64 << 10) + pixels * 6
}
pub(super) fn workspace([w, h]: [usize; 2]) -> u64 {
    let pixels = w as u64 * h as u64;
    super::CODEC + 16 * pixels + compressed(pixels)
}
pub(super) struct Frames<R> {
    input: io::Take<R>,
    pub(super) hold: Reservation,
    pub(super) repeat: Repeat,
    pub(super) canvas: RgbaImage,
    background: image::Rgba<u8>,
    next_size: u32,
}
impl<R: Read> Frames<R> {
    pub(super) fn open(mut reader: R, max_side: usize, budget: &Budget) -> Result<Self, Failure> {
        let header = read::<12>(&mut reader)?;
        if &header[..4] != b"RIFF" || &header[8..] != b"WEBP" {
            return Err(Failure::Invalid);
        }
        let mut input = reader.take(
            length(&header)
                .checked_sub(4)
                .ok_or(Failure::Invalid)?
                .into(),
        );
        let ext = read::<18>(&mut input)?;
        let [w, h] = animated_canvas(&ext).ok_or(Failure::Invalid)?;
        let bytes = workspace([w as usize, h as usize]);
        if w.max(h) as usize > max_side || bytes > budget.limit() {
            return Err(Failure::Large);
        }
        let hold = budget.try_reserve(bytes).map_err(Failure::Busy)?;
        if chunk(&mut input, b"ANIM")? != 6 {
            return Err(Failure::Invalid);
        }
        let [b, g, r, a, lo, hi] = read(&mut input)?;
        let repeat = match u16::from_le_bytes([lo, hi]) {
            0 => Repeat::Infinite,
            n => Repeat::Finite(u32::from(n) - 1),
        };
        let background = image::Rgba([r, g, b, a]);
        let next_size = chunk(&mut input, b"ANMF")?;
        if next_size == 0 {
            return Err(Failure::Invalid);
        }
        Ok(Self {
            input,
            hold,
            repeat,
            background,
            canvas: RgbaImage::from_pixel(w, h, background),
            next_size,
        })
    }
    pub(super) fn next(&mut self, preview: Option<&Budget>) -> Result<Frame, Failure> {
        let size = self.next_size.checked_sub(16).ok_or(Failure::Invalid)?;
        let header = read::<16>(&mut self.input)?;
        let x = u24(&header) * 2;
        let y = u24(&header[3..]) * 2;
        let w = u24(&header[6..]) + 1;
        let h = u24(&header[9..]) + 1;
        if x + w > self.canvas.width() || y + h > self.canvas.height() || w.max(h) > 16384 {
            return Err(Failure::Invalid);
        }
        if u64::from(size) > compressed(u64::from(w) * u64::from(h)) {
            return Err(Failure::Large);
        }
        let patch = decode(&mut self.input, size as usize, w, h, preview)?;
        if header[15] & 2 == 0 {
            for (i, j, pixel) in patch.enumerate_pixels() {
                super::blend(&mut self.canvas[(x + i, y + j)], *pixel);
            }
        } else {
            image::imageops::replace(&mut self.canvas, &patch, x.into(), y.into());
        }
        let pixels = self.canvas.clone();
        if header[15] & 1 != 0 {
            for j in y..y + h {
                for i in x..x + w {
                    self.canvas[(i, j)] = self.background;
                }
            }
        }
        self.next_size = chunk(&mut self.input, b"ANMF")?;
        let ms = u24(&header[12..]);
        Ok(Frame {
            pixels,
            delay: Duration::from_millis(if ms == 0 { 100 } else { ms.into() }),
            last: self.next_size == 0,
        })
    }
}

// Skip metadata without retaining it. The RIFF size bounds the scan.
fn chunk(input: &mut io::Take<impl Read>, wanted: &[u8; 4]) -> Result<u32, Failure> {
    while input.limit() > 0 {
        let header = read::<8>(input)?;
        let size = length(&header);
        let padded = u64::from(size).next_multiple_of(2);
        if padded > input.limit() {
            return Err(Failure::Invalid);
        }
        if &header[..4] == wanted {
            if size == 0 || !size.is_multiple_of(2) {
                return Err(Failure::Invalid);
            }
            return Ok(size);
        }
        if matches!(&header[..4], b"ANIM" | b"ANMF")
            || io::copy(&mut input.by_ref().take(padded), &mut io::sink())? != padded
        {
            return Err(Failure::Invalid);
        }
    }
    Ok(0)
}

// image-webp 0.2.5 builds five Huffman trees per group, including for
// compressed alpha. A group index is not bounded by the pixel count.
// Allow 128 bytes per bit, including group storage (<=256 bytes/tree
// even with Vec growth). Simple trees cost >=4 bits for <=2 entries.
// Implicit trees with 10-bit primary tables need >=47 header bits for
// 2048 bytes. Longer codes need >=50 bits. With a single length symbol
// they can fill 2048 secondary entries (4096 bytes) at most. Otherwise
// each bit describes at most two lengths including repeats. Canonical
// order leaves at most one partially filled 32-entry subtable at each
// depth 11..15, so even doubling capacity fits: 4 * (2 * bits + 160).
// Recheck these bounds when changing image-webp's Huffman implementation.
fn lossless_scratch(stream: &[u8]) -> u64 {
    let bytes = stream.len() as u64 * 1024;
    // Without transforms we can read the meta-code flag directly, after
    // the optional four cache-size bits. No meta codes means one group.
    if let Some(&flags) = stream.first()
        && flags & 1 == 0
    {
        let meta_bit = if flags & 2 == 0 { 2 } else { 6 };
        if flags & (1 << meta_bit) == 0 {
            // Five 1024-entry primary and <=4096-entry secondary tables
            // of u16, allowing for secondary table capacity growth.
            return bytes.min(96 << 10);
        }
    }
    bytes
}

// Return the end of the validated image chunk and its extra preview scratch.
// Keep any trailing chunks out of the synthetic still, especially with VP8X.
fn validate(data: &[u8], w: u32, h: u32) -> Result<(usize, u64), Failure> {
    let mut chunks = data;
    let alpha = data.starts_with(b"ALPH");
    let mut scratch = 0;
    if alpha {
        let len = length(&read::<8>(&mut chunks)?) as usize;
        let plane = chunks.get(..len).ok_or(Failure::Invalid)?;
        if let Some((&flags, stream)) = plane.split_first()
            && flags & 3 == 1
        {
            scratch = lossless_scratch(stream);
        }
        chunks = chunks
            .get(len.next_multiple_of(2)..)
            .ok_or(Failure::Invalid)?;
    }
    let header = read::<8>(&mut chunks)?;
    let len = length(&header) as usize;
    if len.next_multiple_of(2) > chunks.len() {
        return Err(Failure::Invalid);
    }
    let end = data.len() - chunks.len() + len.next_multiple_of(2);
    chunks = &chunks[..len];
    match &header[..4] {
        b"VP8L" if !alpha => {
            read::<5>(&mut chunks)?;
            scratch = lossless_scratch(chunks);
        }
        b"VP8 " => {
            let bits = read::<10>(&mut chunks)?;
            let width = u16::from_le_bytes([bits[6], bits[7]]) & 0x3fff;
            let height = u16::from_le_bytes([bits[8], bits[9]]) & 0x3fff;
            if (width.into(), height.into()) != (w, h) || (u24(&bits) >> 5) as usize > chunks.len()
            {
                return Err(Failure::Invalid);
            }
            // image-webp allocates each 24-bit partition before reading it.
            // Only one can be short. Completed partitions fit in the payload,
            // including the last partition's growing buffer and aligned copy.
            // Also cover padded YUV planes and per-macroblock records.
            let blocks = u64::from(w.div_ceil(16)) * u64::from(h.div_ceil(16));
            scratch += (16 << 20) + 3 * len as u64 + 512 * blocks;
        }
        _ => return Err(Failure::Invalid),
    }
    Ok((end, scratch))
}

// Wrap the rectangle as a still WebP. A separate alpha plane needs VP8X.
fn decode(
    reader: &mut impl Read,
    size: usize,
    w: u32,
    h: u32,
    preview: Option<&Budget>,
) -> Result<RgbaImage, Failure> {
    let mut data = vec![0; 30 + size];
    reader.read_exact(&mut data[30..])?;
    let (end, scratch) = validate(&data[30..], w, h)?;
    let _scratch = preview
        .map(|budget| budget.try_reserve(scratch))
        .transpose()
        .map_err(Failure::Busy)?;
    data.truncate(30 + end);
    let start = match data.get(30..34) {
        Some(b"VP8L" | b"VP8 ") => 18,
        Some(b"ALPH") => {
            data[12..21].copy_from_slice(b"VP8X\x0a\0\0\0\x10");
            data[24..27].copy_from_slice(&(w - 1).to_le_bytes()[..3]);
            data[27..30].copy_from_slice(&(h - 1).to_le_bytes()[..3]);
            0
        }
        _ => return Err(Failure::Invalid),
    };
    let data = &mut data[start..];
    let len = (data.len() - 8) as u32;
    data[..4].copy_from_slice(b"RIFF");
    data[4..8].copy_from_slice(&len.to_le_bytes());
    data[8..12].copy_from_slice(b"WEBP");
    let decoder =
        image::codecs::webp::WebPDecoder::new(Cursor::new(data)).map_err(|_| Failure::Invalid)?;
    if decoder.dimensions() != (w, h) || decoder.has_animation() {
        return Err(Failure::Invalid);
    }
    Ok(image::DynamicImage::from_decoder(decoder)
        .map_err(|_| Failure::Invalid)?
        .into_rgba8())
}
