// Image I/O exposes cropped dimensions and both decoders may omit EXIF-only
// orientation. Inspect the bounded HEIF metadata box before decoding pixels.
use super::{LoadError, Orientation, estimated_bytes};
use std::{
    io::{Read, Seek, SeekFrom},
    path::Path,
};

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

fn boxes(mut data: &[u8]) -> impl Iterator<Item = (&[u8], &[u8])> {
    std::iter::from_fn(move || {
        let size = u32_at(data, 0)? as usize;
        let (item, rest) = data.split_at_checked(size)?;
        data = rest;
        Some((item.get(4..8)?, item.get(8..)?))
    })
}

fn child<'a>(data: &'a [u8], kind: &[u8; 4]) -> Option<&'a [u8]> {
    boxes(data)
        .find(|(name, _)| *name == kind)
        .map(|(_, data)| data)
}

pub(super) fn inspect(
    file: &mut (impl Read + Seek),
    path: &Path,
    max_side: usize,
    budget_limit: u64,
) -> Result<(Option<Orientation>, u64), LoadError> {
    let invalid = || LoadError::new(path, "Invalid or corrupt image");
    let large = || LoadError::new(path, "Image too large");
    // Skip media payloads by seeking, even if they precede the metadata.
    let mut header = [0; 8];
    for _ in 0..128 {
        file.read_exact(&mut header).map_err(|_| invalid())?;
        let size = u32_at(&header, 0)
            .unwrap()
            .checked_sub(8)
            .ok_or_else(invalid)?;
        if &header[4..] != b"meta" {
            file.seek(SeekFrom::Current(size.into()))
                .map_err(|_| invalid())?;
            continue;
        }
        if size > 8 * 1024 * 1024 {
            return Err(large());
        }
        let mut bytes = vec![0; size as usize];
        file.read_exact(&mut bytes).map_err(|_| invalid())?;
        let meta = bytes.get(4..).ok_or_else(invalid)?;
        let iprp = child(meta, b"iprp").ok_or_else(invalid)?;
        let properties = child(iprp, b"ipco").ok_or_else(invalid)?;
        let mut transforms = std::collections::BTreeSet::new();
        let mut estimate = None;
        for (i, (kind, value)) in boxes(properties).enumerate() {
            match kind {
                b"ispe" => {
                    let width = u32_at(value, 4).ok_or_else(invalid)?;
                    let height = u32_at(value, 8).ok_or_else(invalid)?;
                    if width.max(height) as usize > max_side {
                        return Err(large());
                    }
                    let bytes = estimated_bytes(width, height, image::ColorType::Rgba8)
                        .filter(|&bytes| bytes <= budget_limit)
                        .ok_or_else(large)?;
                    estimate = estimate.max(Some(bytes));
                }
                b"irot" | b"imir" if i < 32767 => {
                    transforms.insert(i as u64 + 1);
                }
                _ => {}
            }
        }
        let estimate = estimate.ok_or_else(invalid)?;
        let primary = primary_id(meta).ok_or_else(invalid)?;
        #[cfg(not(heic_decoder))]
        validate_primary(meta, primary, file).ok_or_else(invalid)?;
        let transformed = !transforms.is_empty()
            && boxes(iprp).any(|(kind, assoc)| {
                kind == b"ipma" && has_transform(assoc, primary, &transforms).unwrap_or(true)
            });
        let orientation = if transformed {
            None
        } else {
            exif_orientation(meta, primary, file)
        };
        return Ok((orientation, estimate));
    }
    Err(invalid())
}

fn take(data: &mut &[u8], len: usize) -> Option<u64> {
    let (bytes, rest) = data.split_at_checked(len)?;
    *data = rest;
    let mut value = [0; 8];
    value
        .get_mut(8usize.checked_sub(len)?..)?
        .copy_from_slice(bytes);
    Some(u64::from_be_bytes(value))
}

fn primary_id(meta: &[u8]) -> Option<u64> {
    let mut pitm = child(meta, b"pitm")?;
    let id_len = if take(&mut pitm, 4)? == 0 { 2 } else { 4 };
    take(&mut pitm, id_len)
}

// Property indices in ipma are one-based. The high bit marks essential
// properties and the low flag selects 7-bit or 15-bit indices.
fn has_transform(
    mut assoc: &[u8],
    primary: u64,
    transforms: &std::collections::BTreeSet<u64>,
) -> Option<bool> {
    let version_flags = take(&mut assoc, 4)?;
    let id_len = if version_flags >> 24 == 0 { 2 } else { 4 };
    let (width, mask) = if version_flags & 1 == 0 {
        (1, 127)
    } else {
        (2, 32767)
    };
    for _ in 0..take(&mut assoc, 4)? {
        let item = take(&mut assoc, id_len)?;
        let count = take(&mut assoc, 1)? as usize;
        if item != primary {
            assoc = assoc.get(count * width..)?;
            continue;
        }
        for _ in 0..count {
            let property = take(&mut assoc, width)? & mask;
            if transforms.contains(&property) {
                return Some(true);
            }
        }
    }
    Some(false)
}

