"""Makes KennelEmoji.ttf from Noto Color Emoji's CBDT build.

    pip install fonttools
    curl -LO https://raw.githubusercontent.com/googlefonts/noto-emoji/main/2D/fonts/NotoColorEmoji.ttf
    python make-kennel-emoji.py NotoColorEmoji.ttf KennelEmoji.ttf

GPUI (as of gpui-pre 0.3.9) needs two things from a color emoji font that
Noto Color Emoji doesn't give it on its own:

- A family name of its own. Linux distributions ship the COLRv1 build under
  the same name, which GPUI draws blank or gray, and font matching can't tell
  the two apart.
- A glyph for "m". GPUI leaves any font without one out of a fallback chain,
  so the terminal could never name the emoji font there. "m" is mapped to the
  blank space glyph; the terminal's own font always draws a real m first.

The PostScript name stays NotoColorEmoji: GPUI only renders color glyphs for
fonts it knows by that name. The bitmaps are untouched.
"""

import sys

from fontTools.ttLib import TTFont

FAMILY = "Kennel Emoji"


def main(src, dst):
    font = TTFont(src)
    name = font["name"]
    for record in name.names:
        if record.nameID in (1, 4, 16):
            record.string = FAMILY
        elif record.nameID == 3:
            record.string = f"{FAMILY}: {record.toUnicode()}"
    space = font.getBestCmap()[0x20]
    for table in font["cmap"].tables:
        if table.isUnicode():
            table.cmap[ord("m")] = space
    font.save(dst)


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2])
