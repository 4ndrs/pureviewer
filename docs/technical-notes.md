# Image and platform limits

## Image formats and orientation

By default, PureViewer decodes JPEG, PNG, WebP, BMP, TIFF, ICO, GIF, and HEIC/HEIF stills.
PureViewer plays animated GIF, WebP and APNG files.
Recognized headers take precedence over filename extensions. For example, a
PNG named `photo.jpg` opens as a PNG. For formats that expose EXIF
orientation through the decoder, PureViewer applies rotation and mirroring
once. Missing or invalid orientation leaves the pixels unchanged.

### Animation playback

The initial decode checks for a second frame header. Only an animated
current image starts a playback worker. It opens the file once for playback
and caches up to 16 MiB of compressed data as it reads, when the shared
budget allows. Backward steps replay from the beginning. Long animations
can take time to seek or reread from mounted storage.

In addition to the displayed image, the GIF worker reserves 16 bytes per canvas
pixel and 256 KiB for decoding. It composites partial frames on a transparent
canvas and prepares one frame ahead. Oversized metadata (over 64 KiB per
ICC or XMP profile) or invalid frames can produce an error placeholder.
GIF frames with no delay or a delay of 0 or 1 centisecond use 100 ms.
PureViewer preserves delays of 2 centiseconds (20 ms) or longer.
Slow decoding or painting can extend frame delays.
Without a loop extension the GIF plays once. A positive repeat count adds
that many passes and a zero repeat count loops indefinitely.

WebP uses the encoded millisecond delays, with 100 ms for zero. A positive
loop count gives the total number of plays. Zero loops indefinitely.
Partial rectangles blend with or replace the canvas. Disposal restores the
background color from the animation header. The worker reserves the same
base workspace as GIF plus 64 KiB and six bytes per canvas pixel for
compressed data. Each frame payload is limited to 64 KiB plus six bytes
per rectangle pixel. The animated decoder skips EXIF orientation and
other metadata. Static WebP uses the ordinary still decoder.

APNG playback starts on a transparent canvas and skips any separate
default image. Startup sizing, thumbnails and playback use the encoded
APNG canvas and ignore EXIF orientation. Still PNGs retain EXIF rotation
and mirroring. A positive play count includes the first pass. Zero loops
indefinitely. Frame delays use the encoded fraction of a second, with
a denominator of 100 when omitted or zero. A zero delay advances as soon
as the next frame is ready.

APNG requires a full-size canvas. The worker reserves 16 bytes per pixel,
1 MiB of overhead and 64 bytes per column for row processing. The PNG
decoder also charges a row per frame against its cumulative allocation
limit. PureViewer budgets one full-width RGBA row per declared frame.
Very long sequences can exceed the budget even when individual frames
fit. Oversized metadata can also produce an error placeholder. Frames are converted to 8-bit RGBA.

Playback suspends when the backend reports a minimized window. Some Wayland
compositors do not report this state. Navigation cancels playback, although
an in-progress filesystem read or frame decode may take time to return.

### Video playback

