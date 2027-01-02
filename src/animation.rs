mod apng;
mod webp;
use crate::memory::{Budget, Reservation};
use image::RgbaImage;
use std::{io::Read, time::Duration};
pub(crate) use webp::animated_canvas;

#[derive(Debug)]
pub enum Failure {
    Invalid,
    Large,
    Busy(u64),
}

impl From<gif::DecodingError> for Failure {
    fn from(_: gif::DecodingError) -> Self {
        Self::Invalid
    }
}
struct GifFrames<R: Read> {
    decoder: gif::Decoder<R>,
    canvas: RgbaImage,
    hold: Reservation,
}

// Source-over in integer arithmetic keeps opaque destinations opaque.
fn blend(dst: &mut image::Rgba<u8>, src: image::Rgba<u8>) {
    if src[3] == 0 {
        return;
    }
    if src[3] == 255 || dst[3] == 0 {
        *dst = src;
        return;
    }
    let foreground = u32::from(src[3]) * 255;
    let background = u32::from(dst[3]) * (255 - u32::from(src[3]));
    let alpha = foreground + background;
    for c in 0..3 {
        dst[c] = ((u32::from(src[c]) * foreground + u32::from(dst[c]) * background + alpha / 2)
            / alpha) as u8;
    }
    dst[3] = ((alpha + 127) / 255) as u8;
}

