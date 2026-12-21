#!/bin/bash
set -euo pipefail

repo=$(cd -- "$(dirname -- "$0")/.." && pwd)
scratch=$(mktemp -d "${TMPDIR:-/tmp}/pureviewer-bundle-check.XXXXXX")
trap 'rm -rf -- "$scratch"' EXIT
output="$scratch/output with spaces"
cd "$scratch"
"$repo/scripts/package-macos.sh" "$output"
bundle="$output/PureViewer.app"
"$repo/scripts/verify-macos-bundle.sh" "$bundle"

if "$repo/scripts/package-macos.sh" "$output" > "$scratch/overwrite.log" 2>&1; then
    printf 'Packaging unexpectedly replaced an existing bundle\n' >&2
    exit 1
fi
cmp "$repo/LICENSE" "$bundle/Contents/Resources/LICENSE"
echo tampered >> "$bundle/Contents/Resources/THIRD-PARTY-NOTICES.txt"
if codesign --verify --deep --strict "$bundle" 2> "$scratch/tamper.log"; then
    echo "Modified notices unexpectedly passed signature verification" >&2
    exit 1
fi
printf 'macOS bundle checks passed\n'