// Only ordinary single-extent EXIF associated with the primary still.
fn exif_orientation(
    meta: &[u8],
    primary: u64,
    file: &mut (impl Read + Seek),
) -> Option<Orientation> {
    let mut refs = child(meta, b"iref")?;
    let ref_len = if take(&mut refs, 4)? == 0 { 2 } else { 4 };
    let mut items = child(meta, b"iinf")?;
    let count_len = if take(&mut items, 4)? == 0 { 2 } else { 4 };
    take(&mut items, count_len)?;
    let mut ids = boxes(items).filter_map(|(kind, mut item)| {
        if kind != b"infe" {
            return None;
        }
        let len = match take(&mut item, 4)? >> 24 {
            2 => 2,
            3 => 4,
            _ => return None,
        };
        let id = take(&mut item, len)?;
        (item.get(2..6)? == b"Exif").then_some(id)
    });
    let id = ids.next()?;
    if ids.next().is_some()
        || !boxes(refs).any(|(kind, mut link)| {
            kind == b"cdsc"
                && take(&mut link, ref_len) == Some(id)
                && take(&mut link, 2) == Some(1)
                && take(&mut link, ref_len) == Some(primary)
        })
    {
        return None;
    }
    let mut location = item_location(meta, id)?;
    if location.method != 0 || location.reference != 0 || location.count != 1 {
        return None;
    }
    let (pos, size) = location.extent()?;
    if size > 256 * 1024 {
        return None;
    }
    let mut bytes = vec![0; size as usize];
    file.seek(SeekFrom::Start(pos)).ok()?;
    file.read_exact(&mut bytes).ok()?;
    let skip = u32_at(&bytes, 0)? as usize;
    Orientation::from_exif_chunk(bytes.get(4usize.checked_add(skip)?..)?)
}

struct Location<'a> {
    method: u64,
    reference: u64,
    start: u64,
    count: usize,
    index: usize,
    offset: usize,
    length: usize,
    data: &'a [u8],
}

impl Location<'_> {
    fn extent(&mut self) -> Option<(u64, u64)> {
        take(&mut self.data, self.index)?;
        let pos = self.start.checked_add(take(&mut self.data, self.offset)?)?;
        Some((pos, take(&mut self.data, self.length)?))
    }
}

fn item_location(meta: &[u8], id: u64) -> Option<Location<'_>> {
    let mut loc = child(meta, b"iloc")?;
    let version = take(&mut loc, 4)? >> 24;
    if version > 2 {
        return None;
    }
    let widths = take(&mut loc, 2)? as usize;
    let offset = widths >> 12;
    let length = (widths >> 8) & 15;
    let base = (widths >> 4) & 15;
    let index = if version == 0 { 0 } else { widths & 15 };
    let id_len = if version == 2 { 4 } else { 2 };
    for _ in 0..take(&mut loc, id_len)? {
        let item = take(&mut loc, id_len)?;
        let method = if version == 0 { 0 } else { take(&mut loc, 2)? };
        let reference = take(&mut loc, 2)?;
        let start = take(&mut loc, base)?;
        let count = take(&mut loc, 2)? as usize;
        if item != id {
            loc = loc.get(count * (index + offset + length)..)?;
            continue;
        }
        return Some(Location {
            method,
            reference,
            start,
            count,
            index,
            offset,
            length,
            data: loc,
        });
    }
    None
}

// Without a decoder we can still prove that local primary data is missing.
// Other items and external references have their own address spaces.
#[cfg(not(heic_decoder))]
fn validate_primary(meta: &[u8], primary: u64, file: &mut impl Seek) -> Option<()> {
    let mut location = item_location(meta, primary)?;
    let limit = match (location.method, location.reference) {
        (0, 0) => file.seek(SeekFrom::End(0)).ok()?,
        (1, 0) => child(meta, b"idat")?.len() as u64,
        _ => return Some(()),
    };
    if location.count == 0 {
        return None;
    }
    for _ in 0..location.count {
        let (pos, size) = location.extent()?;
        // A zero length extends to the end of the data source.
        if pos >= limit || size > limit - pos {
            return None;
        }
    }
    Some(())
}
