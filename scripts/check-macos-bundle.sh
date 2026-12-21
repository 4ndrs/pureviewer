#!/bin/bash
set -euo pipefail

repo=$(cd -- "$(dirname -- "$0")/.." && pwd)
scratch=$(mktemp -d "${TMPDIR:-/tmp}/pureviewer-bundle-check.XXXXXX")
trap 'rm -rf -- "$scratch"' EXIT
output="$scratch/output with spaces"
cd "$scratch"
"$repo/scripts/package-macos.sh" "$output"
bundle="$output/PureViewer.app"
plist="$bundle/Contents/Info.plist"
executable="$bundle/Contents/MacOS/pureviewer"

plutil -lint "$plist"
value() { plutil -extract "$1" raw -o - "$plist"; }
expect() {
    local actual
    actual=$(value "$1")
    if [[ "$actual" != "$2" ]]; then
        printf '%s: expected %s, got %s\n' "$1" "$2" "$actual" >&2
        exit 1
    fi
}

expect CFBundleIdentifier dev.4ndrs.pureviewer
expect CFBundleName PureViewer
expect CFBundleDisplayName PureViewer
expect CFBundlePackageType APPL
expect CFBundleExecutable pureviewer
expect CFBundleIconFile PureViewer.icns
expect CFBundleDocumentTypes 1
expect CFBundleDocumentTypes.0.CFBundleTypeRole Viewer
expect CFBundleDocumentTypes.0.LSHandlerRank Alternate
expect CFBundleDocumentTypes.0.LSItemContentTypes 10
types=(public.jpeg public.png org.webmproject.webp com.microsoft.bmp public.tiff com.microsoft.ico com.compuserve.gif public.heic public.heif public.folder)
for index in "${!types[@]}"; do
    expect "CFBundleDocumentTypes.0.LSItemContentTypes.$index" "${types[$index]}"
done

version=$(cd "$repo" && cargo metadata --locked --no-deps --format-version 1 | plutil -extract packages.0.version raw -o - -- -)
expect CFBundleShortVersionString "$version"
expect CFBundleVersion "$version"
test -x "$executable"
lipo -verify_arch "$(uname -m)" "$executable"
"$executable" --help > "$scratch/help.txt"
grep -q '^Usage: pureviewer' "$scratch/help.txt"
iconutil -c iconset "$bundle/Contents/Resources/PureViewer.icns" -o "$scratch/check.iconset"
test -s "$scratch/check.iconset/icon_512x512.png"
cmp "$repo/LICENSE" "$bundle/Contents/Resources/LICENSE"

notices="$bundle/Contents/Resources/THIRD-PARTY-NOTICES.txt"
grep -Fq "mozjpeg-sys 2.2.3" "$notices"
grep -Fq "This software is based in part on the work of the Independent JPEG Group." "$notices"
grep -Fq "Neither the name of the libjpeg-turbo Project" "$notices"
codesign --verify --deep --strict --verbose=2 "$bundle"

if "$repo/scripts/package-macos.sh" "$output" > "$scratch/overwrite.log" 2>&1; then
    printf 'Packaging unexpectedly replaced an existing bundle\n' >&2
    exit 1
fi
cmp "$repo/LICENSE" "$bundle/Contents/Resources/LICENSE"
printf 'macOS bundle checks passed\n'
