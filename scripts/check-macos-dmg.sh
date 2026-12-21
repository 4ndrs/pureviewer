#!/bin/bash
set -euo pipefail

repo=$(cd -- "$(dirname -- "$0")/.." && pwd)
scratch=$(mktemp -d "${TMPDIR:-/tmp}/pureviewer-dmg-check.XXXXXX")
trap 'rm -rf -- "$scratch"' EXIT
version=$(cd "$repo" && cargo pkgid --locked | sed 's/.*[#@]//')
cd "$scratch"
output="$scratch/output with spaces"
"$repo/scripts/package-macos-dmg.sh" "$output"
cd "$output"
image="PureViewer-$version-$(uname -m).dmg"
test -s "$image"
shasum -a 256 -c "$image.sha256"
hdiutil verify "$image"
if "$repo/scripts/package-macos-dmg.sh" "$output" > "$scratch/overwrite.log" 2>&1; then
    echo "Packaging unexpectedly replaced an existing DMG" >&2
    exit 1
fi
shasum -a 256 -c "$image.sha256"