struct Frame {
    pixels: RgbaImage,
    delay: Duration,
    last: bool,
}
const CODEC: u64 = 256 << 10;
pub fn workspace(pixels: usize) -> u64 {
    CODEC + 16 * pixels as u64
}
impl<R: Read> GifFrames<R> {
    fn open(reader: R, max_side: usize, budget: &Budget) -> Result<Self, Failure> {
        // Cap each metadata block independently. Pixel indices go into our own buffer.
        let mut hold = budget.try_reserve(CODEC).map_err(Failure::Busy)?;
        let mut options = gif::DecodeOptions::new();
        options.check_frame_consistency(true);
        options.set_memory_limit(gif::MemoryLimit::Bytes((64u64 << 10).try_into().unwrap()));
        let mut decoder = options.read_info(reader)?;
        let (w, h) = (u32::from(decoder.width()), u32::from(decoder.height()));
        // Keep the standard four-buffer admission limit for the canvas,
        // output, conversion and decoder scratch.
        let bytes = workspace((w * h) as usize);
        if w.min(h) == 0 || w.max(h) as usize > max_side || bytes > budget.limit() {
            return Err(Failure::Large);
        }
        hold.try_resize(bytes).map_err(Failure::Busy)?;
        decoder.next_frame_info()?.ok_or(Failure::Invalid)?;
        Ok(Self {
            decoder,
            canvas: RgbaImage::new(w, h),
            hold,
        })
    }
    fn repeat(&self) -> gif::Repeat {
        self.decoder.repeat()
    }
    fn next(&mut self) -> Result<Frame, Failure> {
        let info = self.decoder.current_frame_info().ok_or(Failure::Invalid)?;
        let (x, y, w, h) = (
            u32::from(info.left),
            u32::from(info.top),
            u32::from(info.width),
            u32::from(info.height),
        );
        if w.min(h) == 0 || x + w > self.canvas.width() || y + h > self.canvas.height() {
            return Err(Failure::Invalid);
        }
        let (dispose, transparent) = (info.dispose, info.transparent);
        // The GIF decoder also reports zero when the frame omits its delay.
        let delay = Duration::from_millis(match info.delay {
            0 | 1 => 100,
            centiseconds => u64::from(centiseconds) * 10,
        });
        let mut indices = vec![0; (w * h) as usize];
        self.decoder.read_into_buffer(&mut indices)?;
        let palette = self.decoder.palette()?;
        let mut pixels = self.canvas.clone();
        for (row, line) in indices.chunks_exact(w as usize).enumerate() {
            for (col, &index) in line.iter().enumerate() {
                let (i, j) = (x + col as u32, y + row as u32);
                if Some(index) != transparent {
                    let offset = usize::from(index) * 3;
                    let rgb = palette.get(offset..offset + 3).ok_or(Failure::Invalid)?;
                    pixels[(i, j)] = image::Rgba([rgb[0], rgb[1], rgb[2], 255]);
                }
                match dispose {
                    gif::DisposalMethod::Previous => {}
                    gif::DisposalMethod::Background => self.canvas[(i, j)] = image::Rgba([0; 4]),
                    _ => self.canvas[(i, j)] = pixels[(i, j)],
                }
            }
        }
        let last = self.decoder.next_frame_info()?.is_none();
        Ok(Frame {
            pixels,
            delay,
            last,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Repeat {
    Infinite,
    Finite(u32),
}

#[derive(Clone, Copy)]
pub enum Format {
    Apng { frames: u32 },
    Gif,
    WebP,
}
impl Format {
    pub fn name(self) -> &'static str {
        match self {
            Self::Apng { .. } => "APNG",
            Self::Gif => "GIF",
            Self::WebP => "WebP",
        }
    }
    fn workspace(self, size: [usize; 2]) -> u64 {
        match self {
            Self::Apng { frames } => apng::workspace(size, frames),
            Self::WebP => webp::workspace(size),
            Self::Gif => workspace(size[0] * size[1]),
        }
    }
}

enum Frames<R: Read + Seek> {
    Apng(Box<apng::Frames<R>>),
    Gif(Box<GifFrames<R>>),
    WebP(webp::Frames<R>),
}
impl<R: Read + Seek> Frames<R> {
    fn open(format: Format, reader: R, max_side: usize, budget: &Budget) -> Result<Self, Failure> {
        Self::open_with_preview_len(format, reader, max_side, budget, None)
    }
    fn open_with_preview_len(
        format: Format,
        reader: R,
        max_side: usize,
        budget: &Budget,
        preview_len: Option<u64>,
    ) -> Result<Self, Failure> {
        match format {
            Format::Apng { frames } => {
                apng::Frames::open(reader, max_side, budget, frames, preview_len)
                    .map(Box::new)
                    .map(Self::Apng)
            }
            Format::WebP => webp::Frames::open(reader, max_side, budget).map(Self::WebP),
            Format::Gif => GifFrames::open(reader, max_side, budget)
                .map(Box::new)
                .map(Self::Gif),
        }
    }
    fn dimensions(&self) -> (u32, u32) {
        match self {
            Self::Apng(f) => f.canvas.dimensions(),
            Self::WebP(f) => f.canvas.dimensions(),
            Self::Gif(f) => f.canvas.dimensions(),
        }
    }
    fn next(&mut self) -> Result<Frame, Failure> {
        self.next_with_preview_budget(None)
    }
    fn next_with_preview_budget(&mut self, preview: Option<&Budget>) -> Result<Frame, Failure> {
        match self {
            Self::Apng(f) => f.next(preview.is_some()),
            Self::Gif(f) => f.next(),
            Self::WebP(f) => f.next(preview),
        }
    }
    fn finish(self) -> (Reservation, Repeat) {
        match self {
            Self::Apng(f) => {
                let repeat = f.repeat();
                (f.hold, repeat)
            }
            Self::WebP(f) => (f.hold, f.repeat),
            Self::Gif(f) => {
                let repeat = match f.repeat() {
                    gif::Repeat::Finite(n) => Repeat::Finite(n.into()),
                    gif::Repeat::Infinite => Repeat::Infinite,
                };
                (f.hold, repeat)
            }
        }
    }
}
impl Animation {
    pub fn workspace(self, size: [usize; 2]) -> u64 {
        self.format.workspace(size)
    }
}
#[cfg(test)]
mod tests;

#[derive(Clone, Copy)]
pub struct Animation {
    pub format: Format,
    delay: Duration,
    repeat: Repeat,
}
pub fn first(
    format: Format,
    reader: impl Read + Seek,
    max_side: usize,
    budget: &Budget,
) -> Result<(RgbaImage, Reservation, Option<Animation>), Failure> {
    let mut frames = Frames::open(format, reader, max_side, budget)?;
    let frame = frames.next()?;
    let (hold, repeat) = frames.finish();
    let animation = (!frame.last).then_some(Animation {
        delay: frame.delay,
        repeat,
        format,
    });
    Ok((frame.pixels, hold, animation))
}

use std::time::Instant;

struct Clock {
    // Relative to the last presented frame. Resolve wraps one result at a
    // time because a progressive decoder may not know the frame count yet.
    steps: i64,
    held: Option<Direction>,
    repeated: Option<Target>,
    restarting: bool,
    animation: Animation,
    index: usize,
    last: bool,
    playing: bool,
    repeats: Repeat,
    remaining: Duration,
    since: Option<Instant>,
}

impl Clock {
    fn new(animation: Animation, now: Instant) -> Self {
        Self {
            animation,
            steps: 0,
            held: None,
            repeated: None,
            restarting: false,
            index: 0,
            last: false,
            playing: true,
            repeats: animation.repeat,
            remaining: animation.delay,
            since: Some(now),
        }
    }
    fn wait(&mut self, now: Instant, minimized: bool) -> Option<Duration> {
        if let Some(start) = self.since.take() {
            self.remaining = self
                .remaining
                .saturating_sub(now.saturating_duration_since(start));
        }
        if minimized || !self.playing {
            return None;
        }
        self.since = Some(now);
        Some(self.remaining)
    }
    fn present(&mut self, index: usize, last: bool, delay: Duration, now: Instant) {
        if self.playing
            && self.last
            && index == 0
            && let Repeat::Finite(n) = &mut self.repeats
        {
            *n = n.saturating_sub(1);
        }
        self.repeated = None;
        if self.restarting {
            self.restarting = false;
        } else {
            self.steps -= self.steps.signum();
        }
        self.index = index;
        self.last = last;
        self.remaining = delay;
        self.playing &= !(last && self.repeats == Repeat::Finite(0));
        self.since = self.playing.then_some(now);
    }
}

use eframe::egui;
use std::{
    fs::File,
    io::{self, Seek},
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};
#[derive(Clone, Copy, PartialEq, Debug)]
enum Target {
    Index(usize),
    Last,
}

struct Ready {
    index: usize,
    last: bool,
    delay: Duration,
    image: egui::ColorImage,
}

// Cache only a charged prefix as the decoder asks for it. A small animation
// can loop without another read, a long one still starts progressively.
struct Source<'a> {
    file: File,
    cancelled: &'a AtomicBool,
    prefix: Vec<u8>,
    _charge: Option<Reservation>,
    offset: usize,
    // Pin preview reads and seeks to the length admitted at open.
    end: Option<u64>,
}
impl Read for Source<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.cancelled.load(Ordering::Relaxed) {
            return Err(io::Error::other("Cancelled"));
        }
        let buffer = if let Some(end) = self.end {
            let count = (end - self.offset as u64).min(buffer.len() as u64);
            &mut buffer[..count as usize]
        } else {
            buffer
        };
        if self.offset < self.prefix.len() {
            let n = (&self.prefix[self.offset..]).read(buffer)?;
            self.offset += n;
            return Ok(n);
        }
        let n = self.file.read(buffer)?;
        let keep = if self.offset == self.prefix.len() {
            n.min(self.prefix.capacity() - self.prefix.len())
        } else {
            0
        };
        self.prefix.extend_from_slice(&buffer[..keep]);
        self.offset += n;
        Ok(n)
    }
}

