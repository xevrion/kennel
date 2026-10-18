#!/usr/bin/env bash
# Renders the app icon's PNGs (desktop/assets/icons-png/kennel-<size>.png)
# from its SVGs. 16, 24, 32 and 48 px come from their own pixel-grid drawings,
# every larger size from kennel.svg. Then packs them into the Windows icon,
# desktop/assets/kennel.ico, which desktop/build.rs embeds in the .exe. Needs
# rsvg-convert (librsvg) and icotool (icoutils).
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

# The sizes Windows draws: 16 to 64 px as uncompressed bitmaps, which every
# Windows reads, and 256 px as PNG, which Windows has read since Vista and
# keeps the file small. Windows scales the nearest size for 20, 40 and 96.
icotool --create --output="$assets/kennel.ico" \
    "$out/kennel-16.png" "$out/kennel-24.png" "$out/kennel-32.png" \
    "$out/kennel-48.png" "$out/kennel-64.png" --raw="$out/kennel-256.png"
echo "kennel.ico from kennel-{16,24,32,48,64,256}.png"
