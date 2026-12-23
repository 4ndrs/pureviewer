# Changelog

See the [installation guide](docs/install.md) for setup and build instructions.

## Unreleased

## [0.2.0]

- Press Escape in windowed image view to open the gallery. In fullscreen,
  the first press leaves fullscreen.
- In the gallery, use Home and End to jump to the first and last cells,
  or Page Up and Page Down to move a screenful at a time.
- Drag the gallery scrollbar or click its track to browse rows without
  changing the current image.
- Once loading finishes, **Show File Info** displays the highlighted
  cell’s position in the gallery, such as **18 of 120**. Press `i` to
  toggle the same setting in the gallery and image view.
- On Hyprland, hold Alt while dragging to move a window detected as
  tiled. You can still drag a zoomed image to pan it.
- On Wayland, a window resized on an inactive workspace can keep
  responding to the compositor while it waits for the next frame.
- Building from source now requires Rust 1.95 or newer.

## [0.1.0]

PureViewer opens local images on macOS and Linux with native Wayland.

- Browse folders in a thumbnail gallery, include subfolders with `-r`, or
  pipe a list of paths to `pview -`. Sort by name or modification time,
  or shuffle the collection.
- Zoom in around the pointer, pan, rotate and switch between fit, actual
  size and fullscreen.
- Play GIF, WebP and APNG animations. Pause playback to inspect individual
  frames.

### Installation

- **macOS** — Choose the `arm64` disk image for Apple Silicon or `x86_64`
  for Intel. The app is ad-hoc signed and lacks Developer ID signing and
  notarization. macOS may block downloaded builds.
- **Linux** — Build from source for Wayland. HEIC photos require libheif
  with an HEVC decoder.
