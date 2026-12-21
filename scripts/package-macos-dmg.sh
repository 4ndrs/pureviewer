#!/bin/bash
set -euo pipefail

if [[ $(uname -s) != Darwin || $# != 1 || -z "$1" ]]; then
    printf 'Usage on macOS: %s <output-directory>\n' "$0" >&2
    exit 2
fi
mkdir -p -- "$1"
output=$(cd -- "$1" && pwd)
cd "$(dirname -- "$0")/.."
repo=$PWD
version=$(cargo pkgid --locked | sed 's/.*[#@]//')
image="PureViewer-$version-$(uname -m).dmg"
for path in "$output/$image" "$output/$image.sha256"; do
    if [[ -e "$path" || -L "$path" ]]; then
        printf 'Output already exists: %s\n' "$path" >&2
        exit 1
    fi
done

scratch=$(mktemp -d "$output/.pureviewer-dmg.XXXXXX")
trap 'rm -rf -- "$scratch"' EXIT
stage="$scratch/stage"
scripts/package-macos.sh "$stage"
ln -s /Applications "$stage/Applications"
cd "$scratch"
hdiutil create -volname PureViewer -srcfolder "$stage" -format UDZO "$image"
hdiutil verify "$image"
mount="$scratch/mounted"
mkdir "$mount"
hdiutil attach -readonly -nobrowse -mountpoint "$mount" "$image"
trap 'hdiutil detach "$mount" && rm -rf -- "$scratch"' EXIT
test "$(readlink "$mount/Applications")" = /Applications
"$repo/scripts/verify-macos-bundle.sh" "$mount/PureViewer.app"
hdiutil detach "$mount"
trap 'rm -rf -- "$scratch"' EXIT
shasum -a 256 "$image" > "$image.sha256"
mv -n "$image" "$image.sha256" "$output/"
test ! -e "$image"
test ! -e "$image.sha256"
printf '%s\n' "$output/$image"
