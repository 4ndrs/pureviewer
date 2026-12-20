# PureViewer

Open an image with `pview "path/to/my image.png"` on macOS or native
Wayland. The short command `pview` links to `pureviewer`. Both names run
the same executable. Run `pview --help` to print usage. Press
lowercase `q` to quit.

Prefix a filename starting with a dash with `./`, for example `./--help`.

## Start with an empty window

Launch `pureviewer` without a path (or run `cargo run`). Drop a file or
directory on the window, click the prompt or press Command+O on macOS
or Ctrl+O on Gentoo. The picker opens one file in this window. Cancel to
return to the prompt. On Wayland, provide an XDG desktop portal with a
file chooser backend or install Zenity for fallback.

To check on either desktop, resize the empty window, open the picker
with the keyboard and leave it open for at least ten seconds. Check that
the compositor reports no hang, then cancel. Click the prompt and choose an image.
Confirm it appears in the same window. In separate empty windows, try
dropping one file and one directory. Verify `q` closes the empty window.

## Install the command line viewer

From the repository root, install both names for your user account.
Include `~/.local/bin` in your `PATH`.

```sh
cargo build --release --locked
mkdir -p "$HOME/.local/bin"
install -m 755 target/release/pureviewer "$HOME/.local/bin/pureviewer"
ln -s pureviewer "$HOME/.local/bin/pview"
```

For updates, repeat the build and install commands. The existing link
follows the replacement executable. For development without installing,
run `cargo run -- path/to/image.png`.

## Browse images

Opening a file, even a hidden one, keeps the viewer in single-image mode.
Navigation keys have no effect. PureViewer supports HEIC/HEIF stills, JPEG, PNG,
WebP, BMP, TIFF, ICO and the first frame of a GIF. Transparent areas
appear black by default. PureViewer checks image headers before trusting filename extensions,
so a PNG named `./--help` or `photo.jpg` opens as a PNG.

Run `pview path/to/directory` to browse the visible images directly
inside a directory. PureViewer sorts filenames by their bytes, comparing
digit runs numerically so photo2 precedes photo10. It skips dotfiles,
subdirectories and files with neither a supported extension nor a recognized
image header. Corrupt files with supported extensions keep their place
and show the error placeholder. Empty or unreadable directories show a reason.

Press Right or Enter to advance and Left to go back, without modifiers.
Space and Backspace leave the current image unchanged. Navigation
wraps at either end. Changing images resets manual zoom and pan. If you press
`0`, fit mode stays active as you browse until you zoom manually or press `1`.

Drop one local file or directory into the window to replace the session.
The window keeps its size. A new session resets zoom and pan, including
fit mode. Dropping several items together leaves the session unchanged.

### Checking drag and drop on Wayland (#33)

Tested on Gentoo with Hyprland 0.57.2 and Thunar. To repeat the check,
prepare a folder with blue and green PNGs named `blue.png` and `green.png`,
and a separate yellow PNG named `one image.png`.

1. Run `cargo run -- tests/images/red.png`. Drag the folder over the
   viewer, then release outside it. Red should remain visible.
2. Select both the folder and the yellow PNG in Thunar and drop them
   together. Red should still be visible.
3. Drop the folder alone. Blue should appear. Press Right to see green.
4. Drop the yellow PNG. Press Right again. Yellow should stay visible.
   Check that the window kept its size and all source files are intact.