// Retain the source across decoder resets even for codecs that own their reader.
#[derive(Clone)]
struct Reader<'a>(std::rc::Rc<std::cell::RefCell<Source<'a>>>);
impl Read for Reader<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.borrow_mut().read(buf)
    }
}
impl Seek for Reader<'_> {
    fn seek(&mut self, pos: io::SeekFrom) -> io::Result<u64> {
        let mut source = self.0.borrow_mut();
        if source.cancelled.load(Ordering::Relaxed) {
            return Err(io::Error::other("Cancelled"));
        }
        let offset = match pos {
            io::SeekFrom::Start(n) => n,
            io::SeekFrom::Current(delta) => (source.offset as u64)
                .checked_add_signed(delta)
                .ok_or(io::ErrorKind::InvalidInput)?,
            io::SeekFrom::End(delta) => match source.end {
                Some(end) => end,
                None => source.file.metadata()?.len(),
            }
            .checked_add_signed(delta)
            .ok_or(io::ErrorKind::InvalidInput)?,
        };
        if source.end.is_some_and(|end| offset > end) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let prefix = source.prefix.len() as u64;
        if offset.max(prefix) != (source.offset as u64).max(prefix) {
            source.file.seek(io::SeekFrom::Start(offset.max(prefix)))?;
        }
        source.offset = offset.try_into().map_err(|_| io::ErrorKind::InvalidInput)?;
        Ok(offset)
    }
}

