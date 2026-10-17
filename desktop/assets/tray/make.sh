#!/bin/sh
# Renders the tray icons kennel embeds from the two drawings here: the 16 px
# one for 16, 32 and 48 px, the 22 px one for 22 and 44 px and, with a pixel
# of room on each side, 24 px. The doubled sizes are for panels at 2x scale.
# Run it after changing an SVG; needs rsvg-convert and ImageMagick.
set -eu
cd "$(dirname "$0")"
for name in kennel kennel-attention; do
	for size in 16 32 48; do
		rsvg-convert -w $size -h $size "$name-16.svg" -o "$name-$size.png"
	done
	for size in 22 44; do
		rsvg-convert -w $size -h $size "$name-22.svg" -o "$name-$size.png"
	done
	magick "$name-22.png" -background none -gravity center -extent 24x24 "$name-24.png"
done
# Smaller files, same pixels.
for png in *.png; do
	magick "$png" -strip -define png:color-type=6 "$png"
done
