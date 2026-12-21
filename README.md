# PureViewer

PureViewer is a lightweight viewer for local images on macOS and Linux
with native Wayland. Open a single image or browse a directory, zoom and pan
to inspect details, and switch between fit, actual size, and fullscreen.

## Get started

[Build and install PureViewer](docs/install.md), then run one of these commands.

```sh
pview "path/to/my image.png"
pview path/to/directory
pview -rg path/to/directory
pview "path/to/my image.png" path/to/directory
find . -type f -iname '*.jpg' -print0 | pview -0 -
pview
```

With no path, click the prompt to choose a file or drop a file or directory
onto the window. In a directory, press Right or Enter for the next image
and Left for the previous one. Press `g` to toggle the
[thumbnail gallery](docs/usage.md#thumbnail-gallery). Press `q` to quit.

PureViewer opens JPEG, PNG, WebP, BMP, TIFF, ICO, the first frame of a GIF,
and HEIC/HEIF photos with an HEVC decoder.

## Documentation

- [Using PureViewer](docs/usage.md) covers controls, browsing, and preferences.
- [Image and platform limits](docs/technical-notes.md) cover decoding, memory,
  and window sizing.
- [Manual testing](docs/manual-testing.md) describes desktop checks for contributors.

## License

Copyright © 2026 Andres Eloy Rivera Garcia and PureViewer contributors.

PureViewer is licensed under the [GNU General Public License version 3 or later](LICENSE)
(`GPL-3.0-or-later`).

“PureViewer contributors” includes everyone who contributes now or in the
future. See the [contributor history](https://github.com/4ndrs/pureviewer/graphs/contributors)
for individual credits.