struct Stream<'a> {
    frames: Option<Frames<Reader<'a>>>,
    reader: Reader<'a>,
    format: Format,
    ended: bool,
    size: [usize; 2],
    next: usize,
    budget: &'a Budget,
    cancelled: &'a AtomicBool,
}
impl<'a> Stream<'a> {
    fn new(
        path: &Path,
        format: Format,
        size: [usize; 2],
        budget: &'a Budget,
        cancelled: &'a AtomicBool,
    ) -> Result<Self, Failure> {
        let file = File::open(path).map_err(|_| Failure::Invalid)?;
        let length = file
            .metadata()
            .map_or(0, |m| m.len())
            .min(16 << 20)
            .min(budget.limit().saturating_sub(format.workspace(size)));
        let mut prefix = Vec::new();
        let charge = budget
            .try_reserve(length)
            .ok()
            .filter(|_| prefix.try_reserve_exact(length as usize).is_ok());
        let source = Source {
            file,
            cancelled,
            prefix,
            _charge: charge,
            offset: 0,
            end: None,
        };
        let reader = Reader(std::rc::Rc::new(std::cell::RefCell::new(source)));
        let frames = Frames::open(format, reader.clone(), *size.iter().max().unwrap(), budget)?;
        Ok(Self {
            frames: Some(frames),
            reader,
            format,
            ended: false,
            size,
            next: 0,
            budget,
            cancelled,
        })
    }
    fn seek(&mut self, target: Target) -> Result<Ready, Failure> {
        if self.cancelled.load(Ordering::Relaxed) {
            return Err(Failure::Invalid);
        }
        if matches!(target,Target::Index(i) if i<self.next) || self.ended {
            self.frames.take();
            self.reader.rewind().map_err(|_| Failure::Invalid)?;
            self.frames = Some(Frames::open(
                self.format,
                self.reader.clone(),
                *self.size.iter().max().unwrap(),
                self.budget,
            )?);
            self.next = 0;
            self.ended = false;
        }
        loop {
            let frames = self.frames.as_mut().ok_or(Failure::Invalid)?;
            if self.cancelled.load(Ordering::Relaxed) {
                return Err(Failure::Invalid);
            }
            let index = self.next;
            let frame = frames.next()?;
            if frame.pixels.dimensions() != (self.size[0] as u32, self.size[1] as u32) {
                return Err(Failure::Invalid);
            }
            self.ended = frame.last;
            self.next += 1;
            if target == Target::Index(index) || (frame.last && target == Target::Last) {
                return Ok(Ready {
                    index,
                    last: frame.last,
                    delay: frame.delay,
                    image: egui::ColorImage::from_rgba_unmultiplied(self.size, &frame.pixels),
                });
            }
            if frame.last {
                return Err(Failure::Invalid);
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Direction {
    Back,
    Forward,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Command {
    Step(Direction),
    Repeat(Direction),
    Release(Direction),
    EndHold,
    Toggle,
    Restart,
}

impl Clock {
    fn forward(&self) -> Target {
        Target::Index(if self.last { 0 } else { self.index + 1 })
    }
    fn backward(&self) -> Target {
        self.index
            .checked_sub(1)
            .map_or(Target::Last, Target::Index)
    }
    fn forced(&self) -> Option<Target> {
        if self.restarting {
            return Some(Target::Index(0));
        }
        match self.steps.signum() {
            1 => Some(self.forward()),
            -1 => Some(self.backward()),
            _ => self.repeated,
        }
    }
    fn end_hold(&mut self) {
        self.held = None;
        self.repeated = None;
    }
    fn command(&mut self, command: Command, now: Instant) {
        match command {
            // Native repeats can outpace a backward seek. Only accept one while
            // idle and let release cancel it without dropping discrete taps.
            Command::Repeat(direction) => {
                if self.held == Some(direction) && self.forced().is_none() {
                    self.repeated = Some(match direction {
                        Direction::Back => self.backward(),
                        Direction::Forward => self.forward(),
                    });
                }
            }
            Command::Release(direction) => {
                if self.held == Some(direction) {
                    self.end_hold();
                }
            }
            Command::EndHold => self.end_hold(),
            Command::Toggle if !(self.last && self.repeats == Repeat::Finite(0)) => {
                self.end_hold();
                self.wait(now, false);
                self.playing = !self.playing;
                self.since = self.playing.then_some(now);
            }
            Command::Restart | Command::Toggle => {
                *self = Self::new(self.animation, now);
                self.restarting = true;
            }
            Command::Step(direction) => {
                self.repeated = None;
                self.held = Some(direction);
                self.playing = false;
                self.since = None;
                self.steps = self
                    .steps
                    .saturating_add(if direction == Direction::Forward {
                        1
                    } else {
                        -1
                    });
            }
        }
    }
}

use std::sync::{Arc, mpsc};
pub struct Playback {
    clock: Clock,
    pending: Option<Target>,
    requests: mpsc::Sender<Target>,
    results: mpsc::Receiver<Ready>,
    cancelled: Arc<AtomicBool>,
}
impl Drop for Playback {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
}
impl Playback {
    pub fn start(
        ctx: &egui::Context,
        path: std::path::PathBuf,
        size: [usize; 2],
        animation: Animation,
        hold: Reservation,
        now: Instant,
    ) -> Self {
        let (requests, rx) = mpsc::channel();
        let (tx, results) = mpsc::channel();
        let cancelled = Arc::new(AtomicBool::new(false));
        let stop = cancelled.clone();
        let repaint = crate::window::Repaint::current(ctx);
        std::thread::spawn(move || {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let budget = Budget::new(hold.bytes());
                let Ok(mut stream) = Stream::new(&path, animation.format, size, &budget, &stop)
                else {
                    return;
                };
                while let Ok(target) = rx.recv() {
                    let Ok(frame) = stream.seek(target) else {
                        break;
                    };
                    if tx.send(frame).is_err() {
                        break;
                    }
                    repaint.request();
                }
            }));
            drop(tx);
            drop(hold);
            drop(stop);
            repaint.request();
        });
        Self {
            clock: Clock::new(animation, now),
            pending: None,
            requests,
            results,
            cancelled,
        }
    }
    pub fn worker(&self) -> std::sync::Weak<AtomicBool> {
        Arc::downgrade(&self.cancelled)
    }
    pub fn playing(&self) -> bool {
        self.clock.playing
    }
    pub fn command(&mut self, command: Command, now: Instant) {
        self.clock.command(command, now);
    }
    // There is at most one outstanding request. Keep the decoded frame on
    // the channel until its deadline, even when other input wakes the GUI.
    pub fn update(
        &mut self,
        ctx: &egui::Context,
        now: Instant,
        texture: &mut egui::TextureHandle,
    ) -> Result<(), Failure> {
        let minimized = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
        let wait = self.clock.wait(now, minimized);
        if minimized {
            return Ok(());
        }
        let target = self.clock.forced().unwrap_or_else(|| self.clock.forward());
        if let Some(pending) = self.pending {
            if target == pending && self.clock.forced().is_none() {
                let Some(wait) = wait else { return Ok(()) };
                if !wait.is_zero() {
                    ctx.request_repaint_after(wait);
                    return Ok(());
                }
            }
            let ready = match self.results.try_recv() {
                Err(mpsc::TryRecvError::Disconnected) => return Err(Failure::Invalid),
                Err(mpsc::TryRecvError::Empty) => return Ok(()),
                Ok(ready) => ready,
            };
            self.pending = None;
            if pending == target {
                self.clock
                    .present(ready.index, ready.last, ready.delay, now);
                texture.set(ready.image, egui::TextureOptions::LINEAR);
            }
        }
        if self.clock.forced().is_some() || self.clock.playing {
            let target = self.clock.forced().unwrap_or_else(|| self.clock.forward());
            self.requests.send(target).map_err(|_| Failure::Invalid)?;
            self.pending = Some(target);
            if self.clock.forced().is_none() {
                ctx.request_repaint_after(self.clock.remaining);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod apng_tests;

pub(crate) mod thumbnail;
