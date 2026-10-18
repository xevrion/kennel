#!/usr/bin/env bash
# Renders the app icon's PNGs (desktop/assets/icons-png/kennel-<size>.png)
# from its SVGs. 16, 24, 32 and 48 px come from their own pixel-grid drawings,
# every larger size from kennel.svg. Needs rsvg-convert (librsvg).
set -euo pipefail

assets=$(cd "$(dirname "$0")/../desktop/assets" && pwd)
out=$assets/icons-png
mkdir -p "$out"

for size in 16 24 32 48 64 128 256 512; do
    src=$assets/kennel.svg
    if [ -f "$assets/kennel-$size.svg" ]; then
        src=$assets/kennel-$size.svg
    fi
    rsvg-convert -w "$size" -h "$size" "$src" -o "$out/kennel-$size.png"
    echo "kennel-$size.png from $(basename "$src")"
done
