# PureViewer

PureViewer is a lightweight viewer for local images on macOS and Linux
with native Wayland. Open a single image or browse a directory, zoom and pan
to inspect details, and switch between fit, actual size, and fullscreen.

![PureViewer loads thumbnails as it opens a folder of 2,090 images over SMB](assets/gallery.webp)

_Opening 2,090 images on a Samba share, recorded at real speed on a MacBook._ [View still](assets/gallery-still.png)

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

With no path, choose **Open File** or **Open Folder**, or drop a file or
directory onto the window. A single directory opens in the
[thumbnail gallery](docs/usage.md#thumbnail-gallery). Click a thumbnail or
press Enter to open the highlighted image. In image view, press Right or
Enter for the next image and Left for the previous one. Press `g` to toggle
the gallery. Use [collection tabs](docs/usage.md#collection-tabs) to
browse several collections in one window. Press `q` to close the window.

PureViewer opens JPEG, PNG, GIF, WebP, BMP, TIFF and ICO files, plus
[HEIC/HEIF photos](docs/install.md#heic-on-linux) with an HEVC decoder by default. It plays
[GIF, WebP and APNG animations](docs/usage.md#animation-controls).
[Experimental video playback](docs/usage.md#experimental-video-playback)
uses a separate libmpv installation and starts disabled.

## Switch between collections

![The tab strip expands, switches to Portraits and moves that tab to the bottom of the list](assets/tabs.webp)

_Hover over the dots to preview your tabs. Click a tab to switch collections or drag it to reorder the list._ [More about tabs](docs/usage.md#collection-tabs)

## Choose the order

Use `--sort original|name|folder|newest|oldest|shuffle` to override the order for
one launch. A single directory uses `directory_sort` (default `original`).
Lists, multiple directories and stdin default to Original order. Original
streams folders in filesystem order, which can vary between launches.
**Name** compares filenames naturally, so `photo2` comes before `photo10`.
**Folder, then Name** visits folders in natural order and shows each
folder’s images before its subfolders. **Newest first** and **Oldest first**
use filesystem modification time. These four methods show sorted results
in the gallery during discovery. **Shuffle** chooses a random order and
waits for the full input, as do sorted launches directly into image view.
An upstream sort can delay the first path.

Right-click and open **Sort by** to change the order while keeping the
current image. Choose **Original order** to restore the source sequence.
See [sorting a collection](docs/usage.md#sort-a-collection) for Shuffle,
Reshuffle and saved preferences.

| Example | When images appear |
| --- | --- |
| `find . -type f -print0` &#124; `pview -g -0 -` | Append results in input order as they arrive. |
| `find . -type f -print0` &#124; `pview -g -0 --sort newest -` | Show batches ordered by modification time before EOF. |
| `pview -rg --sort original .` | Show results during traversal in the original order. |
| `pview -rg --sort newest .` | Show batches ordered by modification time during traversal. |
| `pview --sort newest cats/ dogs/ birds/` | Sort all three folders together before displaying the first image. |

## Documentation

- [Using PureViewer](docs/usage.md) covers controls, browsing, and preferences.
- [Image and platform limits](docs/technical-notes.md) cover decoding, memory,
  and window sizing.
- [Manual testing](docs/manual-testing.md) describes desktop checks for contributors.
- [Changelog](CHANGELOG.md) summarizes changes by version.

## Behind the icon

<img src="pureviewer.png" alt="Paper Swift, a folded bird with a sunset over teal hills on its wing" width="160">

> My own interpretation of PureViewer. A landscape photograph folded into a bird in flight.
>
> The photograph represents image viewing.<br>
> The swift represents speed and responsiveness.<br>
> The lightweight paper represents PureViewer’s simplicity.
>
> — Astra (GPT-6.3), December 2026

*Paper Swift* was illustrated with OpenAI’s image generation tool.

## License

Copyright © 2026 Andres Eloy Rivera Garcia and PureViewer contributors.

PureViewer is licensed under the [GNU General Public License version 3 or later](LICENSE)
(`GPL-3.0-or-later`).

“PureViewer contributors” includes everyone who contributes now or in the
future. See the [contributor history](https://github.com/4ndrs/pureviewer/graphs/contributors)
for individual credits.
