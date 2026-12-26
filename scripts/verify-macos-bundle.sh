#!/bin/bash
set -euo pipefail

repo=$(cd -- "$(dirname -- "$0")/.." && pwd)
scratch=$(mktemp -d "${TMPDIR:-/tmp}/pureviewer-bundle-check.XXXXXX")
trap 'rm -rf -- "$scratch"' EXIT
bundle=${1:?Provide a path to PureViewer.app}
plist="$bundle/Contents/Info.plist"
executable="$bundle/Contents/MacOS/pureviewer"

codesign --verify --deep --strict --verbose=2 "$bundle"
codesign -dv "$bundle" 2>&1 | grep -Fx 'Signature=adhoc'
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
expect CFBundleDocumentTypes.0.LSItemContentTypes 11
expect UTImportedTypeDeclarations.0.UTTypeIdentifier dev.4ndrs.pureviewer.apng
types=(public.jpeg public.png dev.4ndrs.pureviewer.apng org.webmproject.webp com.microsoft.bmp public.tiff com.microsoft.ico com.compuserve.gif public.heic public.heif public.folder)
for index in "${!types[@]}"; do
    expect "CFBundleDocumentTypes.0.LSItemContentTypes.$index" "${types[$index]}"
done

version=$(cd "$repo" && cargo metadata --locked --no-deps --format-version 1 | plutil -extract packages.0.version raw -o - -- -)
expect CFBundleShortVersionString "$version"
expect CFBundleVersion "$version"
test -x "$executable"
lipo "$executable" -verify_arch "$(uname -m)"
if [[ ${PUREVIEWER_RELEASE:-} == true ]]; then
    actual_version=$("$executable" --version)
    test "$actual_version" = "pureviewer $version"
fi
"$executable" --help > "$scratch/help.txt"
grep -q '^Usage: pureviewer' "$scratch/help.txt"
iconutil -c iconset "$bundle/Contents/Resources/PureViewer.icns" -o "$scratch/check.iconset"
check_icon() {
    local file="$scratch/check.iconset/$1.png" pixels="$2" dimensions
    dimensions=$(sips -g pixelWidth -g pixelHeight "$file")
    if ! grep -Eq "pixelWidth: $pixels$" <<< "$dimensions" ||
       ! grep -Eq "pixelHeight: $pixels$" <<< "$dimensions"; then
        printf 'Expected %s.png at %sx%s pixels\n' "$1" "$pixels" "$pixels" >&2
        exit 1
    fi
}
for size in 16 32 128 256 512; do
    check_icon "icon_${size}x${size}" "$size"
    check_icon "icon_${size}x${size}@2x" "$((size * 2))"
done
cmp "$repo/LICENSE" "$bundle/Contents/Resources/LICENSE"

notices="$bundle/Contents/Resources/THIRD-PARTY-NOTICES.txt"
grep -Fq "mozjpeg-sys 2.2.3" "$notices"
grep -Fq "This software is based in part on the work of the Independent JPEG Group." "$notices"
grep -Fq "Neither the name of the libjpeg-turbo Project" "$notices"