These checks passed with simulated pointer and keyboard input. Dropping
the folder after opening `tests/images/corrupt.png` also restored viewing.
Physical input, dropping onto a manually zoomed image, and macOS checks
are still pending (#9).

### Directory navigation checks

On macOS and Gentoo with Hyprland, open `tests/images` and check the following.

1. Browse past the corrupt file with Enter and Right. Wrap in both directions
   with Enter and Left. Space and Backspace should leave the image unchanged.
2. Hold Shift, Control, Alt (Option), or Command on macOS while pressing
   Enter. Each combination should leave the image unchanged.
3. Check that navigation resets manual zoom and pan and that `0` keeps
   fitting each new image. Open one file directly and verify that none of
   the navigation keys opens a neighbor.

The initial window requests one physical pixel per image pixel, capped at
90% of the monitor's width and height. The compositor controls the final
size. On opening, the viewer shrinks large images as needed and leaves
smaller images at actual size. All zoom levels preserve the aspect ratio.

On Wayland, PureViewer uses the first advertised output and waits up to
100 ms for image dimensions and orientation before creating the window.
The first decoded image provides a second size request for the actual
monitor. A compositor that ignores later resizes may keep the initial
size, including the 480 × 280 fallback when metadata is unavailable.

Images decode in the background. The window stays responsive and shows
“Loading…” only if the image is still pending after 150 ms. Fast loads skip
the message. PureViewer does not preload other files or cache images on disk.

If a file is missing, unreadable, unsupported or corrupt, the viewer stays
open and shows a broken-image symbol, a short reason and the filename.
Window controls remain available.

### HEIC and HEIF still photos

Open a local `.heic` or `.heif` file with `cargo run -- tests/heic/portrait.heic`,
drop it into the viewer or browse its directory. PureViewer decodes the primary
HEVC still directly. It ignores motion, depth and animation. Video files
and other HEIF codecs are unsupported.

Building requires a C compiler. macOS uses the system Image I/O framework.
On Gentoo, install pkg-config and `media-libs/libheif` 1.17 or newer with
the `de265` USE flag. Keep the system library and HEVC decoder installed
and up to date. Without an HEVC decoder, expect an error placeholder.
The Linux executable dynamically links libheif. Codec redistribution and
bundle verification remain separate packaging checks.

Output is 8-bit SDR with alpha. macOS draws into sRGB. On Gentoo, libheif
converts to RGBA without a separate ICC conversion, so wide-gamut colors
can differ. HDR gain maps are ignored. Container rotation and reflection
take priority over EXIF. The EXIF fallback reads one primary-linked,
single-extent block up to 256 KiB. Unusual metadata layouts may lose
orientation. The reader accepts ordinary HEIC/HEIX still brands, including
compatible MIF1 files, with 32-bit box sizes and up to 8 MiB of metadata.

The image limits below also apply to uncropped dimensions, including
ancillary images. A large auxiliary image can therefore cause rejection,
and 48 MP stills exceed the current budget. Native decoder working memory
can vary.

For #70, browse `tests/heic`. The portrait and EXIF rotation fixtures show translucent
red above blue. Both mirrored fixtures show blue on the left. The primary
fixture shows red and blue despite the first item being green. Check that
invalid and oversized entries allow navigation onward. Pending on both
platforms are physical drops, file-manager launches and comparison with
iPhone portrait, mirrored, wide-gamut and HDR photos. On Gentoo also
check a system without the HEVC decoder.

### Photo orientation

PureViewer applies EXIF rotation and mirroring once before sizing the
window or fitting the image. Missing or invalid orientation leaves the
pixels unchanged.

Automated tests check dimensions and corner positions. Pending on macOS
and Wayland, open a rotated portrait and a mirrored photo. Check the
initial orientation and window size, then press `0` to fit and `1` for
actual size. Confirm that neither action changes the orientation.

### Preferences

To edit preferences, close PureViewer, create the directory if needed and
save a UTF-8 text file at the following location for your system.

- Gentoo uses `$XDG_CONFIG_HOME/pureviewer/preferences.toml`, falling back
  to `~/.config/pureviewer/preferences.toml` if XDG_CONFIG_HOME is unset or relative.
- macOS uses `~/Library/Application Support/PureViewer/preferences.toml`.

Missing files and omitted settings use these defaults.

```toml
remember_recent_images = true
thumbnail_size = 256
```

Set `remember_recent_images` to `false` to disable recording. Thumbnail sizes
are 128, 192, 256, 320, 384 or 512 logical pixels. These settings prepare
for recent images (#51) and the gallery (#47). Their menu controls and
history storage are still pending. No image paths belong in this file.

PureViewer checks the file at launch and reports errors in the terminal.
Invalid preferences leave the viewer usable and block recording and automatic
saves until you fix the file. Changes through the preferences API save
immediately and other windows read the latest values on their next access.

### Image limits

Before decoding pixels, PureViewer checks both dimensions against the
device texture limit and estimates peak image storage. The 512 MiB budget
allows up to 8192 × 4096 pixels at 16 bytes per pixel, subject to the
device limit. The estimate reserves at least 8 bytes per pixel for decoded
samples (more for floating-point formats), 4 for RGBA conversion and 4 for
the texture. Decoder allocation limits also apply. Codec scratch space and
driver overhead can vary, so total process memory may exceed this estimate.

PureViewer checks the device limit again before upload. If an image exceeds
a limit, the error placeholder shows “Image too large” and the filename.
You can still quit with `q`.

## Window controls

| Input | Action |
| --- | --- |
| `f` | Toggle fullscreen |
| Escape | Leave fullscreen. Does nothing when windowed. |
| Lowercase `q` or Command-Q (macOS) | Quit directly in either mode |

Right-click an image (secondary click on macOS) to open the context menu.
Click an action or use Up and Down followed by Enter. Choose Fit to Window,
Actual Size, Fullscreen or Close. Escape or a click outside dismisses the
menu without changing the view. Scroll in a short window to reach more items.

### Image background

Right-click the current image and choose **Background**. Use **Black**
(the default), **White**, **Checkerboard**, **Transparent** or **Custom
Color…**. The last choice shows a swatch. Pick a color or type a value
such as `#2659BE` and choose **Apply**. Escape cancels. The background
fills the margins and shows through image transparency without moving
the image. Loading and error messages stay on black.

The preferences file also accepts these defaults.

```toml
background = "black"
background_color = "#000000"
```

Valid names are `black`, `white`, `checkerboard`, `transparent` and
`custom`. The last custom color stays available when switching modes.
Other windows reload saved choices on focus.

Transparent asks the compositor to show what is underneath. A framebuffer
without alpha falls back to black without changing the saved setting.
On macOS, a green window showed through transparent pixels. On Gentoo
with Hyprland 0.57.2, X-ray blur showed the desktop instead of the window
behind the image. Disabling blur on the test window revealed that window.
Fullscreen showed the desktop, then restored the underlying window on exit.
PureViewer leaves compositor settings alone.

To verify on each platform, put a contrasting window behind an image
with transparent, semitransparent and opaque regions. Switch backgrounds
after zooming and panning. Check that opaque pixels retain their colors.
Drag and right-click over transparent margins, resize from the corners,
toggle fullscreen twice and check the restored bounds and clipping.

### Context menu checks

On macOS and Gentoo with Hyprland, zoom and pan an image, enter fullscreen,
then open the menu near each corner. Dismiss with Escape and an outside
click. Check that the image, position, zoom and fullscreen state stay put.
In a short window, scroll to Close and dismiss with Escape. Enlarge the
window and reopen the menu. All actions should appear together.
Try each action with both mouse and keyboard,
checking that Close leaves a separately launched viewer open.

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

## Verification for issue #7

Automated tests cover overflow, memory and texture boundaries, rejection
before pixel decoding, and the error returned before texture upload.
Pending on macOS and Wayland, open an image larger than 8192 × 4096 in
both dimensions, check the symbol, reason and filename, then press `q`.
Also check that a small image opens normally on the same device.

## Verification for issue #6

On macOS, a native test window showed a fast image without a loading message.
With a two-second delay, the centered message appeared about 160 ms after
the request and disappeared when the image arrived. In a separate run, a
simulated `q` closed the viewer while the load was pending.

Pending on macOS and Wayland, try physical keyboard shortcuts and window
dragging during a slow load. Check the message and final image on Wayland.

## Verification for issue #5

On macOS, a native window displayed a centered broken-image symbol,
“Invalid or corrupt image” and `corrupt.png`. A simulated `q` closed it.
To check the placeholder, run `cargo run -- tests/images/corrupt.png`.
Physical keyboard and drag checks are pending on macOS and Wayland,
along with a visual check on Wayland.

### Checking native macOS corners (#44)

On macOS, AppKit clips the image to the window's rounded corners. Open a
bright image against a dark desktop and check that the image reaches the
edges without a title bar, buttons or padding. Check the shadow and resize
from edges and corners. Press `0` and drag to move the window, then zoom
until the image overflows. Drag to pan and Command-drag to move. Toggle
fullscreen with `f`, then leave with Escape and check that the rounded
corners and original content bounds return.

## Verification for issue #4

On macOS, a native window driven by simulated key events returned to its
original position and size (200 × 150 points) after leaving fullscreen with
both `f` and Escape.

Manual testing on macOS and Gentoo passed before the change to windowed
Escape. On both platforms, repeat the check by pressing Escape twice from
fullscreen. The viewer should remain open in windowed mode until you quit
with `q` or Command-Q on macOS.

## Verification for issue #3

Automated tests cover input events, cursor anchoring, pan limits, resizing
and display scaling. On macOS, keyboard zoom, pinch, panning and dragging
the window when the image fits were confirmed. Command-drag was also confirmed.
Check that 0 enlarges a small image proportionally and 1 restores actual size. On Wayland, check zoom, panning,
window movement, Alt-drag and tiled resizing. Check sharpness at actual
size on both platforms.

## Verification for issue #2

- On macOS, the original CLI printed usage on bare launch (superseded by #50). A 400 × 300
  transparent PNG opened in a 200 × 150 point Retina window. Rendered pixels
  showed the expected red center and black background. Idle CPU sampled at 0%.
- Pending on macOS and Wayland, check borderless appearance, resize by hand,
  and confirm Shift+Q leaves the viewer open and q closes it. Synthetic key
  events did not reach the macOS window.
- On Wayland, also check floating and tiled launches, compositor resizing,
  display scaling and idle CPU. Only dependency selection was checked here.

## Open images from a Gentoo file manager

Install the command line viewer above and `desktop-file-utils` for validation
and registration. Run the following from the repository root. Make sure
`~/.local/bin` is on the desktop session's `PATH`.

```sh
desktop-file-validate pureviewer.desktop
apps="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
install -Dm644 pureviewer.png "${XDG_DATA_HOME:-$HOME/.local/share}/icons/hicolor/512x512/apps/pureviewer.png"
install -Dm644 pureviewer.desktop "$apps/pureviewer.desktop"
update-desktop-database "$apps"
```

Choose **Open With → PureViewer** on an image. The desktop entry passes
one local path per launch and requests no terminal. Installation leaves
your default associations alone. To optionally make PureViewer the
default for PNG files, use `xdg-utils` to check the current handler and
then set the new one. Repeat for other MIME types in `pureviewer.desktop`
as desired.

```sh
xdg-mime query default image/png
xdg-mime default pureviewer.desktop image/png
```

### Desktop name (#45)

PureViewer keeps the executable and Wayland app ID lowercase. On Gentoo
with Hyprland, GIO resolved the launcher name as **PureViewer** and
`hyprctl clients` reported title `PureViewer`, class `pureviewer` and
native Wayland.

On macOS, both `cargo run -- tests/images/red.png` and
`target/debug/pureviewer tests/images/red.png` showed **PureViewer** in
the active menu bar. macOS still reported the unbundled executable as
`pureviewer` through NSWorkspace. Repeat the menu check when
`PureViewer.app` is available (#19).

### Verification for issue #11

On macOS, run `cargo run -- pureviewer.png` and check the kitten in the Dock.
On Gentoo/Wayland, check the kitten beside PureViewer in **Open With**.
Leave any option to remember the selection unchecked to preserve your defaults.
Put two visibly different images in one
directory. Use **Open With** on a filename containing spaces. Check
that the selected image opens without a terminal, Right and Enter leave
it unchanged in single-image mode, and `q` closes the viewer.

## License

Copyright © 2026 Andres Eloy Rivera Garcia and PureViewer contributors.

PureViewer is licensed under the [GNU General Public License version 3 or later](LICENSE)
(`GPL-3.0-or-later`).

“PureViewer contributors” includes everyone who contributes now or in the
future. See the [contributor history](https://github.com/4ndrs/pureviewer/graphs/contributors)
for individual credits.
