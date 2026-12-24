# How much space should separate gallery thumbnails?

[Issue #109](https://github.com/4ndrs/pureviewer/issues/109) asks whether wider
gaps would make it easier to grab the window. **Keep Compact as the default.**
Try Comfortable first if the current gap is hard to grab. It doubles the target
width for a loss of four points of image width. Offer Spacious only if the
wider target helps in hands-on testing. At the smallest preferred size it
can leave nearly a quarter of each cell empty.

## Compare the three gaps

Open [the throwaway prototype](spacing-prototype.html) in a browser from
this checkout. Use ← and → or append `?variant=A`, `?variant=B` or
`?variant=C`. Use + and − to step through the [six cell sizes][usage].
Scroll, click to highlight a thumbnail, then press in the gap beside it
and drag across it. The readout should keep reporting a window drag.
Try again from the thumbnail. The [gallery still](../../assets/gallery-still.webp)
repeats to make a scrollable grid. The browser simulates a floating window
and reports press targets. It cannot verify native drags or decode speed.

| Variant | Gap | Outer inset | Image edge at 128 / 256 / 512 pt cells | Background at those sizes |
| --- | ---: | ---: | ---: | ---: |
| A · Compact | 4 pt | 2 pt | 124 / 252 / 508 pt | 6.2% / 3.1% / 1.6% |
| B · Comfortable | 8 pt | 4 pt | 120 / 248 / 504 pt | 12.1% / 6.2% / 3.1% |
| C · Spacious | 16 pt | 8 pt | 112 / 240 / 496 pt | 23.4% / 12.1% / 6.2% |

Calculated from the [fitted grid][grid] at a window width of 1,024 logical
points. All three variants fit 8, 4 or 2 columns respectively. For actual
cell edge `e = width / max(1, round(width / preference))` and gap `g`,
the image edge is `e − g` and the background share of a filled cell is
`1 − ((e − g) / e)²`. This excludes overlays and unused slots. In a
1,096-point window with a 256-point preference, [#199][fit] gives four
274-point cells. The image edges become 270, 266 and 258 points.

## Implications for implementation

- **Keep the cell grid fixed.** Change only the inset in [thumbnail_rect][grid].
  Clamp it in very narrow windows to leave at least one logical point.
  The [visible range][grid], [scroll extent][scroll] and keyboard steps
  then stay constant across spacing changes. Keep the [occurrence anchor][anchor]
  and offset. On actual reflow, [preserve the clipped fraction][fraction]
  of a top row or the distance to a lower highlight.
- **Use one rectangle for paint and input.** [Hit testing][hit] already uses
  the thumbnail bounds for occupied cells, including loading and failed
  ones. The [two-point highlight][paint] currently starts one point inside
  the cell, so one point of it sits over draggable background. The prototype
  draws it inside the thumbnail in all variants. This changes even A's
  outline and would require updating [outline assertions][tests].
- **Keep the original press target.** At 256-point pitch, a press at
  (253, 100) hits the first thumbnail in A and background in B and C.
  Preserve [#104][drag] across scrolling and partial rows. Keep
  [scrollbar priority, modifier drags and tiled-window rules][input]. Preserve
  [menu dismissal][hit]. Dragging across an image from a gap must never
  open it or start a file drag.
- **Check texture reuse.** [Requests][hit] round up to 32 physical pixels,
  with a 1,024-pixel cap and a [renderer limit][cache]. At 256-point pitch
  and 1× all variants request 256 pixels. At 262 points and 1× they request
  288, 256 and 256. A changed request size [clears cached thumbnails][cache].
  Apply a discrete choice once and avoid decoding on hover. These are
  calculated request sizes. Decode timings remain unmeasured.

Before implementing a [Settings][settings] control, ask the owner to compare
ease of grabbing and legibility at 128 and 256 points. Native checks remain
open on macOS and Linux, including fractional scale, one column, clipped
rows, window movement and file drags. Extend the [grid tests][tests] and
[press-origin tests][press] across all six preferences and all retained gaps.

[usage]: ../usage.md#thumbnail-gallery
[fit]: https://github.com/4ndrs/pureviewer/issues/199
[drag]: https://github.com/4ndrs/pureviewer/issues/104
[settings]: https://github.com/4ndrs/pureviewer/issues/132
[grid]: ../../src/gallery.rs#L1168-L1220
[scroll]: ../../src/gallery.rs#L1079-L1090
[anchor]: ../../src/gallery.rs#L557-L650
[fraction]: ../../src/gallery.rs#L71-L80
[input]: ../../src/gallery.rs#L711-L811
[hit]: ../../src/gallery.rs#L885-L968
[paint]: ../../src/gallery.rs#L1236-L1269
[cache]: ../../src/gallery.rs#L1443-L1463
[tests]: ../../src/gallery_tests.rs#L47-L116
[press]: ../../src/gallery_tests.rs#L1727-L1814
