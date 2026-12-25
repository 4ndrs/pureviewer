# What should a waiting gallery cell show?

[Issue #133](https://github.com/4ndrs/pureviewer/issues/133) · Research against
`32f7a40b1682abe39b63ea39f7f49e211e734a2a` · No application changes

**The owner chose C, a delayed three-dot wave.** Start with a neutral
tile and move the dots vertically from left to right only when there is
still no usable image. The [original priority](https://github.com/4ndrs/pureviewer/issues/133#issuecomment-8033116041)
was to distinguish empty cells from the dark background while preserving
the visible work budget. This feedback does not advance recognizable
pixels. Keep the existing sharp preview transfer, worker limits and
memory cache. The motion and timings below are prototype choices.

## Visual comparison

Open [previews-prototype.html](previews-prototype.html) directly in a
browser from this research checkout. The throwaway page uses repository
assets and in-memory state. **All waits are simulated.** Use the bottom
arrows or ← and → to replay the same scene. A link can end in
`?variant=A`, `?variant=B` or `?variant=C`.

| Choice | Waiting cell | What to look for |
| --- | --- | --- |
| A · Current dark | Solid `#161616` | Are the cell boundaries lost against black? |
| B · Neutral still | Solid `#303030` | Is the grid clear without drawing attention from ready images? |
| C · Delayed wave (default) | On B’s fill, three dots rise and settle in sequence after 350 ms on active empty cells | Is the wave easy to see without distracting from nearby images? |

1. Start on **Cold**, **Slow**. Switch variants before all the images
   arrive. Four simulated workers finish in 1,500–2,099 ms each. Replay on
   **Fast** (6–10 ms per cell) and watch for flashes.
2. On C, scroll rapidly or use **Jump ahead** several times. Motion stops
   while scrolling. The trial waits for 120 ms of quiet and a fresh delay
   before dots can reappear. Try **Reduce motion** too. The system preference
   forces static feedback.
3. Compare **Warm · Sharp** with **Warm · 16 px**. The second enlarges a
   small raster with ordinary interpolation for comparison. Look for lost
   text and false detail in the grid. These are hypothetical hits.
4. Select **Image** on C with **Cold** or **Crop only**. After 150 ms the
   same wave appears larger in the center. Try **Next image** mid-wave.
   The old cue should disappear immediately and the new wait start fresh.
   The simulated final takes 35 ms or 2.2 s. With reduced motion an empty
   image view shows a static “Loading…” label instead.
5. On C, **Warm · Sharp** and **Warm · 16 px** show the whole frame without
   a cue. Switch to A or B to compare a static loading label. The toolbar
   and **Replay** start from the selected cache mode. Opening a specific
   ready gallery cell can still transfer its preview. Square crops never
   stand in for the whole image.

Every ninth cell represents an available original and can open. The rest
are square extracts from the documentation gallery and stay in the grid.
The page simulates a transfer by resampling the original into a fresh
canvas at the chosen preview size. It uses the original aspect for every
stage and paints the pending fill only behind empty cells. The browser
never receives an actual cached viewer texture. The page models timer
cancellation, visibility and swaps. It does not
exercise native decoding, GPU uploads, memory eviction, errors, EXIF,
animation playback or real timing. The simulated warm set resets on replay
and gallery reentry.

## What already works

- [Gallery painting, scheduling and thumbnail construction](../../src/gallery.rs)
  use gray 22 for absent, retrying and incomplete cells, a cross for
  failures and a separate selection stroke. Four active jobs per window
  serve visible cells. Cancellation may take time. A drag defers new work
  until release or 100 ms of inactivity. The
  [offscreen cache](../technical-notes.md) retains up to 256 nearby images
  within one eighth of the shared budget or 64 MiB per window, whichever
  is smaller. Cache hits need no new file reads.
- [#68](https://github.com/4ndrs/pureviewer/issues/68) already has an
  implementation. A thumbnail can keep its oriented full frame when the
  long side fits four times the short edge, the renderer and the budget.
  Otherwise it keeps a sharp square. Opening a cell transfers only a
  matching occurrence with original dimensions. [Image view](../../src/main.rs)
  polls the foreground load before using a preview. Final or error wins,
  including a terminal reduced result. Keep the
  [150 ms loading delay](../../src/placeholder.rs) and original coordinates
  for fit, zoom and pan. Decoding the visible region at high zoom
  ([#14](https://github.com/4ndrs/pureviewer/issues/14)) is separate.
- Keep the existing EXIF transform, alpha and first animation frame.
  Never reconstruct missing edges from a crop. A gallery still must not
  start a second playback clock. Bind any cue to the current session,
  occurrence and request, never just a reused cell position or path. Clear
  it on cancellation, replacement, completion and failure. Extend the
  [preview tests](../../src/gallery_tests/preview.rs) for duplicate paths,
  resorting, stale completions, fast final/error and reduced motion. Leave
  order-change feedback to [#186](https://github.com/4ndrs/pureviewer/issues/186).

B changes only the pending fill. Preserve the stroke, animation badge
and error cross. B adds no scheduled wakeups, pixel buffers, decodes,
source reads or cache writes. C adds a bounded cue. Each dot rises and
settles with eased motion on a 900 ms cycle. The second and third dots
start 110 and 220 ms later. The lift is 6 CSS pixels in a cell and 10
in image view. Two cycles per dot end after 2.02 s at most, then the
dots stay still. Completion or cancellation removes them immediately.
No cue runs over a preview in C.

In a native trial use a single window deadline for the next eligible
job and share animation ticks while visible, focused and still. Stop
on occlusion, motion reduction or scroll. Leave queued cells and retry
delays static. Overlapping jobs can extend the burst. Check idle redraws
and power separately from this browser animation.

## Local decode probes

macOS 27.3 arm64, local files, release build, one worker. A private harness
copied [loading](../../src/loading.rs), [memory](../../src/memory.rs),
animation, the native adapters and the gallery's `thumbnail` function at
the revision above. It used the locked codecs, egui 0.38.1, a 512 MiB
budget, renderer limit 16,384 and edge 192. Each row used a fresh process
per mode and six serial calls on the same file, dropping each result. Time
covers a call through disposal with `Instant`. CPU is process user plus
system time divided by six, including startup. RSS is process peak via
`wait4`. No OS or disk cache flush. **First means an empty application
cache, with filesystem cache state unknown.** Repeats force another decode
to isolate that cost. An actual retained gallery texture skips this path.

Inputs were 3840 × 2160 RGB8. The synthetic screen was a 16 × 12 grid of
240 × 180 cards with diagonal repeating color ramps, dark gutters and
two rows of gray dashes. A second local control used
[the repository screenshot](../../assets/gallery-still.webp) enlarged
to cover 3840 × 2160 and center cropped. ImageMagick 7.1.2-34 stripped
metadata, used JPEG quality 90 with 4:2:0 and interlace none or plane,
and PNG24 with compression level 0 and interlace none or PNG. This is a
small format comparison. It cannot establish collection-wide hit rates.

| Synthetic input | File bytes | Gallery first / repeat median ms | Gallery CPU ms / RSS MiB | Image first / repeat median ms | Image CPU ms / RSS MiB |
| --- | ---: | ---: | ---: | ---: | ---: |
| Baseline JPEG | 1,157,374 | 18.9 / 9.7 | 13.4 / 8.1 | 15.9 / 11.9 | 13.2 / 64.1 |
| Progressive JPEG | 1,113,227 | 61.6 / 36.2 | 40.3 / 88.2 | 37.7 / 30.2 | 32.2 / 87.9 |
| Ordinary PNG | 24,898,136 | 54.7 / 57.0 | 56.6 / 7.5 | 31.1 / 28.6 | 29.7 / 62.2 |
| Adam7 PNG | 24,900,031 | 66.4 / 62.3 | 61.7 / 62.6 | 55.2 / 52.1 | 53.0 / 62.2 |

The screenshot repeat medians in the same order were 9.9, 47.2, 73.8
and 66.7 ms for gallery, and 14.5, 41.0, 36.7 and 62.2 ms for image
view. These are CPU-side proxies for usable output. The gallery path
produced a 342 × 192 color image with a 525,312-byte reservation. Image
view produced a full RGBA raster. No queueing or display presentation was
timed. An ordinary PNG gallery decode saved considerable peak memory but
took longer than opening the whole image. Generating it in front of a
foreground open would delay final quality.

### What happens when four workers fill a grid?

A separate Rust harness kept 50,000 synthetic path names in memory.
Only the two 16-cell viewports and four interrupted files existed on
disk. They were 36 local copy-on-write clones of the same ordinary
4K PNG with distinct file identities. This limits disk use and favors
cache reuse. The test excluded directory enumeration. It used the same
thumbnail function and budget with a simulated scheduler that started
one thread per request and refilled up to four slots as results arrived.

| Median of five trials, ms from request | First ready | Half ready (8) | All ready (16) |
| --- | ---: | ---: | ---: |
| Empty application cache, first page | 54.4 | 126.7 | 251.6 |
| Jump to last page, timed from cancellation | 54.1 | 123.1 | 250.1 |

For the jump, cancel four other jobs 15 ms after dispatch, discard
their results and reuse each slot only when its job returns. The new
page took about as long here. A stalled remote read or a different
codec could hold those slots much longer. Even with this fast local
source the grid took about a quarter second to fill. Most pending cells
were queued. An immediate static tile addresses that wait without needing
a timer per cell.

Returning to the retained first page took zero decodes. Both pages held
16,809,984 bytes of reservations. The median for 16 lookups in the
harness's in-memory map was under 1 µs, a lower bound excluding texture
handling and painting. These milestones count CPU-ready thumbnails.
They do not measure screen presentation, recognition or an actual scroll.
A large physical collection with diverse screenshots remains untested.

### Can the same stream give earlier pixels?

A separate C control used libjpeg-turbo 3.2.0 and libpng 1.6.59, RGB
output at original dimensions, six local file opens per case, median of
the last five. The early path timed the indicated milestone and then
finished **the same stream**. Final-only disabled the milestone and
extra output pass. The libraries and output differ from the Rust paths.
Compare columns within a row. Small differences can be noise.

| Synthetic input | Milestone | First ms | Final with milestone ms | Final only ms |
| --- | --- | ---: | ---: | ---: |
| Baseline JPEG | First 270 rows | 1.6 | 13.1 | 13.7 |
| Progressive JPEG | First scan rendered to RGB | 10.9 | 39.8 | 30.6 |
| Ordinary PNG | First 270 rows | 4.3 | 32.1 | 31.8 |
| Adam7 PNG | End of first pass | 4.1 | 81.9 | 82.5 |

- A top eighth says little about a centered subject. It omits even the
  center row. Single-scan [scaled JPEG](../../src/loading/reduced_jpeg.c)
  and [averaged PNG rows](../../src/loading/reduced.rs) already reduce
  gallery memory where supported. Arbitrary rectangular tiles are not
  independently available through those paths. No extra pass for a strip.
- [Buffered JPEG output](https://raw.githubusercontent.com/libjpeg-turbo/libjpeg-turbo/main/doc/libjpeg.txt)
  keeps coefficient data and can emit successive scans. Here the extra
  pass added about 9 ms to the median final and raised average CPU from
  32.3 to 40.8 ms. The current scaled adapter rejects virtual block arrays.
  A new progressive path would need explicit budget and cancellation work.
- [Adam7](https://www.w3.org/TR/png-3/#8Interlace) first supplies a
  480 × 270 sample lattice, one pixel per 8 × 8 block. The C probe
  collected samples without filling gaps or uploading them. The locked
  [png reader](https://docs.rs/png/0.18.1/png/struct.Reader.html#method.next_interlaced_row)
  exposes pass rows. Consider a separate trial only if slow interlaced
  inputs are common. The ordinary PNG has no such pass.
- [#15's embedded JPEG probe](https://github.com/4ndrs/pureviewer/issues/15)
  reported 0.14 ms for a repeat miniature decode on macOS, excluding
  extraction. Neither stripped fixture contains one. For future trials
  accept only bounded, validated data already in hand. Reject mismatched
  aspect or uncertain orientation, corrupt data and unavailable ranges.
  A stale thumbnail can still match dimensions. Avoid a second source
  open or speculative read. A full reread of the ordinary fixture alone
  would request another 24,898,136 bytes before client caching.

## Repeat visits and privacy

| Option | Useful when | Cost or limitation |
| --- | --- | --- |
| Existing sharp texture | Matching in-memory hit | Already budgeted. Best detail and zero new I/O. |
| At most 16 × 16 RGBA | Generated from an existing oriented result and retained beyond sharp eviction | Up to 1 KiB raw per entry or 256 KiB for 256, excluding keys and uploads. No cold benefit. Compare the soft enlargement before revisiting [#15](https://github.com/4ndrs/pureviewer/issues/15). |
| [BlurHash](https://raw.githubusercontent.com/woltapp/blurhash/master/Algorithm.md) | Very small stored approximation | 28 characters for 4 × 3 RGB components. Needs reconstruction, dimensions and separate alpha handling. |
| [ThumbHash](https://evanw.github.io/thumbhash/) | Compact approximation needing alpha | Optional alpha and approximate aspect. Still needs reconstruction and exact original geometry. Both hashes can reveal content. |
| [Desktop PNG](https://specifications.freedesktop.org/thumbnail/latest/thumbsave.html) | Compatible Linux cache hit after a memory miss | Lookup, permission and freshness checks, PNG decode and potential remote metadata reads. A short edge below the cell target needs refinement. |

Keep **zero new persistent bytes** in this slice. No scan or background
population. If [#98](https://github.com/4ndrs/pureviewer/issues/98)
proceeds, test opt-in read-only reuse independently. Check readability
before access, canonical URI, timestamps including fractional precision,
available size and source identity, dimensions, orientation and decode
bounds. Treat ambiguity, edits, deletion and permission changes as misses.
Drop stale in-memory entries. Any future writes need a private local cache,
atomic replacement, explicit byte and age limits, eviction, purge and
opt-out. Never write into source folders or shares or delete another
application's files. Keep paths and content out of logs.

## Remaining evidence before implementation

- **Mounted Samba pending.** Use the same synthetic byte streams on
  local and mounted storage, verify identity without prewarming the
  first read, record link type and cache conditions, and separate the
  first application visit, repeated decode and true texture hits. Add a
  larger synthetic screenshot collection and representative JPEGs. Report
  macOS and Gentoo separately. Count logical reads, opens and metadata
  requests separately from measured wire bytes.
- Measure time from navigation to the first recognizable **presented**
  image and to final quality, first useful grid, input latency, canceled
  work, CPU, peak memory, GPU uploads, redraws and power. Include cold,
  repeat, fast scroll, scrollbar drag, hidden and idle windows. Check
  light and dark backgrounds, reduced motion, transparent and animated
  images, rotations, failures and pressure on the shared budget.
- Check C’s movement and timing during real stalls. Review whether a
  soft warm preview improves recognition over waiting for the sharp one.
  Keep the no-added-blur decision until that review.
