# Changelog

See the [installation guide](docs/install.md) for setup and build instructions.

## Unreleased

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
