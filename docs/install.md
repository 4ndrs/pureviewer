# Install PureViewer

## Build from source

Install Rust 1.95 or newer and a C compiler.

- On macOS, install the Xcode Command Line Tools for the compiler and SDK.
  HEIC decoding uses the system Image I/O framework.
- On Linux, run PureViewer in a Wayland session. Install the Wayland and
  libxkbcommon development libraries and pkg-config. The default build
  also needs libheif 1.17 or newer with its development files.
  See [HEIC on Linux](#heic-on-linux) to omit this dependency.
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
points to the replacement. If you switch HEIC support on or off, repeat
[desktop registration](#register-with-a-linux-file-manager) to update the
file associations. For development, run from the repository root
with `cargo run -- path/to/image.png`.

### HEIC on Linux

Choose one build command for the installation above. The default `heic`
feature supports primary HEVC stills in HEIC/HEIF files. Disabling it
removes PureViewer’s libheif and HEVC decoder requirements. On macOS,
Image I/O and Finder support stay enabled with all feature combinations.

| Linux support | Build command |
| --- | --- |
| HEIC (default) | `cargo build --release --locked` |
| HEIC and video | `cargo build --release --locked --features video` |
| Neither | `cargo build --release --locked --no-default-features` |
| Video only | `cargo build --release --locked --no-default-features --features video` |

For packaging, start with `--no-default-features` and enable `heic` and
`video` independently. Map Gentoo’s `heif` USE flag to `heic` with
`heif? ( >=media-libs/libheif-1.17[de265] )` at build time and runtime.
Install `pureviewer.desktop` with `heif` enabled or
`packaging/linux/no-heic/pureviewer.desktop` otherwise. Both install as
`pureviewer.desktop`. Verify that `image/heic` and `image/heif` appear
only when the packaged executable lists HEIC/HEIF in `--help`.

### Optional video support

[Experimental playback](usage.md#experimental-video-playback) requires a
separate installation of mpv with its libmpv 2 shared library. Choose the
same architecture as PureViewer.

On macOS, the standard build includes the loader. It checks for
`opt/mpv/lib/libmpv.2.dylib` under `/opt/homebrew` on Apple silicon and
`/usr/local` on Intel. The app does not bundle mpv or register as a video
player.

On Linux, choose a [build with video](#heic-on-linux) and install the
libmpv 2 runtime from your distribution. On Gentoo, enable the `libmpv` USE flag on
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
dependencies. Linux runs strict Clippy and tests for all four
[feature combinations](#heic-on-linux). The two reduced builds share the
same job, block the libheif probe with `LIBHEIF_NO_PKG_CONFIG=1` and check
the executable’s direct dependencies with `readelf -d`. On pull requests,
CI also builds both disk images after the checks pass if the change affects packaging, scripts, workflows,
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

CI and local development builds use ad hoc signatures. These seal the
resources but do not identify a developer. macOS may block them. Keep
quarantine in place. The owner signs and notarizes the two release DMGs
[on a Mac](#owner-publication). Use the checksums attached to the release
for those images. Signing and stapling change the original CI checksums.

## Register with a Linux file manager

Install the command line viewer above and install `desktop-file-utils`.
Make sure `$HOME/.local/bin` is on your desktop session's `PATH`. From the
repository root, install the launcher and icon.

```sh
formats=$("$HOME/.local/bin/pureviewer" --help) || exit 1
case "$formats" in
  *HEIC/HEIF*) entry=pureviewer.desktop ;;
  *) entry=packaging/linux/no-heic/pureviewer.desktop ;;
esac
desktop-file-validate "$entry"
data_dir="${XDG_DATA_HOME:-$HOME/.local/share}"
apps="$data_dir/applications"
install -Dm644 pureviewer.png "$data_dir/icons/hicolor/512x512/apps/pureviewer.png"
install -Dm644 "$entry" "$apps/pureviewer.desktop"
update-desktop-database "$apps"
```

Choose **Open With → PureViewer** on an image. The launcher passes one local
path per invocation and opens without a terminal. To set PureViewer as
your default PNG viewer, use `xdg-utils` to query and then change the
association. For other formats, use the MIME types listed on the
`MimeType` line in the installed `"$apps/pureviewer.desktop"`.

```sh
xdg-mime query default image/png
xdg-mime default pureviewer.desktop image/png
```

On macOS, the source build runs from the command line and uses the
PureViewer name in the app menu. The Dock shows Suzume’s portrait while it runs.

## Zsh completion

Use `/bin/zsh` on macOS or [app-shells/zsh](https://packages.gentoo.org/packages/app-shells/zsh)
on Gentoo. One [completion file](../completions/_pureviewer) covers both
`pureviewer` and `pview`. It doesn't install either command.

To try it from the repository root, start `zsh -f` and run these lines in
that shell. This skips your startup files and the completion cache.

```zsh
fpath=("$PWD/completions" $fpath)
autoload -Uz compinit
compinit -D
```

Type `pview --sort sh` and press Tab for `shuffle`. Try
`pureviewer --background ch` for `checkerboard`. Use a quoted hex color
such as `'#336699'` for a custom background and a separate decimal number
for `--max-depth`, as in `--max-depth 2`. Press Ctrl-C to clear the line
and run `exit` to leave the trial shell. For automated Tab checks, run
`zsh -f scripts/check-zsh.zsh` from the repository root.

For persistent use, copy the file from the repository root into a user
completion directory.

```sh
mkdir -p "$HOME/.local/share/zsh/site-functions"
cp -i completions/_pureviewer "$HOME/.local/share/zsh/site-functions/"
```

If that directory isn't already in `$fpath`, add
`fpath=("$HOME/.local/share/zsh/site-functions" $fpath)` to your zsh
startup file before your framework or `compinit` runs. If nothing initializes
completion, add `autoload -Uz compinit` and `compinit` on separate lines
afterward. Open a new zsh session and repeat the Tab checks.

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

Keep Apple credentials on a trusted Mac. CI ends after assembling the
review bundle. Use a reviewed checkout, Python 3.11+, Git with GnuPG,
GitHub CLI authenticated as the owner, and Xcode with `notarytool` and
`stapler`. Keep the Mac online for secure timestamps and notarization.

Set these environment variables locally. Keep the private key in Keychain.
Never put passwords, certificates or private configuration in the repository.

| Variable | Local value |
| --- | --- |
| `PUREVIEWER_TAG_SIGNER` | Trusted primary GPG fingerprint, confirmed independently of the release tag |
| `PUREVIEWER_IDENTITY` | Developer ID Application certificate fingerprint from `security find-identity -v -p codesigning` |
| `PUREVIEWER_TEAM_ID` | Expected ten-character Apple team ID |
| `PUREVIEWER_NOTARY_PROFILE` | Existing Keychain profile for `xcrun notarytool` |

After release authorization, use a signed annotated tag matching the
Cargo version. Set `tag` to that tag and `run` to the reviewed Rust CI run
ID. Use the tag push or a manual build of the exact same commit on main
or the tag. Work within the 14-day artifact retention period.

```sh
python3 -B scripts/distribute.py verify "$tag" "$run"
python3 -B scripts/distribute.py sign "$tag" "$run"
```

Each step verifies the tag signature, remote tag object, successful owner
run, artifact digest and exact six files. The signing step checks the
mounted apps, signs each app with hardened runtime, rebuilds both disk
images and signs them with secure timestamps. It never runs the downloaded
executables. The app uses one [library validation exception](https://developer.apple.com/documentation/bundleresources/entitlements/com.apple.security.cs.disable-library-validation)
so experimental video can load an external libmpv. This exception applies
to the whole app even when playback is off. Only choose libraries you trust.

With approval to submit both DMGs to Apple, run the following command.

```sh
python3 -B scripts/distribute.py notarize "$tag" "$run"
```

The tool waits for acceptance, staples and validates each ticket, and
checks Gatekeeper on each image and mounted app. Rerunning this step
after an interruption reuses completed, verified images. Inspect
`target/release-<tag>-<run>/dist/` and verify the local checksums.
The source, license and notices stay byte-identical to CI. SHA256SUMS
covers the final files. Keep this directory until publication is verified.

```sh
python3 -B scripts/distribute.py draft "$tag" "$run"
```

Review the draft and the checked changelog section. Download the draft
images with a browser and complete the
[Mac release checks](manual-testing.md#signed-macos-release-images).
The tool refuses an existing release or draft. Inspect partial uploads
before retrying.
Only with publication approval, run the following command.

```sh
python3 -B scripts/distribute.py publish "$tag" "$run"
```

The tool checks the notes and downloads every asset before and after
publication. Use `verify-public` with the same tag and run to repeat the
public download check. Pin the final DMG digests in the Homebrew cask.
Run `python3 -B scripts/check-release.py`, `python3 -B scripts/check-signing.py`
and `python3 -B scripts/check-distribution.py` for offline fixture checks.

## Text fonts

For characters missing from its bundled fonts, PureViewer uses Core Text
on macOS and the Fontconfig library on Linux. Install fonts for the
scripts you use, such as Noto Sans CJK for Chinese, Japanese and Korean.
On Gentoo, make sure Fontconfig can find them in the account that runs
PureViewer. Restart the viewer after installing fonts.

## Menu symbols

PureViewer bundles the fonts for submenu arrows and the macOS Command
symbol (⌘). You don’t need to install any system fonts for these symbols.
