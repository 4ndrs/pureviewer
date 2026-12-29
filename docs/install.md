# Install PureViewer

## Build from source

Install Rust 1.95 or newer and a C compiler.

- On macOS, install the Xcode Command Line Tools for the compiler and SDK.
  HEIC decoding uses the system Image I/O framework.
- On Linux, run PureViewer in a Wayland session. Install the Wayland and
  libxkbcommon development libraries, pkg-config, and libheif 1.17 or newer.
  PureViewer dynamically links libheif and needs an HEVC decoder at runtime
  for HEIC photos. On Gentoo, install `media-libs/libheif` with the `de265`
  USE flag. For the file picker, run an XDG desktop portal with a
  file chooser backend or install Zenity as a fallback.
  To follow the desktop [appearance](usage.md#preferences), use a session
  bus and a portal backend that reports the color scheme through Settings.
  Both are optional for viewing images. Cargo builds the bundled D-Bus
  library on Linux. The optional [screen eyedropper prototype](research/screen-eyedropper.md)
  needs a session bus and a portal backend providing Screenshot.PickColor.
  On Hyprland, check that the portal can find `grim` and either `hyprpicker`
  or `slurp`.
  Install the PangoCairo development files before building for desktop
  context menus that can extend outside the viewer. If pkg-config cannot
  find `pangocairo`, the menu stays inside the viewer. To explicitly build
  with the embedded fallback, set `PANGOCAIRO_NO_PKG_CONFIG=1`.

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

### Optional video support

[Experimental playback](usage.md#experimental-video-playback) requires a
separate installation of mpv with its libmpv 2 shared library. Choose the
same architecture as PureViewer.

On macOS, the standard build includes the loader. It checks for
`opt/mpv/lib/libmpv.2.dylib` under `/opt/homebrew` on Apple silicon and
`/usr/local` on Intel. The app does not bundle mpv or register as a video
player.

On Linux, build with `cargo build --release --locked --features video`
instead of the default build above. Install the libmpv 2 runtime from
your distribution. On Gentoo, enable the `libmpv` USE flag on
[`media-video/mpv`](https://packages.gentoo.org/packages/media-video/mpv).
For **Open Externally**, install `xdg-utils`.

For a source installation, build mpv with shared library support and
install it with its dependencies in a trusted, stable location. In
**Settings → Experimental → Choose libmpv…**, select the installed
`libmpv.2.dylib` on macOS or `libmpv.so.2` on Linux. The `mpv` executable
is a separate file. Only choose libraries you trust. Their code runs
inside PureViewer. Save and restart to use the selection, including
when launching from Finder. [Enable playback](usage.md#experimental-video-playback)
separately.

For a terminal launch, `PUREVIEWER_LIBMPV` overrides the saved path.
Both overrides require an absolute path. The path saved in Settings
must also be valid UTF-8. Automatic lookup uses only
fixed system installation locations when neither override is present.
A missing or incompatible override stops playback. Unset the variable
if set, then choose a compatible library or select **Use automatic lookup**
in Experimental settings, save and restart. If libmpv rejects required
options, fails to initialize or lacks software rendering, check the
installation and its dependencies or switch to a compatible libmpv 2
build with software rendering support.

### Build identification

Cargo builds and installs from a Git checkout use its current commit for
[About and `--version`](usage.md#about-pureviewer). A matching
`v<Cargo version>` tag or a release source archive gives the plain version.
Builds from archives do not need Git. For a live package such as a Gentoo
ebuild that removes `.git`, set `PUREVIEWER_GIT_REVISION` to the checked-out
commit’s full 40-digit hexadecimal ID when invoking Cargo. Omit it for
release packages. Rust CI sets `PUREVIEWER_RELEASE=true` when packaging
publishable disk images so even a build made before tagging shows the plain
version. Cargo and the macOS bundle always use the package version.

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

The script uses Python 3 to collect third-party notices from the locked
Cargo graph, then ad-hoc signs the complete bundle. Check the bundle and
its signature without installing it with `./scripts/check-macos-bundle.sh`.

## Build a macOS disk image

On a Mac with the prerequisites above, run these commands from the repository
root. Use a fresh output directory for each build.

```sh
./scripts/package-macos-dmg.sh target/packages
(cd target/packages && shasum -a 256 -c *.dmg.sha256)
```

The script verifies the compressed image, mounts it read-only, checks the
Applications shortcut and bundled app, then ejects it. The output includes
`PureViewer-<version>-<arch>.dmg` and its SHA-256 file. Use `arm64` for Apple
Silicon and `x86_64` for Intel. For a temporary build and an overwrite check,
run `./scripts/check-macos-dmg.sh`.

**Rust CI** runs Linux and macOS checks on owner-authored pull requests
from this repository and on pushes to main. These checks cache Rust
dependencies. On pull requests, CI also builds both disk images after
the checks pass if the change affects packaging, scripts, workflows,
Cargo or toolchain inputs, native sources, the app icon or the license.
The [packaging input list](../scripts/dmg-inputs.py) covers deletions
and both sides of renames.

Owner manual runs (**Actions → Rust CI → Run workflow**) and owner pushes
of version tags matching `v` plus the exact Cargo version always run the
full checks without the routine Rust cache, build both disk images and
prepare the release assets. Each packaging run keeps the two architecture
artifacts for 14 days. It creates no tag or release. Extract the matching
artifact and run `shasum -a 256 -c *.dmg.sha256` in the extracted directory
before opening the image. Drag PureViewer.app to Applications and eject
the image before launching the installed app.

Ad-hoc signatures seal app resources, including `LICENSE` and
`THIRD-PARTY-NOTICES.txt` under `Contents/Resources`. They provide no
Developer ID identity or notarization. macOS may block downloaded builds.
The checksum detects corruption but cannot authenticate the publisher.
These artifacts are for testing. Review licenses and corresponding source
before any redistribution.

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
PureViewer name in the app menu. The Dock shows Suzume’s portrait while it runs.

## Review dependency updates

[Dependabot](../.github/dependabot.yml) checks Cargo and GitHub Actions
weekly. After enabling it on `main`, open **Insights → Dependency graph →
Dependabot → Recent update jobs** for each ecosystem. Record the first
successful scheduled runs, even if neither opens a PR.

- Review Cargo patches and Actions minor and patch updates in their
  respective groups. Review larger upgrades separately. Treat Rust 0.x
  minor changes as potentially breaking. Keep `eframe`, `egui` and
  `egui_system_font_provider` on compatible versions in one change.
- Read upstream release notes and check the minimum Rust version, enabled
  features, native libraries and packaging notices. Review advisories for
  the excluded `mozjpeg-sys` pin manually. Changing it needs a separate
  review of the vendored build and oversized JPEG fallback. Preserve full
  commit pins for Actions and verify each new SHA against its upstream release.
- To defer an upgrade, record why and when to revisit it in an issue and
  close the proposal. Track any required migration there.

Bot PRs are proposals only. Rust CI skips them. The owner should reproduce
reviewed changes on a fresh branch from `main` in this repository. For
Cargo, update `Cargo.toml` when requirements change, regenerate `Cargo.lock`
with a targeted `cargo update -p <crate> --precise <version>` and inspect
the full diff. A compatible update may change only the lockfile.

Run `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`
and `cargo test --locked`. Open a signed, owner-authored PR and follow the
[manual testing process](manual-testing.md) for affected desktop behavior.
Require successful Linux and macOS checks and both DMG builds for Cargo
or workflow changes on the current head. Skipped checks never count as a
pass. Require the owner's recorded `tested` verdict on that SHA and
explicit merge approval. Never auto-merge, tag or publish dependency updates.

## Release assets

Owner manual runs and matching version tag pushes also keep a combined
`release-<full commit SHA>` artifact for 14 days. Rust CI reuses the two
verified images, checks each sidecar and adds a Git source archive of the
checked commit, LICENSE, both macOS dependency inventories in
THIRD-PARTY-NOTICES.txt and SHA256SUMS. Linux users build from source.
Reassess Intel builds before hosted Intel runners retire.

Extract the combined artifact into an empty directory and run
`shasum -a 256 -c SHA256SUMS`. Expect five successes. Compare the archive
to the checked revision, review notices and complete the
[desktop checks](manual-testing.md) on both architectures. Record the
run ID from the Actions URL, full SHA and results in
[release verification #12](https://github.com/4ndrs/pureviewer/issues/12).

### Maintain release notes

Keep user-visible changes under `## Unreleased` in the
[changelog](../CHANGELOG.md). When preparing a candidate, move those notes
under a new heading such as `## [0.1.0]` immediately below Unreleased.
Match the Cargo version exactly, without a `v` prefix. Add a suffix such as
` - YYYY-MM-DD` only when the release date is known. Reserve level-two
headings for version boundaries and use `###` for groups within an entry.

Review the candidate's entry against the verified behavior, downloads and
platform limits in [#12](https://github.com/4ndrs/pureviewer/issues/12).
GitHub publishes each version entry outside the repository on its release
page, so use absolute links within entries. If the notes need changes,
include them in a new candidate and verify it again.

### Owner publication

Only after separate authorization and verification, the owner can select
**Actions → Publish PureViewer → Run workflow** on `main`. Supply the
reviewed Rust CI run ID, full commit SHA and existing `v<version>` tag.
This action publishes immediately. It takes the matching Markdown section
from the checked commit, omits its heading and appends a full history link
for the tag. A missing, empty or duplicate entry stops publication.
The publisher checks the successful owner run, Cargo version, files,
checksums and current tag commit. It refuses existing releases, including
drafts. The workflow downloads the six retained files into a fresh runner
temporary directory, separate from the documentation images in `assets/`.
It publishes without rebuilding. Keep the tag fixed throughout publication.
GitHub uploads and publication happen in stages. Inspect any partial draft
after failure before considering a retry. If artifacts expire, prepare and
review a new run.

Run `python3 scripts/check-release.py` from the checkout with Python 3.11+
for local fixture checks. The test substitutes a fake GitHub CLI and
creates no tags or releases.

## Text fonts

For characters missing from its bundled fonts, PureViewer uses Core Text
on macOS and the Fontconfig library on Linux. Install fonts for the
scripts you use, such as Noto Sans CJK for Chinese, Japanese and Korean.
On Gentoo, make sure Fontconfig can find them in the account that runs
PureViewer. Restart the viewer after installing fonts.

## Menu symbols

PureViewer bundles the fonts for submenu arrows and the macOS Command
symbol (⌘). You don’t need to install any system fonts for these symbols.