[Experimental video playback](usage.md#experimental-video-playback)
is a process startup preference. With the option off, folder discovery
uses the ordinary image rules and the viewer never loads libmpv.
When enabled, opening a clip or preparing its first gallery preview
can load the library. It remains loaded until process exit.

Each gallery starts at most two video previews at a time for visible
cells. Each window plays one clip at a time in the active tab. PureViewer
uses libmpv’s software renderer. By default the longer side of a playback
frame is limited to 1,280 pixels. With that preference off, the renderer
still limits each side to 4,096 pixels and the device’s texture limit.
A single RGBA output surface therefore uses at most 64 MiB. The decoder,
pending frames and texture uploads can require additional memory.
Playback preserves the display aspect ratio to whole pixels and never
upscales a smaller source for decoding. PureViewer opens regular files, rejects symbolic
links to clips and disables mpv configuration, scripts, external track
discovery and input bindings. These restrictions do not sandbox media decoders.
The track menu depends on track selection support in the installed
libmpv. PureViewer offers embedded tracks reported for the current
clip. It neither loads external subtitle files nor searches for them.
PureViewer inspects the first 256 track-list entries, including video
entries, and reads up to 256 bytes per metadata label. Plain subtitles use libmpv’s
normal bottom placement. Styled subtitles retain their own positioning.
Playback read-ahead applies only to the active clip. Image prefetch skips
neighboring clips, and gallery previews use separate workers. mpv targets
up to 12 seconds of read-ahead with approximate packet budgets of 16 MiB
ahead and 4 MiB behind. At end of file, mpv may make unused forward
capacity available for backward seeks. It uses no disk cache. Libmpv
memory is outside the image memory budget, and the packet budgets do not
cap playback RAM. Stopping a worker is cooperative, so blocked storage
or decoder cleanup can delay the next clip.

For MKV and WebM playback, mpv builds a full index for regular files up
to 96 MiB on known local storage. This helps seeking when the file lacks
an index and helps correct stale durations, such as when a trimmed clip
still advertises its original length. Larger files, files on remote or
unidentified storage, and older libmpv versions that reject the full
probe use a lighter last-timestamp check. Even that check can scan the
entire file when it lacks an index, including on remote storage, and can
exceed the eight-second startup timeout. Gallery previews skip this work.

On macOS, AVFoundation can queue over a second of audio. When libmpv
offers AVFoundation, PureViewer selects it exclusively and verifies
the active output before changing the clip’s renderer volume. This
adjusts queued sound without seeking. Playback starts muted while the
renderer is configured. If the selected output fails to open, the clip
can play without sound.

Other builds use mpv’s software volume. Changes can take longer to
reach the speakers when the output has already queued audio.

### Animated thumbnails

With [animated thumbnails](usage.md#thumbnail-gallery) enabled, each window
starts preview work after ordinary thumbnail work settles. **Visible**
queues GIF, animated WebP and APNG cells together in grid order and
decodes up to four at once by default
(configurable from 1 to 16). **Hover** and **Selected** use one worker.
Each preview can start playing as soon as its worker finishes. Cancelled
reads keep their worker slots until they return.

Each worker reopens the file and uses the [image-view decoder](#animation-playback)
for that format, including its workspace reservation, composition and repeat
rules. Reads and seeks stay within the file length at open. A separate APNG
poster is decoded and skipped. The gallery premultiplies the composited
frame before reducing the center square so colors hidden by transparency
cannot bleed into visible edges. Each preview uses one texture up to
160 pixels across. The gallery updates at most once every
80 ms and extends shorter frame delays to 80 ms so fast loops stay visible.
Finite animations hold their last frame.

With **Limit large animations** on, files over 8 MiB, canvases wider or taller
than 1,024 pixels, more than 64 frames or more than 25,165,824 canvas
pixels across all frames fall back to the ordinary thumbnail. These
limits bound file reads and compositing work even for highly compressed
animations. Turning the switch off removes all four checks. The decoder
reserves space for the canvas and scratch buffers before decoding and
charges each retained preview frame, including its metadata, as it goes.
If concurrent decodes run out of space, the gallery waits for the other
workers to finish and retries each affected preview once, one at a time.
If it still cannot fit, the thumbnail stays still. Skipped previews leave
room for later cells.

The PNG decoder can use its cumulative row allowance for EXIF data and
keep a second copy. APNG previews reserve up to one more row per declared
frame for that copy, capped at the original file length. If the frame
count disagrees with the stream, the gallery keeps the ordinary thumbnail.

WebP previews also reserve temporary space for each frame before decoding
its rectangle. Lossy frames allow 16 MiB for a pending partition, three
times the compressed VP8 length for partition buffers and 512 bytes per
16×16 block for padded planes and block records. Lossless frames and
compressed alpha planes allow up to 1 KiB per encoded stream byte for
Huffman tables. When the header rules out transforms and multiple code
groups, this allowance is capped at 96 KiB. These conservative reservations
can keep a valid file still even with the per-file limits off. The worker
releases this extra space before preparing the next frame.

Decoder workspace, retained frames and the texture count against the
shared image budget. Preview allocations must leave half that budget free,
even with **All**. A blocked filesystem call can delay the next preview.
The ordinary thumbnail stays available for opening and dragging.

### HEIC and HEIF

Without [HEIC support](install.md#heic-on-linux), Linux folder scans
and refresh skip HEIC files, including those recognized by content under
unknown extensions. Known image extensions keep their fast path. A HEIC
still named `photo.jpg` can therefore appear in a gallery. Loading it or
opening it explicitly explains which build to install. Other selected
files remain available. The reduced build checks local primary item ranges
against the file or embedded data before reporting disabled support. It
can identify missing or truncated ranges without decoding pixels. Damage
inside a complete compressed stream still requires a decoder to detect.

With HEIC enabled, PureViewer decodes the primary HEVC still. Motion, depth, animation,
video, and other HEIF codecs are outside the supported image formats.
The reader accepts HEIC/HEIX still brands and MIF1 files that declare
a compatible HEIC/HEIX brand. It expects ordinary 32-bit box sizes and
accepts up to 8 MiB of `meta` payload.

Container rotation and reflection take priority over EXIF. The custom
EXIF reader handles a primary-linked, single-extent EXIF item up to
256 KiB. Unusual metadata layouts may lose orientation.

Output is 8-bit SDR with alpha. macOS draws into sRGB with Image I/O
and Core Graphics. On Linux, libheif converts to RGBA without a separate
ICC conversion, so wide-gamut colors can differ. The viewer does not apply
HDR gain maps. On Linux, a missing HEVC decoder produces an error
placeholder. See [build dependencies](install.md#build-from-source).

## Image clipboard

[Copy Image](usage.md#copy-an-image) offers one newly encoded 8-bit SDR
RGBA PNG, including for JPEG and HEIC input. Color may differ in other
apps because the PNG omits the source color profile. The source file,
its path, EXIF, XMP and text chunks are excluded.

One worker shares the image memory budget across windows. The decoder records file
identity, length and timestamps when loading an image or thumbnail. The
copy worker checks that version before decoding and after encoding. A blocked filesystem read can delay the newest request.
A newer image or path copy supersedes pending image copies.

On macOS, PureViewer checks the general pasteboard change count before
clearing it and writing a single `public.png` item. A failed write after
clearing can leave the pasteboard empty. macOS can keep the image after exit
and share it through Universal Clipboard.

On Wayland, PureViewer offers `image/png` through the regular selection on
the seat used for file drops. It retains the encoded data while it owns
the selection. Only the latest submitted source retains its PNG, even if
the compositor ignores a request. Up to four receivers can read concurrently, with ten seconds
per transfer. The compositor provides no confirmation of a successful
paste. Persistence after exit depends on a clipboard manager.

## Preferences storage

The preferences store also validates `remember_recent_images` (defaults
to `true`), [directory order](usage.md#sort-a-collection) and
[thumbnail size](usage.md#thumbnail-gallery). Directory order and thumbnail
size changes made with the existing quick controls take effect immediately.
Each window queues the latest value
of each preference, including the gallery window size, while the file is
locked. On close the viewer waits up to 150 ms per writer.
A preference may remain unsaved if the lock or filesystem is still unavailable.
A queued thumbnail size or directory sort change checks the last saved
value under the lock.
If another window has changed that field, its saved choice wins. The
viewer shows a notice and reloads the defaults without reordering the
current collection. Regaining focus preserves a pending thumbnail change.

Store API writes take a lock in the preferences directory, validate the
current preferences, and atomically replace the TOML file. Invalid preferences
block API writes and history recording until corrected, except for
[shortcut entries](#shortcut-preferences) in otherwise valid TOML.

[Settings](usage.md#preferences) reads the saved values on open and checks
them again under the lock on Save. It writes changed fields together,
preserving comments and unrelated edits. A busy lock or conflicting edit
to the same field leaves the draft open. Changing nearby counts updates
the decode queue for the current image and cancels obsolete requests.
Windows reload these counts, gallery preferences, shortcuts, tab dots and appearance
on focus. The image memory budget stays fixed for the lifetime of the process.

Auto uses the system theme supplied by egui on macOS. On Wayland, a
background thread reads `org.freedesktop.appearance` → `color-scheme`
from the [XDG Settings portal](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.Settings.html).
It listens for changes and reads the setting again if the portal restarts.
The viewer starts without waiting for the reply. Auto uses Dark while
the setting is unknown, when the desktop has no preference or when the
session bus or portal is unavailable. If the entire session bus disconnects,
restart the viewer once the bus is available again. Explicit choices take
precedence.

Finder windows share one egui context, so a saved appearance can
also reach another window on its next redraw. Image view supplies its own
canvas. Gallery thumbnails, recent images and tab previews retain a black
backing in either theme.

The recent-image list is a separate local file. It stores absolute native
path bytes and a generation used to reject records queued before clear or
disable. Preference changes and history updates share the same lock across
processes. Concurrent views are ordered by when their history writes acquire
the lock. The history file stores paths without per-image view timestamps.
Running windows check for history changes approximately once per second.
File availability and thumbnail decoding run on a worker. Before publishing
each thumbnail the worker checks that its path and history generation are
still current. A stalled filesystem call can delay other thumbnails while
the picker and drop target remain usable. Thumbnail decoding can reserve at
most a quarter of the process image budget, capped at 128 MiB. A filesystem
call stalled during decoding can retain that reservation until it returns.
Existing files that cannot safely produce a thumbnail get a filename tile.
Image pixels are never written to the history file. On normal application
exit, PureViewer waits for queued history writes and privacy changes without
waiting for thumbnail work. Forced termination can interrupt a pending write.

### Shortcut preferences

The optional `[shortcuts]` table stores overrides for
[editable actions](usage.md#customize-keyboard-shortcuts). Each action takes
an array of key names. For example, `next_image = ["Right", "Enter", "N"]`
adds N. An empty array unassigns an action. `Mod` means Command on macOS and
Ctrl on Linux. An unsupported key name or malformed array leaves that action
at its defaults. Unknown action names are ignored.

When a punctuation key produces a different symbol on the current layout,
capture can store that single ASCII symbol after a colon, for example
`"Shift+Backtick:>"`. The suffix affects display and search only. Matching
and conflict checks use the key and modifiers before it.

PureViewer validates video bindings separately when reading preferences.
This allows an image shortcut to reuse an inactive video key. If an older
configuration enables both, the image or shared action takes priority.
Settings requires resolving the overlap when enabling playback or editing
active shortcuts. Duplicate bindings within overlapping non-video views,
duplicates within video, and reserved keys disable the shortcut override
set without disabling unrelated preferences or history recording. These
fallbacks leave the original file intact. Settings checks shortcut changes
as a group under the preferences lock. A malformed table or unresolved
conflict can prevent saving new bindings. Correct it in the
[preferences file](usage.md#preferences-file) and reopen Settings.

## Image memory and texture limits

Before decoding pixels, PureViewer checks the device texture limit
and reserves estimated image memory. The budget is shared within the
process. Separate viewer processes have their own budgets. See
[preferences](usage.md#preferences) to set it for the next launch.

The estimate accounts for decoded samples, RGBA conversion, queued
uploads, and the current texture. A dropped texture stays reserved through
the frame that processes its removal. JPEG decoding also reserves an estimate
for compressed input. The device limit is checked again before uploading
the texture, and decoder limits still apply. Codec metadata, native decoder
scratch space, allocator overhead, and driver memory can vary, so process
memory may exceed the budget.

For HEIC, the checks include uncropped dimensions and declared dimensions
of ancillary images. A large auxiliary image can cause rejection. A 48 MP
still exceeds the default budget.

An image above a dimension or memory limit shows “Image too large” if the
reduced fallback is unavailable.
An image that fits the budget on its own can show “Image memory budget in use”
if other reservations leave insufficient space. You can navigate away or
close the window.

### Still image downscaling

In image view, a fully decoded still below 80% of actual size uses four
samples from the current texture per output pixel. The scale comes from
the entire image in physical display pixels, even when panned. The
sample offsets taper to zero between 70% and 80% for a smooth return to
linear filtering. Thumbnails, loading previews, reduced images and
animations keep their usual rendering.

Below half size, the renderer generates mipmaps once on the same texture.
Each level halves both dimensions, rounding down to at least one pixel.
The shared budget reserves four bytes per pixel across all additional
levels through 1 × 1. Even for a single file, it leaves room for another
decode like the current one because other windows share the budget. The
charge lasts until texture retirement, even after zooming in.

If the budget or graphics driver cannot support filtering, the viewer
uses linear sampling. For example, a 24-megapixel RGB still fits in the
default 512 MiB budget but uses linear sampling below half size. Its
display reservation and decode headroom alone total 24 bytes per pixel.
Changing the zoom requires no new source reads.

### Reduced image fallback

Foreground opens try full resolution first. A hard texture or memory limit can
trigger this fallback. Temporary contention still follows the loader's eviction
and retry behavior. Reduced pixels are excluded from the prefetch cache.
Reserved reduced output, orientation copies, and color conversion buffers
use fallible allocation. Codec internals and graphics uploads still depend on
their library allocators.

For JPEGs larger than 8 KiB, foreground opens and optional startup sizing try
the standard JPEG header parser on the first buffered 8 KiB. A hard limit
can then trigger scaled decoding before reading the rest of the file.
Startup sizing uses that prefix for dimensions and EXIF orientation.
If the header is incomplete, the sizing probe reads up to 256 KiB in total
from the JPEG decoder input. Longer headers can lead to gallery size.
Timeout cancels further reads at I/O boundaries. A blocked system call or
native codec can retain its reservation until it returns. A foreground
decode can buffer the complete file and a reduced open can read it again.
Ordinary full-resolution opens reuse the buffered bytes.

The JPEG fallback uses the statically bundled MozJPEG decoder at half, quarter
or eighth resolution. It accepts single-scan grayscale and three-component
JPEGs. Progressive, other multiscan, and four-component JPEGs are excluded from
the reduced path. The adapter blocks virtual coefficient arrays and reserves
space for codec working buffers and their pool overhead before decoding.

The exact `mozjpeg-sys` 2.2.3 dependency builds vendored MozJPEG C sources with
default features disabled. It adds no separate runtime library, NASM, SIMD,
parallel-build, or Rust-unwind requirement. This software is based in part on
the work of the Independent JPEG Group. Binary package notices must preserve
that acknowledgment and the BSD-3-Clause copyright, conditions, and disclaimer.
Source redistribution of the codec uses the upstream IJG README and notices.
The Zlib license covers SIMD source, which this build omits. Keep the upstream
license materials together when bundling notices for #49.
See the [MozJPEG license](https://github.com/mozilla/mozjpeg/blob/c2bc3511d547870c4f67bbafda5fba794ba71f7f/LICENSE.md)
and [IJG terms](https://github.com/mozilla/mozjpeg/blob/c2bc3511d547870c4f67bbafda5fba794ba71f7f/README.ijg).

The PNG fallback samples rows from static, noninterlaced PNGs. It reads through
the end of the stream and keeps only row buffers and reduced pixels. Images
whose decoder working storage exceeds the budget remain errors. Neither format
uses region decoding or writes an image cache to disk. Navigation, session
replacement, and window closure cancel obsolete reduced work between readable
chunks or output rows. A read already blocked in the kernel can still delay it.

## Loading and window sizing

The [loading dots](usage.md#loading-and-errors) follow the current request
deadline or the start of a visible thumbnail job. Each dot repeats once
after 900 ms, with a 110 ms stagger between dots. The cue requests no
more frames after the last dot lands. PureViewer checks the macOS Reduce
Motion setting when drawing a cue and respects disabled egui animations.
On Wayland, the current egui integration provides no desktop motion setting.

The loader decodes the current image off the UI thread. It keeps only
the latest waiting request and discards stale results. Optional directory
prefetch uses one separate decode slot. It keeps canonical decoded pixels
in RAM and uploads a texture when the image becomes current. The worker
reuses existing decode reservations, leaving room for a foreground decode
estimated from the last displayed image. Cached neighbors also use this
shared budget. Moving through a directory retains overlapping entries,
evicts outside the active window first, and favors closer neighbors when
space is tight.

Prefetch can stop ordinary file reads at read and seek boundaries. A blocking
OS read or native codec call may finish later. In that case the job keeps
its reservation until its resources are released, and obsolete results are
discarded. The cache writes no image data to disk.

The shared `gallery_window_size` preference holds the width and height
in whole logical points, for example `[1100, 740]`. PureViewer ignores
a missing or malformed pair and defaults to 85% of each usable display
dimension. macOS centers the gallery within the visible frame, accounting for
the menu bar and Dock. New windows use the main screen for placement.
With only monitor dimensions, the default is 80% of each. A saved width
or height that exceeds the available space is reduced to 95% of that
dimension for this launch only. With no valid geometry, the default and
upper bound are 960 × 640.

New galleries and image windows request gallery size before display by
default. On Wayland, the same request applies to launches without arguments.
On macOS, the empty window keeps its own initial size. Wayland uses the first
advertised output, including rotation. Fractional scaling or placement on a
different display can change the result. The compositor controls the final
size. On Hyprland, tiled edges can cause winit to ignore requests even in
a floating window.

With `fit_window_to_image = true`, a new image window allows up to 150 ms
from the request for the first selection, its dimensions and orientation.
Lists and pipes use the viewer’s normal discovery and sort work while the
initial window is hidden. Running Finder windows stay interactive while
each new window waits independently. The size calculation starts at one
physical display pixel per image pixel and fits the oriented image within
90% of the monitor’s width and height. It then expands each window dimension
independently to meet the [opening minimum](usage.md#preferences) within those
limits. It does not wait for a full decode. Missing information or a timeout
keeps the gallery size even when it is smaller than the minimum. No later
preview, decode or error requests another resize. Zoom follows the actual
window.

Only a focused gallery can save a new window size. On macOS, AppKit signals
the end of a live resize in the key window. On Wayland, the window backend
does not identify the cause of a resize. PureViewer waits for 250 ms of
stable geometry on gallery entry and after display or scale changes.
After that, background resizes update the baseline without saving. If
focus returns during a drag, subsequent size changes count. A focused
resize is saved after a 250 ms pause or when leaving the gallery.
Known tiled, maximized and fullscreen
layouts suppress recording. A resize during settling may be missed,
and a later compositor adjustment or an undetected tiled layout can
look like a manual resize.

Each window starts up to four visible thumbnail
decodes at a time. All windows share the same process-wide image budget.
The grid samples a square center crop after EXIF orientation, up to 1024
physical pixels per side. Scrolling cancels obsolete loads. A read or codec call that
cannot stop immediately occupies its slot until it returns. Each window
allows only one outstanding thumbnail read per path, even across a resize
or session replacement. Repeated paths keep separate cells. Other paths
can still use the remaining slots.

A [thumbnail drag](usage.md#thumbnail-gallery) records the file under the
press and starts only after moving beyond the click distance while the
button remains down. PureViewer skips directory error entries. It offers
the path without waiting for a filesystem check, so a deleted file, an
offline share or sandbox restrictions can prevent the destination from
reading it. Paths containing a `..` component cannot be dragged because
a file URL receiver might resolve them differently across a symlink.

On macOS, AppKit uses the originating window’s mouse event and a file URL
with copying allowed outside PureViewer. The drag image uses the cached
thumbnail pixels shared with the texture upload. PureViewer draws the
gallery crop into a separate bitmap at two pixels per point, up to
1,536 × 1,536 pixels. The frame keeps the tile size and offset from the
original press in view points. AppKit gets a generic icon if no matching
preview is available. The file URL is the only item offered. During
the drag, PureViewer suspends winit’s filename registration on its open
viewer windows, including windows opened from Finder. It restores that
registration on completion, cancellation or a failed start.

On native Wayland, dragging out requires a version 3 data device manager
and a version 3 or newer seat.
PureViewer matches the pointer press and surface on the same connection
as the viewer. It offers one URI in `text/uri-list` and rejects its own
offers. A missing or mismatched native press cancels the gesture.
If the pointer and window event queues disagree, a fresh press can start
a drag after a quiet input frame in which both queues report the button
released, even if earlier press counts differed. Losing focus cancels the
gesture and clears older unmatched presses. PureViewer still tracks a
new native press in that batch until the window catches up or the queues
are idle. Touch input cannot start a Wayland file drag.
The drag icon uses a square center crop of the cached thumbnail. The
painted edge and offset from the original press round to whole surface
units. The shared memory buffer uses two pixels per unit, including at
fractional display scales, with a maximum of 1,536 × 1,536 pixels (9 MiB).
A missing thumbnail or unavailable icon surface leaves the file offer
intact. The icon is released on drop or cancellation, even if the
destination requests the URI later. The compositor and destination
determine cursor feedback.

Each tab keeps up to 100 [gallery visits](usage.md#go-back-forward-or-up)
in memory across Back and Forward. Visits store paths, occurrence identities,
viewport positions and search settings. The gallery rebuilds listings from
the loaded collection and reuses incremental search for changed queries.
History retains no result lists or thumbnails and is omitted from saved tabs.

The gallery rounds the logical window width divided by the preferred
cell size to the nearest whole column count, with a minimum of one.
Columns share the full width under the overlay scrollbar. With
[gallery styling](usage.md#thumbnail-gallery), square tiles meet the
outside edges and the chosen spacing appears only between tiles. The
frame clips the corners to a 14-point radius and draws a 1-point white
outline at 42% opacity. With styling off, each cell has an inset of half
the chosen spacing. To reuse textures through small resizes, the
requested crop edge rounds up to a multiple of 32 physical pixels,
capped at 1,024 pixels and the renderer limit.

Wayland compositors control exterior decoration and shadows. The grip
leaves known tiled and maximized windows in place. Tiling detection
depends on the window manager.

During a scrollbar drag the grid keeps painting cached cells. New thumbnail
jobs resume on release or after 100 ms without movement. Wheel scrolling
has no such delay.

Each window keeps up to 256 offscreen thumbnails, using at most one eighth
of the shared budget or 64 MiB, whichever is smaller. Nearby cells in the
active gallery take priority. The remaining space holds previously visible
cells from the most recently visited tabs first.

On a budget miss the gallery releases nearby offscreen textures, unverified
tiles and cached tab textures across windows. It retries the visible image
after those textures retire, even if an unrelated read is blocked. Further
attempts wait for an event that can free memory, such as a competing decode
finishing. Other windows may still hold memory. Entering image view, replacing
the session or changing the requested pixel size clears the active gallery’s
tiles. Opening a cell can transfer
its texture and reservation to image view until the current request ends.
A failed thumbnail keeps its position. Returning to the gallery retries it.

The gallery retains the full framing when the longer side fits within
four times the shorter side, the renderer limit and the shared memory
budget. Otherwise it keeps a sharp square crop and skips preview reuse.
Image view uses the original oriented dimensions for zoom and pan. It
polls the foreground request before painting, so an available final image
or error takes priority. A preview never adds a decoder or a file read.
Memory pressure during decoding can trigger a foreground retry after
texture retirement. If animation playback needs the preview’s memory after
decoding, the viewer keeps the first frame and retries allocation on
the next frame without restarting the load or its timer.
The preview follows its occurrence across sort changes and clears on
navigation, gallery reentry, session replacement or completion. Zoom
adjusts only when the displayed raster dimensions change. Pressing `g` to return
to the same image preserves framing, including for a reduced image.
Fit to Window follows the window size throughout the preview and final decode.

Gallery cells use the requested physical edge and the shorter source dimension
to choose a decode size before center cropping. For supported single-scan
JPEGs, MozJPEG streams at full, half, quarter or eighth resolution. The
gallery uses the smallest raster that preserves the requested crop detail
when texture and memory limits permit. Progressive, other multiscan and
four-component JPEGs use the standard decoder and its full-image limits.

For static, noninterlaced PNGs of at least 1,048,576 pixels that shrink by
at least half on each axis, the gallery averages rows with alpha-weighted
color. It also tries this path for PNGs above full-image limits. The
decoder still reads the entire stream. Interlaced PNGs, APNGs and other
formats require a full-size decode. Decoding at a smaller size saves raster
memory but does not guarantee fewer bytes read from a network share.

PureViewer opens borderless windows on both platforms. On macOS, the
renderer uses the current OpenGL view to set the native shadow on the
window being drawn, even when Finder windows overlap. Windows start
shadowless. Outside fullscreen, gallery and empty windows follow their
frame setting. Image view uses its own [shadow preference](usage.md#preferences)
and the window’s selected background, including any `--background` override.
Both platforms draw the same rounded frame over opaque image backgrounds.
Only the controls fade, so the image viewport and corner clipping stay fixed. macOS can report
the unbundled executable as `pureviewer` through NSWorkspace while the
app menu uses PureViewer. On Wayland, the app requests an undecorated
window and uses the app ID `pureviewer` for each viewer.

### Wayland window rules

To match every PureViewer top-level window, use `^pureviewer(-.+)?$` for
the app ID (class on Hyprland). Use an exact ID for a single dialog type.

| Window title | Wayland app ID |
| --- | --- |
| PureViewer | `pureviewer` |
| Settings | `pureviewer-settings` |
| Tab Manager | `pureviewer-tab-manager` |
| Edit Tab | `pureviewer-edit-tab` |
| About PureViewer | `pureviewer-about` |
| Open Folder | `pureviewer-open-folder` |
| Add Folders | `pureviewer-add-folders` |
| Custom Color | `pureviewer-custom-color` |

The folder IDs apply to the depth and hidden-file options. The desktop
provides the subsequent file chooser. The viewer context menu uses a Wayland popup without a top-level ID.
Small tab action menus render inside their owning window on Linux.
On macOS these menus use AppKit.

### macOS window dragging

For a window move, PureViewer waits until the pointer travels beyond the
click tolerance while the primary button is down. It gives AppKit the
original mouse-down event from that window. By the time a frame finishes,
the current AppKit event can have changed. Releasing the button, losing
focus or starting another press cancels the pending move. When multiple
primary presses arrive in one frame, PureViewer skips the window move
because the request cannot identify which press started it.

### Wayland frame pacing

A compositor can withhold frame callbacks while a window is hidden.
Waiting for the next frame inside a buffer swap can then prevent the
viewer from answering compositor pings. With Glow on Wayland,
[eframe 0.38.1](https://github.com/emilk/egui/blob/0.38.1/crates/eframe/src/native/glow_integration.rs#L1205-L1220)
requests a nonblocking swap. When the driver honors the request, the
event loop can process window events while winit waits for the
compositor's frame callback to schedule the next redraw.

### Hyprland window movement

Hyprland can report tiled edges and set the Wayland maximized flag on a
floating window to suppress client-side decorations. A background worker
identifies the viewer in the Hyprland client list and follows floating
mode events. Only a confirmed floating window with internal `fullscreen`
mode zero can ignore that maximized flag for gallery sizing. Nonzero
modes cover maximization and fullscreen. The separate `fullscreenClient`
field describes what the client sees.

Hyprland’s [fullscreen event](https://wiki.hypr.land/ipc/) has no window
identifier, so the worker checks the client list again. If it cannot
identify a unique mapped native window or loses its connection, PureViewer
allows ordinary window moves and respects the Wayland maximized flag.

### Finder windows on macOS

The app handles Open Documents Apple events while winit retains its
AppKit delegate and native Quit menu. A launch-time request uses the
first window only on a launch without arguments. A command-line selection
or stdin stream keeps that window even while waiting for the first path.
Each other request creates a separate egui viewport. Windows share the
process image budget and have their own discovery, loader, navigation
and view state. Worker completions request a repaint of the originating
window.

Closing the first viewer releases all its tabs. If other windows remain,
the root viewport stays hidden to keep the event loop running until
the final window closes.

### Collection tabs

Each window draws one [active tab](usage.md#collection-tabs). Switching
keeps the session and its gallery position in memory. The window cancels
outstanding image and thumbnail requests, stops playback and releases
full images after painting. Only the visible gallery page is eligible for
the window’s offscreen allowance. Closing a tab releases its textures.
Inactive tabs retain path indexes and search results outside the pixel
budget. Large collections increase memory use even when hidden.

Returning to a gallery checks retained cells only as they become visible.
The same four worker slots check file identity, length and timestamps
before reuse, including in fully watched folders. Until then, cells show
a placeholder. A matching version and pixel size avoid another decode and
texture upload. A mismatch or missing version triggers a normal load.
Folder changes and Hard Refresh still invalidate the affected cells.

Each accepted gallery thumbnail can supply a filtered center crop for the
tab list. The viewer displays 92 × 92 pixel crops in 30-point squares.
The first three available samples stay with their occurrences.
Showing the list never schedules reads or decodes. A folder refresh drops
samples whose tiles are no longer cached, avoiding additional metadata
lookups. Inactive previews can reflect the last visit until reconciliation.

All tabs and windows sharing an image budget share a filmstrip allowance
of 1/64 of that budget, capped at 8 MiB. Each sample reserves 67,712 bytes
within both limits through its last paint. The default budget fits three
samples for each of 40 tabs. When the allowance cannot fit two standard
samples, the viewer uses 30 × 30 pixel crops at 7,200 bytes each.
A visible thumbnail or image that runs short of memory can evict the
samples across all windows before retrying. If animation playback needs
that space, the loader keeps its decoded first frame until the textures
retire. If a thumbnail or foreground image load reports a different file
version or fails, the viewer drops stale crops for every occurrence of
that path in the same tab, including offscreen cells.

The window continues draining an incoming pipe and any running discovery.
Each tab receives only its own results. Inactive tabs with Live Updates enabled retain native
subscriptions and coalesce changed names. File checks resume on return.
A quiet, covered tab needs no scan. Lost notifications and interrupted
refreshes use the [refresh path](#folder-notifications). Uncovered inputs
retry after 120 ms on the tab. Explicit Refresh skips the delay and
checks every input. [Date sorts](#selection-discovery) can continue
while the tab is hidden. The gallery applies the latest result on return
so it can update the selection and scroll position together.

### Recovery storage

[Restore previous tabs](usage.md#restore-previous-tabs) saves one
`previous-tabs.json` beside the preferences file. The 1 MiB limit applies
to reads and writes. The viewer keeps the ordered absolute paths supplied
to each tab before expanding directories. The record excludes image data,
thumbnails, expanded folder listings and stdin. The file is unencrypted.
Malformed or oversized records are ignored.

A private temporary file replaces the record atomically under the same
lock used by Settings. Separate processes serialize their exits and the
last successful eligible write wins. The viewer retries a busy lock for
up to 100 ms. A timeout, oversized record or failed replacement leaves
the old record intact. Disabling recovery removes the file and changes a
generation value to reject stale exit writes.

When macOS quits several windows together, PureViewer chooses the most
recently focused eligible window before attempting a single write. If
that write fails or Settings rejects it, no other window takes its place.

The active restored tab gets the first of two discovery slots. Galleries
stream through the normal sort and search pipeline except with Shuffle.
Each new batch is checked for the saved path. A matching source position
wins over an earlier duplicate. A saved image view still waits for the
worker to resolve its selection before showing or recording an image.
Tabs closed during discovery keep their original inputs and any pending
selection. On slow storage, the first image may take longer. Two stalled filesystem
calls can delay further discoveries in that window. Switching or closing
tabs remains available. A missing path is never searched for elsewhere.

### Saved galleries storage

[Saved galleries](usage.md#saved-galleries) are stored in the private
local `saved-galleries.json` file beside the preferences file. The
library has an 8 MiB read and write limit. The file is unencrypted and
can contain absolute paths, tab names and search text. Folder inputs
are stored as paths with their discovery depth.

A write holds a separate library lock and checks that the file still
matches the copy Quick search loaded. The viewer reports a conflict if
another window changed it. Reopen Saved galleries to load the latest
copy before retrying. Atomic replacement keeps the old library intact
if a write fails. Opening uses the same discovery queue as
[recovery](#recovery-storage).

### Native Open dialogs

PureViewer uses separate file and directory requests through `rfd`.
On macOS, both use AppKit’s multi-selection open panel. On Linux, the
XDG portal receives a request for multiple items, with directory mode
enabled for folders. The installed chooser controls which combinations
it supports and the order it returns. Click order may differ.

With [picker locations enabled](usage.md#open-files-and-directories),
PureViewer checks the requested directory on a worker before passing it
to `rfd` as a hint. A failed check or a wait of 150 ms leaves the dialog
at its platform default. Each window allows one outstanding check per
picker kind. A blocked check prevents further hints of that kind until
the filesystem returns. The XDG portal receives `current_folder`.
On macOS, `rfd` passes the directory URL directly to the AppKit panel.
A stalled share can still delay the dialog if AppKit accesses it.

The preferences file stores each directory as hexadecimal path bytes.
Anyone who can read the file can recover these paths. Clearing or turning
off the feature changes the generation under the preferences lock so an
older dialog cannot put a path back. If another writer holds the lock,
PureViewer retries for up to 150 ms, then opens the selection without
saving the location. Each picker has a separate revision, so a delayed
retry cannot replace a newer choice made in another window.

If the portal is unavailable, `rfd` can fall back to Zenity with
`--multiple`. Zenity separates selected paths with newlines, so use the
command line for file or folder names containing line breaks. An empty
result leaves the active tab unchanged.

### Selection discovery

Finder requests, CLI paths and drops resolve
off the UI thread, with up to two discovery workers per window and one
pending request per tab.
A replacement can start while one older scan waits on the filesystem. If
both workers are busy, each tab holds its newest request until active. A
superseded scan stops at its next filesystem boundary and its result is
discarded. Calls already blocked in the operating system may still delay a
queued selection until a worker frees up.

Discovery workers queue the first available occurrence for progressive
loading and can extend each queued batch until the viewer takes it.
Folder and explicit path discovery use batches of up to 256 entries for
progressive sorts. Original and stdin use up to 32. The viewer drains
each queue within a path budget and checks a 1 ms time budget between
batches. Original can display paths as they arrive. Recursive traversal
keeps one open directory iterator per depth and follows filesystem order.
The session retains source paths. If a root read fails after yielding
images, a directory error placeholder follows the available images.

Gallery sessions can publish **Name**, **Folder, then Name**, **Newest first**
and **Oldest first** before discovery finishes. Workers sort incoming runs
off the UI thread, merge them into the sorted results and coalesce
publications. An in-flight metadata read can delay publication. When
switching from Original to a progressive sort, the gallery keeps its
current visible prefix and buffers later arrivals until a sorted result
covers that prefix. Sorted launches directly into image view and Shuffle
wait for complete input. The order uses source positions for identity and
ties, so duplicate paths stay distinct and Original restores the source
order without revisiting the filesystem. A Newest first or Oldest first sort reads
filesystem modification time once per occurrence, with missing times
last. **Original order**, **Name**, **Folder, then Name** and **Shuffle**
skip those reads.

After discovery the information overlay waits 150 ms before showing
order changes or refresh activity. It samples sort progress every 100 ms.
**Name** and **Folder, then Name** advance after each initial run of up
to 1,024 entries and count output in blocks of 4,096 during the final merge.
Retired slots and directory errors can make output offsets differ from
visible counts.
In that case the final stage shows **Sorting…** without a fraction.
To measure a loaded order change using synthetic numeric filenames, run
`cargo test --release --bin pureviewer measure_name_progress -- --ignored --nocapture`.

As batches arrive, the gallery tracks the reader's place by occurrence
and keeps the current occurrence selected. While following the top it
tracks the first cell instead. An explicit menu sort brings the selected
occurrence into view, and returning to Original keeps the scroll position.

Each window allows two simultaneous workers for order changes, with one
sequential reader per date sort. The viewer reserves one slot for the
active tab. A stalled background read or a cancelled read still in
progress can therefore delay other background sorts. Switching tabs can
leave both readers in filesystem calls. A waiting foreground sort gets the next
available slot when a reader returns. Original order remains available
immediately.

A quiet live feed releases its worker. When a date sort yields, the tab
keeps its keys, including missing dates, and the latest sorted result.
Memory for this metadata grows with the total number of entries across
open tabs. There is no fixed byte limit for it.
The next read resumes from the first unread occurrence. Pending edits
invalidate the affected keys and removals keep their source positions.
The viewer discards queued path copies when pausing. Replacing the
request or closing the tab discards its results, even if a blocked call
returns later.

Recursive traversal rechecks a child directory's type before opening it.
The walk reflects the filesystem as it reads it, so filtering and opening
can see different states during concurrent changes. Native Wayland drops
use local file URIs and keep the 64 KiB transfer limit.

### Gallery search

[Gallery search](usage.md#search-the-gallery) compares the stored filename
or path using a literal substring. Both sides use Rust’s Unicode lowercase
conversion unless Match Case is enabled. Matching uses lossy text for
non-UTF-8 names and performs no Unicode normalization. Relative paths stay
relative. The matcher never lists a directory, opens a file or reads its
metadata. Visible thumbnails still load normally.

The session scans up to 65,536 consecutive published positions per pass,
checking a 4 ms time budget every 256 positions. During reordering it can
also check the selected occurrence beyond this range. A new query replaces unfinished
work. Matches can appear before the full count is available. The filter
keeps a match decision per source slot and a list of positions in the
published order. Reordering reuses those decisions and checks renamed
paths again. While rebuilding the list, a matching selected occurrence
can appear at the end until the scan reaches its position. The active tab queues live
changes and holds new sort results while the rebuild catches up. Search
still advances, so a stream of arrivals cannot keep restarting the scan.
A held pointer target or open menu also pauses updates to the displayed
matches. During the rebuild, the viewer keeps the most recent navigation
key until adjacent matches are known.

### Folder notifications

Turning off Live Updates releases the tab’s subscriptions and discards
queued changes. The discovery worker still records folder inputs for
manual refreshes. If registration finishes after a pause, the tab drops
that subscription even if updates have already resumed. Resuming requests
a fresh check of every root after discovery. Saved and recovered tabs
without a pause setting default to live updates.

With Live Updates enabled for a shallow directory or selection, the discovery worker registers
native notifications before enumerating the directories. Events apply
only to direct children of the subscribed folders.
Repeated roots and aliases with the same canonical directory share a
registration. Folder changes apply to the occurrences contributed by
that folder. Explicit file arguments have their own occurrences.

The viewer processes queued names after discovery and matches them
within their originating roots. The worker compares each affected
root’s device and inode with the original directory before reporting a
change. An unavailable registration leaves discovery usable, and a
detached or replaced root retains its previous entries while reachable
roots can continue receiving changes.

Recursive and positive-depth sessions register each eligible directory
before listing it. Discovery and Refresh use the same traversal, so there
is no preliminary counting walk. The process shares a trial budget of
4,096 device and inode pairs across windows. Empty directories count.
Repeated arguments replay one walk. Overlapping inputs keep independent
routes to shared canonical directories. Depth zero installs no watches.

On Linux, tabs in one window share a `notify` inotify instance and
non-recursive marks. Removing one subscription leaves the others in place.
The inotify event loop also handles registration. A stalled registration can
delay notifications throughout that window. Other collections wait up to
25 ms for registration access, then keep browsing as snapshots. Further
inputs skip that wait while registration stays busy. Refresh retries it.
A second process-wide ceiling conservatively counts up to 4,096 recursive
mark reservations, including those shared across tabs. If a bind mount
presents a watched inode under another canonical path, the additional
root stays a snapshot to preserve the original route. On macOS, recursive
FSEvents can use up to 64 recursive root streams per collection.
Adding the same root with different folder options can require a separate
stream. Adding the same path with identical options skips that input.
Each shallow batch uses one subscription for all its roots. Streams
share a serial dispatch queue, so adding a tab leaves existing streams
running. Additional roots beyond capacity open as snapshots. Events are
matched against the directories reached by the walk. Discovery and live
events use each batch’s own rule for dot-prefixed names. Platform-specific hidden
attributes do not affect eligibility. The walk skips descendant directory
symlinks and folders outside the requested depth.

A failed subscription, incomplete walk or exhausted budget retires the
affected root’s registrations and leaves its images available. Shared
registrations stay active. Native teardown runs off the UI thread and
holds reservations until release. A new scan can reuse the previous
root’s reservations. Both Refresh actions retry coverage before listing.
The status panel reports coverage by input when file information is shown.

A window shares two file-check workers and one teardown worker across
its tabs. Discovery registers folders before listing but holds path checks
until the active viewer accepts the subscription. Pending names in an
inactive tab wait until the tab resumes. A check already in progress can
finish. When one check stalls, the other
worker can still handle an independent directory. If both workers stall,
updates can wait. Initial discovery can also wait for directory metadata.

A paired shallow move can preserve the occurrence if the source is gone
and the destination qualifies. Recursive sessions check individual file
names incrementally. A change to a watched directory or an incoming
subtree triggers reconciliation of the affected roots. When a shallow
subscription is replaced, the viewer drains completed checks and rechecks
folders with unfinished work. A loss signal without a location or an
overflowing queue can require checking all covered roots.

On macOS, the [experimental rescan switch](usage.md#preferences) suppresses
ordinary FSEvents `MustScanSubDirs` hints and redundant modification
notifications for watched directories. The same event can still trigger
an individual file check. Dropped events, overflow, mount or root changes
and structural changes still trigger recovery. The window shares the
setting across shallow and recursive watches, including inactive tabs.

There is no polling or focus scan. Remote changes can go unreported. Separate notifications, including the usual
macOS rename events, cannot establish identity. The worker checks those
names independently. On case-insensitive macOS volumes, when both
spellings are reported, it checks the stored name to retire an obsolete
ASCII spelling of an ordinary file with one link. This check excludes
symlinks, hard links and changes involving non-ASCII case folding.
Use Refresh if a spelling change was missed.

The sort worker keeps earlier keys and merges changed entries and new
paths into the previous order. A later save refreshes just the affected
modification time. Stale results cannot undo a newer change. Removing a
file releases its path and leaves an empty slot so other occurrences
keep their identity. Single and overlapping folders keep a flat list of
hidden positions. With repeated folder arguments, growing lists split
into blocks of up to 256 positions. Inserting a file into an earlier
argument can then shift a whole block by changing one offset. The cost
still grows with the number of later blocks. Slot and order storage can
grow with the number of distinct arrivals during a long session.
Reopening the collection releases that history.

A close after writing or a paired move destination can trigger an
immediate check. Other writes normally wait for 200 ms of quiet per path,
with a one-second limit on deferral. Incomplete files and failed visible
thumbnails or open images get up to four retries with increasing delays.
Offscreen images still wait for a visible cell before thumbnail decoding.

Closing a window or replacing its session drops the receiver and
releases native registrations in the background, independently of any
blocked file read. A window defers new registrations while two or more
setups or retirements are outstanding. Retirement includes native
teardown and outstanding file checks. Healthy subscriptions have no
tab-count limit. A new collection without coverage can still browse and
use Refresh to retry registration.

Each subscription can queue 1,024 paths for checking and 256 ready changes for
delivery across its roots. The viewer can hold another 256 changes per
group of inputs during input or while a sort catches up. At capacity, fresh names take
priority over retries. Detected
loss can trigger background reconciliation, including overflows and
native rescan requests. Recovery can re-establish watches when the
viewer detects that a root has returned. Overlapping refresh requests
are combined, newer events are retained, and replacing the session
discards its outstanding refresh work.

Manual Refresh works without a watch. Within each group of inputs, each
distinct argument path gets one walk with that group’s depth and hidden-file
options. The viewer applies changes by argument position and relative path.
The original selection retains independent occurrences for overlapping
roots and repeated arguments. Overlapping added paths contribute at most
one occurrence of each path, and only when that path is absent from the
original selection. Files with the same name at different paths stay
separate. A move found by scanning counts as a removal and an addition.

Up to two workers can compare roots concurrently per input group.
Each window has four worker slots. Cancelled jobs keep their slots until
their file calls return.
Workers receive the previous index in pages of 2,048 and send changes
in batches of 256. Temporary storage scales with the files and directories
in those roots. Date sorts can require metadata checks across the tree.
Refresh compares dates already read by a pending sort, even before the
gallery shows that order. If a date lookup is in flight when Refresh
takes its baseline, the sort checks that entry again.
The worker rechecks directory identities after the walk and discards
changes below failed or replaced directories. A walk is not atomic.
Use Refresh again for changes made during a scan.

Hard Refresh cancels pending image reads. When Live Updates is on, it
requests new coverage even when registration appears healthy. Each root’s
first successful listing invalidates cached images regardless of file
version. A follow-up listing covers changes during registration and
uses ordinary version checks. Explicit files outside the traversal depth
reload without listing their parent directories.

If a supplied root now resolves to a different device, Refresh treats it
as unavailable. This keeps the previous entries when a mount disappears
and reveals the local mountpoint underneath. Reopen the folder to adopt
an intended mount with a different device ID. This check spans refreshes
only for the supplied roots. If a nested mount disappears between walks,
the next scan can see the directory underneath and remove prior entries.
Open the mount itself as a root to keep its original device check.

There are no periodic scans or scans on window focus.
Native notifications can omit changes silently, especially writes
from another client on a network share. Use
[Refresh](usage.md#open-files-and-directories) for these missed changes.

## Window transparency

The **Transparent** background asks the compositor to show what is behind
the viewer. A framebuffer without alpha displays black and preserves the
saved setting. Wayland compositor rules for blur and fullscreen can change
what shows through. PureViewer leaves those rules to the compositor.

## Progressive stdin

Stdin path reads and shallow directory expansion run on a worker. Folders
use the same bounded batches as other selections. The viewer drains
batches within a per-frame path budget, then repaints to continue. The
[same ordering rules](usage.md#sort-a-collection) apply to folder and
stdin launches. EOF marks the end of stdin discovery. With
neighbor prefetch enabled, the existing neighbor lookup can scan past many
repeated paths while looking for distinct neighbors in a large selection.

## Window ordering and pinning

On macOS, each viewer requests a floating or normal window level on its
own viewport, including Finder windows. The checkmark reflects the
requested level. The windowing library provides no readback. Ordering
among floating windows, Mission Control, other Spaces and other apps'
fullscreen windows remain under macOS control.

Wayland has no general keep-above request. On Hyprland the
[layout observer](#hyprland-window-movement) also checks for version
0.57.2 and a unique stable ID with known pin state. Only a floating,
windowed viewer qualifies. The worker rechecks identity, visibility,
layout and pin state, then requests an explicit enable or disable by
stable ID. The snapshot and request are separate, so switching workspaces
between them can still move the viewer. A successful reply alone cannot
confirm a change. The worker reads the same window's state again and
follows external pin and layout changes. The action is unavailable while
awaiting confirmation or when support or state is uncertain. An open
menu keeps the row in place but disables it during a recheck. An event
arriving during the final check cancels the request. Reopen the menu
to check the current state before trying again.

See [Keep a reference visible](usage.md#keep-a-reference-visible) for the controls.

## Classic action buttons

Use `dialog::Action` for commands. Choose `Primary` for the main action,
`Secondary` for peers and dismissals, and `Risk` for actions such as
closing a tab. Reserve `ConfirmDelete` for the final button that confirms
deletion. Its solid red fill darkens on hover.

Wrap standard buttons with the role, for example
`ui.add_enabled(valid, Primary.button(egui::Button::new("Choose Folder…")))`.
Disabled actions use the neutral palette. Classic panels use
`dialog::DISABLED_ALPHA` to keep disabled labels legible.

For custom painting, call `Secondary.style(ui, Some(&response))` after
interaction. Use its `fill`, `ink` (including icons) and `border(&response)` together
so the focus outline remains visible during hover. Keep menu navigation,
toggle states and selected values separate from action roles.

## Text rendering

All windows share egui’s font selection. PureViewer tries the bundled
fonts first, including the menu symbols. The first missing character
starts a background lookup of [installed fonts](install.md#text-fonts).
A box may appear briefly until the viewer redraws the text. Subsequent
lookups use the same system font provider and egui caches the results.

PureViewer requests a Japanese font before other system fonts so shared
Han characters keep Japanese forms regardless of label order. The system
may select a different face depending on its font configuration. Other
faces can supply characters missing from the Japanese font. If no suitable
glyph is available, a box remains in its place.


## Desktop dialogs and context menus

Each dialog uses an immediate egui viewport keyed by its owner and dialog
kind. The draft stays with the viewer. On Wayland, a press in the blocked
viewer presents the draft in a fresh viewport because winit 0.30 does not
raise an existing Wayland window on a focus request. The compositor controls
placement. The embedded dialog path remains available to single-viewport
integrations.

The macOS context menu tracks an AppKit menu on the main queue after the
current frame. A ticket identifies the command list that opened it.
On Linux, the optional PangoCairo renderer uses system font fallback and
a shared-memory buffer for the Wayland popup. The popup uses a right-click
serial from the viewer surface and asks the compositor to flip or slide
it at screen edges. The connection follows the viewer across collection
changes. A missing seat, unrecognized parent, missing press or insufficient
reported display size leaves the embedded scrollable menu in charge.
The popup currently uses one seat and rounds fractional scale up for
the buffer.
