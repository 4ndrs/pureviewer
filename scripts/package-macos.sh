#!/bin/bash
set -euo pipefail

if [[ $(uname -s) != Darwin || $# != 1 || -z "$1" ]]; then
    printf 'Usage on macOS: %s <output-directory>\n' "$0" >&2
    exit 2
fi

mkdir -p -- "$1"
output=$(cd -- "$1" && pwd)
destination="$output/PureViewer.app"
if [[ -e "$destination" || -L "$destination" ]]; then
    printf 'Bundle already exists: %s\n' "$destination" >&2
    exit 1
fi

repo=$(cd -- "$(dirname -- "$0")/.." && pwd)
cd "$repo"
metadata=$(cargo metadata --locked --no-deps --format-version 1)
version=$(plutil -extract packages.0.version raw -o - -- - <<< "$metadata")
target_dir=$(plutil -extract target_directory raw -o - -- - <<< "$metadata")
host=$(rustc -vV | sed -n 's/^host: //p')
cargo build --release --locked --target "$host" --bin pureviewer

scratch=$(mktemp -d "$output/.pureviewer-build.XXXXXX")
trap 'rm -rf -- "$scratch"' EXIT
bundle="$scratch/PureViewer.app"
contents="$bundle/Contents"
iconset="$scratch/PureViewer.iconset"
mkdir -p -- "$contents/MacOS" "$contents/Resources" "$iconset"
install -m 755 "$target_dir/$host/release/pureviewer" "$contents/MacOS/pureviewer"
install -m 644 LICENSE "$contents/Resources/LICENSE"
install -m 644 packaging/macos/Info.plist "$contents/Info.plist"
plutil -insert CFBundleVersion -string "$version" "$contents/Info.plist"
plutil -insert CFBundleShortVersionString -string "$version" "$contents/Info.plist"
plutil -lint "$contents/Info.plist"

for size in 16 32 128 256 512; do
    sips -z "$size" "$size" pureviewer.png --out "$iconset/icon_${size}x${size}.png" >/dev/null
    pixels=$((size * 2))
    if ((pixels <= 512)); then
        sips -z "$pixels" "$pixels" pureviewer.png --out "$iconset/icon_${size}x${size}@2x.png" >/dev/null
    fi
done
iconutil -c icns "$iconset" -o "$contents/Resources/PureViewer.icns"

python3 scripts/macos-notices.py "$host" "$contents/Resources/THIRD-PARTY-NOTICES.txt"
codesign --force --sign - --timestamp=none "$bundle"
codesign --verify --deep --strict --verbose=2 "$bundle"

# Publish the complete bundle without replacing an earlier build.
mv -n -- "$bundle" "$output/"
if [[ -e "$bundle" ]]; then
    printf 'Bundle already exists: %s\n' "$destination" >&2
    exit 1
fi
printf '%s\n' "$destination"
