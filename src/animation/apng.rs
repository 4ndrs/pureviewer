use super::{Budget, Failure, Frame, Repeat, Reservation};
use image::{Rgba, RgbaImage};
use std::{
    io::{BufReader, Read, Seek},
    time::Duration,
};

const METADATA: usize = 256 << 10;
const BASE: u64 = 4 * METADATA as u64;

// png 0.18 charges a row per decoded frame against its cumulative
// allocation limit. Reserve that allowance since metadata can consume it too.
fn decoder_allowance(width: usize, frames: u32) -> u64 {
    (width as u64).saturating_mul(4 * u64::from(frames))
}

pub(super) fn workspace([width, height]: [usize; 2], frames: u32) -> u64 {
    let allowance = decoder_allowance(width, frames);
    let width = width as u64;
    let pixels = width.saturating_mul(height as u64);
    (BASE + 64 * width)
        .saturating_add(allowance)
        .saturating_add(pixels.saturating_mul(16))
}

impl From<png::DecodingError> for Failure {
    fn from(error: png::DecodingError) -> Self {
        match error {
            png::DecodingError::LimitsExceeded => Self::Large,
            _ => Self::Invalid,
        }
    }
}

pub(super) struct Frames<R: Read + Seek> {
    decoder: png::Reader<BufReader<R>>,
    pub(super) canvas: RgbaImage,
    buffer: Vec<u8>,
    remaining: u32,
    repeat: Repeat,
    pub(super) hold: Reservation,
}

impl<R: Read + Seek> Frames<R> {
    pub(super) fn open(
        reader: R,
        max_side: usize,
        budget: &Budget,
        frames: u32,
        preview_len: Option<u64>,
    ) -> Result<Self, Failure> {
        if budget.limit() < BASE {
            return Err(Failure::Large);
        }
        let mut hold = budget.try_reserve(BASE).map_err(Failure::Busy)?;
        let mut decoder =
            png::Decoder::new_with_limits(BufReader::new(reader), png::Limits { bytes: METADATA });
        let header = decoder.read_header_info()?;
        let (w, h) = (header.width, header.height);
        // png can spend the cumulative row allowance on eXIf and clone
        // it into Info while retaining its chunk buffer. Cover that copy
        // through finish(), bounded by the preview reader's original EOF.
        let extra = preview_len
            .unwrap_or(0)
            .min(decoder_allowance(w as usize, frames));
        let bytes = workspace([w as usize, h as usize], frames).saturating_add(extra);
        if w.max(h) as usize > max_side || bytes > budget.limit() {
            return Err(Failure::Large);
        }
        hold.try_resize(bytes).map_err(Failure::Busy)?;
        decoder.set_ignore_text_chunk(true);
        decoder.set_ignore_iccp_chunk(true);
        decoder.set_transformations(png::Transformations::normalize_to_color8());
        decoder.set_limits(png::Limits {
            bytes: METADATA + 8 * w as usize + decoder_allowance(w as usize, frames) as usize,
        });
        let mut decoder = decoder.read_info()?;
        let control = decoder.info().animation_control.ok_or(Failure::Invalid)?;
        if control.num_frames != frames || frames == 0 {
            return Err(Failure::Invalid);
        }
        let repeat = match control.num_plays {
            0 => Repeat::Infinite,
            plays => Repeat::Finite(plays - 1),
        };
        let mut buffer = vec![0; decoder.output_buffer_size().ok_or(Failure::Large)?];
        // Without fcTL before IDAT the default image is a standalone poster.
        if decoder.info().frame_control.is_none() {
            decoder.next_frame(&mut buffer)?;
        }
        Ok(Self {
            decoder,
            canvas: RgbaImage::new(w, h),
            buffer,
            remaining: control.num_frames,
            repeat,
            hold,
        })
    }

    pub(super) fn repeat(&self) -> Repeat {
        self.repeat
    }

    pub(super) fn next(&mut self, preview: bool) -> Result<Frame, Failure> {
        let out = self.decoder.next_frame(&mut self.buffer)?;
        let control = self.decoder.info().frame_control.ok_or(Failure::Invalid)?;
        let mut pixels = self.canvas.clone();
        let stride = if self.decoder.info().interlaced {
            self.canvas.width() as usize * out.color_type.samples()
        } else {
            out.line_size
        };
        for (row, line) in self
            .buffer
            .chunks_exact(stride)
            .take(out.height as usize)
            .enumerate()
        {
            for (col, pixel) in line[..out.line_size]
                .chunks_exact(out.color_type.samples())
                .enumerate()
            {
                let position = (control.x_offset + col as u32, control.y_offset + row as u32);
                let source = match *pixel {
                    [r, g, b, a] => Rgba([r, g, b, a]),
                    [r, g, b] => Rgba([r, g, b, 255]),
                    [v, a] => Rgba([v, v, v, a]),
                    [v] => Rgba([v, v, v, 255]),
                    _ => return Err(Failure::Invalid),
                };
                match control.blend_op {
                    png::BlendOp::Source => pixels[position] = source,
                    png::BlendOp::Over => super::blend(&mut pixels[position], source),
                }
                match control.dispose_op {
                    png::DisposeOp::None => self.canvas[position] = pixels[position],
                    png::DisposeOp::Previous => {}
                    png::DisposeOp::Background => self.canvas[position] = Rgba([0; 4]),
                }
            }
        }
        self.remaining = self.remaining.checked_sub(1).ok_or(Failure::Invalid)?;
        let last = self.remaining == 0;
        if last {
            // Only a preview needs a complete clip. Keep the ordinary
            // thumbnail usable if finish encounters undeclared frames.
            self.decoder.finish()?;
            if preview
                && self.decoder.info().frame_control.map(|f| f.sequence_number)
                    != Some(control.sequence_number)
            {
                return Err(Failure::Invalid);
            }
        } else {
            // Validate the next frame header before advertising playback.
            self.decoder.next_frame_info()?;
        }
        let denominator = match control.delay_den {
            0 => 100,
            n => n,
        };
        Ok(Frame {
            pixels,
            delay: Duration::from_secs_f64(f64::from(control.delay_num) / f64::from(denominator)),
            last,
        })
    }
}
