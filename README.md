# PureViewer

Run `cargo run -- path/to/image.png` on macOS or native Wayland. Run
`cargo run` without a path to print usage. Press lowercase `q` to quit.

PureViewer opens only the named file. It supports JPEG, PNG, WebP, BMP,
TIFF, ICO and the first frame of a GIF. Transparent areas appear black.

The initial window requests one physical pixel per image pixel, capped at
90% of the monitor's width and height. The compositor controls the final
size. Resizing centers the image and shrinks it as needed without stretching
or enlarging it.

## Verification for issue #2

- On macOS, the CLI printed usage and exited without a window. A 400 × 300
  transparent PNG opened in a 200 × 150 point Retina window. Rendered pixels
  showed the expected red center and black background. Idle CPU sampled at 0%.
- Pending on macOS and Wayland, check borderless appearance, resize by hand,
  and confirm Shift+Q leaves the viewer open and q closes it. Synthetic key
  events did not reach the macOS window.
- On Wayland, also check floating and tiled launches, compositor resizing,
  display scaling and idle CPU. Only dependency selection was checked here.
