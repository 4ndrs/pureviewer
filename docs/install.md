# Install PureViewer

## Build from source

Install a current stable Rust toolchain and a C compiler.

- On macOS, install the Xcode Command Line Tools for the compiler and SDK.
  HEIC decoding uses the system Image I/O framework.
- On Linux, run PureViewer in a Wayland session. Install the Wayland and
  libxkbcommon development libraries, pkg-config, and libheif 1.17 or newer.
  PureViewer dynamically links libheif and needs an HEVC decoder at runtime
  for HEIC photos. On Gentoo, install `media-libs/libheif` with the `de265`
  USE flag. For the file picker, run an XDG desktop portal with a
  file chooser backend or install Zenity as a fallback.

Oversized JPEG fallback compiles the vendored MozJPEG C sources as part of
the Cargo build. A separate JPEG library and NASM are unnecessary.

From the repository root, build and install for your user account. Add
`$HOME/.local/bin` to your shell's `PATH`.

```sh
cargo build --release --locked
mkdir -p "$HOME/.local/bin"
install -m 755 target/release/pureviewer "$HOME/.local/bin/pureviewer"
ln -s pureviewer "$HOME/.local/bin/pview"
```

Both names run the same executable. To update an existing installation,
repeat the build and executable install commands. The existing `pview` link
points to the replacement. For development, run from the repository root
with `cargo run -- path/to/image.png`.

## Build the macOS app bundle

From the repository root on macOS, run:

```sh
./scripts/package-macos.sh target/bundle
```

This builds the locked release executable for the Rust toolchain's host
architecture and assembles `target/bundle/PureViewer.app`. Choose a new
output directory for subsequent builds if it already contains that bundle.
The source installation above remains available for terminal use.

For a local installation, drag the built app to `~/Applications` in Finder.
Open it once, then use **Open With → PureViewer** on an image or drag
a folder onto the app icon. The bundle registers as an alternate viewer
and leaves existing defaults in place. See [usage](usage.md) for selections
and window controls.

This is a local development build. The packaging script does not sign the
bundle with a Developer ID or notarize it. To check a build without
installing it, run `./scripts/check-macos-bundle.sh` on macOS.

## Register with a Linux file manager

Install the command line viewer above and install `desktop-file-utils`.
Make sure `$HOME/.local/bin` is on your desktop session's `PATH`. From the
repository root, install the launcher and icon.

```sh
desktop-file-validate pureviewer.desktop
data_dir="${XDG_DATA_HOME:-$HOME/.local/share}"
apps="$data_dir/applications"
install -Dm644 pureviewer.png "$data_dir/icons/hicolor/512x512/apps/pureviewer.png"
install -Dm644 pureviewer.desktop "$apps/pureviewer.desktop"
update-desktop-database "$apps"
```

Choose **Open With → PureViewer** on an image. The launcher passes one local
path per invocation and opens without a terminal. To set PureViewer as
your default PNG viewer, use `xdg-utils` to query and then change the
association. Repeat for other MIME types in
[pureviewer.desktop](../pureviewer.desktop) as needed.

```sh
xdg-mime query default image/png
xdg-mime default pureviewer.desktop image/png
```

On macOS, the source build runs from the command line and uses the
PureViewer name in the app menu. The Dock shows the kitten icon while it runs.

## Path fonts

The File Info panel can load a Japanese font from macOS or Fontconfig on
Linux when a path uses characters absent from the default fonts. On Gentoo,
the fallback uses the `fc-match` command to find an installed Japanese
outline font. If those characters appear as missing glyphs, verify that
Fontconfig can find such a font. Its coverage determines which characters
the panel can display.
