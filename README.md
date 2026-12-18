# PureViewer

Run `cargo run -- path/to/image.png` on macOS or native Wayland. Run
`cargo run` without a path to print usage. Press lowercase `q` to quit.

PureViewer opens only the named file. It supports JPEG, PNG, WebP, BMP,
TIFF, ICO and the first frame of a GIF. Transparent areas appear black.

The initial window requests one physical pixel per image pixel, capped at
90% of the monitor's width and height. The compositor controls the final
size. On opening, the viewer shrinks large images as needed and leaves
smaller images at actual size. All zoom levels preserve the aspect ratio.

## Window controls

| Input | Action |
| --- | --- |
| `f` | Toggle fullscreen |
| Escape | Leave fullscreen or quit if already windowed |
| Lowercase `q` or Command-Q (macOS) | Quit directly in either mode |

## Inspecting an image

| Input | Action |
| --- | --- |
| Mouse wheel or macOS pinch | Zoom around the pointer |
| Up or `+` | Zoom in around the window center |
| Down or `-` | Zoom out around the window center |
| Left drag when the entire image fits | Move the window |
| Left drag when the image extends beyond the window | Pan the image |
| Command (macOS) or Alt (Linux) + left drag | Move the window at any zoom |
| `0` | Fit the whole image to the window, enlarging or shrinking as needed |
| `1` | Center at actual size, one physical pixel per image pixel |

Fit mode follows the window as it resizes. Manual zoom stays fixed when the window resizes. Once the whole image fits,
it returns to the center. The window manager controls whether a window can
move, especially when tiled.

## Verification for issue #4

On macOS, a native window driven by simulated key events returned to its
original position and size (200 × 150 points) after leaving fullscreen with
both `f` and Escape. A second Escape closed the window.

Pending manual checks on macOS and Wayland include using the physical keys,
checking for visual changes after fullscreen, and quitting directly from
both modes. Check Command-Q on macOS and restoration in floating and tiled
windows on Wayland.

## Verification for issue #3

Automated tests cover input events, cursor anchoring, pan limits, resizing
and display scaling. On macOS, keyboard zoom, pinch, panning and dragging
the window when the image fits were confirmed. Command-drag was also confirmed.
Check that 0 enlarges a small image proportionally and 1 restores actual size. On Wayland, check zoom, panning,
window movement, Alt-drag and tiled resizing. Check sharpness at actual
size on both platforms.

## Verification for issue #2

- On macOS, the CLI printed usage and exited without a window. A 400 × 300
  transparent PNG opened in a 200 × 150 point Retina window. Rendered pixels
  showed the expected red center and black background. Idle CPU sampled at 0%.
- Pending on macOS and Wayland, check borderless appearance, resize by hand,
  and confirm Shift+Q leaves the viewer open and q closes it. Synthetic key
  events did not reach the macOS window.
- On Wayland, also check floating and tiled launches, compositor resizing,
  display scaling and idle CPU. Only dependency selection was checked here.
