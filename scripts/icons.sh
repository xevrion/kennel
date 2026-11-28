#!/usr/bin/env bash
# Renders the app icon's PNGs (desktop/assets/icons-png/kennel-<size>.png)
# from its SVGs. 16, 24, 32 and 48 px use compact drawings,
# every larger size from kennel.svg. Then packs them into the Windows icon,
# desktop/assets/kennel.ico, which desktop/build.rs embeds in the .exe, and
# renders the macOS and Windows tray icons in desktop/assets/tray (the Linux
# ones there come from its make.sh). Needs rsvg-convert (librsvg), icotool
# (icoutils) and magick (ImageMagick).
set -euo pipefail

assets=$(cd "$(dirname "$0")/../desktop/assets" && pwd)
out=$assets/icons-png
mkdir -p "$out"

for size in 16 24 32 48 64 128 256 512 1024; do
    src=$assets/kennel.svg
    if [ -f "$assets/kennel-$size.svg" ]; then
        src=$assets/kennel-$size.svg
    fi
    rsvg-convert -w "$size" -h "$size" "$src" -o "$out/kennel-$size.png"
    echo "kennel-$size.png from $(basename "$src")"
done

# The macOS app icon: the same tile on Apple's icon grid, with the Dock's
# shadow, at the sizes macos/build.sh packs into kennel.icns.
mac=$assets/icons-mac
mkdir -p "$mac"
for size in 16 32 64 128 256 512 1024; do
    rsvg-convert -w "$size" -h "$size" "$assets/kennel-mac.svg" -o "$mac/kennel-$size.png"
    echo "icons-mac/kennel-$size.png from kennel-mac.svg"
done

# The sizes Windows draws: 16 to 64 px as uncompressed bitmaps, which every
# Windows reads, and 256 px as PNG, which Windows has read since Vista and
# keeps the file small. Windows scales the nearest size for 20, 40 and 96.
icotool --create --output="$assets/kennel.ico" \
    "$out/kennel-16.png" "$out/kennel-24.png" "$out/kennel-32.png" \
    "$out/kennel-48.png" "$out/kennel-64.png" --raw="$out/kennel-256.png"
echo "kennel.ico from kennel-{16,24,32,48,64,256}.png"

# The macOS menu bar icon: a 22 pt template image at 2x, plain and with the
# dot that says a tab waits on you.
tray=$assets/tray
for name in mac mac-attention; do
    rsvg-convert -w 44 -h 44 "$tray/$name.svg" -o "$tray/$name-44.png"
    echo "tray/$name-44.png from $name.svg"
done

# The Windows notification area icon: the app icon at the sizes 100%, 150%
# and 200% scaling show, and the same with win-badge.svg's amber dot.
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
badge=$tmp/badge.png
for size in 16 24 32; do
    cp "$out/kennel-$size.png" "$tray/win-$size.png"
    rsvg-convert -w "$size" -h "$size" "$tray/win-badge.svg" -o "$badge"
    magick "$tray/win-$size.png" "$badge" -compose Over -composite "$tray/win-attention-$size.png"
    echo "tray/win-$size.png and win-attention-$size.png from kennel-$size.png"
done

# Smaller files, same pixels, always 8-bit RGBA, which the app decodes, and
# no timestamp, so a run with nothing changed changes no file.
for png in "$tray"/mac-*.png "$tray"/win-*.png; do
    magick "$png" -strip -define png:exclude-chunks=date,time -define png:color-type=6 "$png"
done
