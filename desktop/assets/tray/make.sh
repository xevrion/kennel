#!/bin/sh
# Renders the tray icons kennel embeds from the two drawings here: the 16 px
# one for 16 and 32 px, the 22 px one for 22 px and, with a pixel of room on
# each side, 24 px. Run it after changing an SVG; needs rsvg-convert and
# ImageMagick.
set -eu
cd "$(dirname "$0")"
for name in kennel kennel-attention; do
	rsvg-convert -w 16 -h 16 "$name-16.svg" -o "$name-16.png"
	rsvg-convert -w 32 -h 32 "$name-16.svg" -o "$name-32.png"
	rsvg-convert -w 22 -h 22 "$name-22.svg" -o "$name-22.png"
	magick "$name-22.png" -background none -gravity center -extent 24x24 "$name-24.png"
done
# Smaller files, same pixels.
for png in *.png; do
	magick "$png" -strip -define png:color-type=6 "$png"
done
