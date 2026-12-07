"""Regenerate glyphs.bin from the official WOFF with fontTools and Pillow,
and add the glyphs Departure Mono lacks that the controls page draws
(`EXTRA`), drawn by hand on its grid: an advance of 7 pixels, the
baseline under row 10, an eight-pixel cap from row 3.

`--extra-only` adds or replaces only `EXTRA` in the glyphs.bin there is,
without fontTools or Pillow.

glyphs.bin: a record per character, sorted by code point: the code as
a little-endian u32, then 15 rows of 16 pixels, each a little-endian
u16 whose bit x is the pixel x from the left.
"""
import argparse
from io import BytesIO
from pathlib import Path
import struct

# Rows 0 to 14 of each glyph, '#' a pixel; rows not given are blank.
EXTRA = {
    # Left and right, as ↕ is up and down: the controls' "stick ↔".
    "↔": {5: "..#.#..", 6: ".#...#.", 7: "#######", 8: ".#...#.", 9: "..#.#.."},
    # Back to the default: a reset.
    "↺": {3: "#.###..", 4: "##...#.", 5: "###...#", 6: "......#", 7: "......#",
          8: "#.....#", 9: ".#...#.", 10: "..###.."},
    # The face buttons by shape: PlayStation's circle, a pressed button.
    "○": {4: "..###..", 5: ".#...#.", 6: "#.....#", 7: "#.....#", 8: "#.....#",
          9: ".#...#.", 10: "..###.."},
    "●": {4: "..###..", 5: ".#####.", 6: "#######", 7: "#######", 8: "#######",
          9: ".#####.", 10: "..###.."},
    # A Steam Deck's menu button.
    "≡": {5: "#######", 7: "#######", 9: "#######"},
}


def extra_records():
    out = {}
    for char, rows in EXTRA.items():
        bits = [sum(1 << x for x, p in enumerate(rows.get(y, "")) if p == "#") for y in range(15)]
        out[ord(char)] = struct.pack("<I15H", ord(char), *bits)
    return out


def read(path):
    data = path.read_bytes()
    return {struct.unpack_from("<I", data, i)[0]: data[i:i + 34] for i in range(0, len(data), 34)}


def write(path, records):
    with path.open("wb") as output:
        for code in sorted(records):
            output.write(records[code])


def from_font(root):
    from fontTools.ttLib import TTFont
    from PIL import Image, ImageDraw, ImageFont

    font = TTFont(root / "DepartureMono-Regular.woff")
    font.flavor = None
    stream = BytesIO()
    font.save(stream)
    stream.seek(0)
    face = ImageFont.truetype(stream, 11)
    records = {}
    for code in sorted(font.getBestCmap()):
        cell = Image.new("1", (16, 15))
        ImageDraw.Draw(cell).text((0, 11), chr(code), font=face, anchor="ls", fill=1)
        rows = [sum(cell.getpixel((x, y)) << x for x in range(16)) for y in range(15)]
        records[code] = struct.pack("<I15H", code, *rows)
    return records


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--extra-only", action="store_true",
                        help="add EXTRA to the glyphs.bin there is, without reading the font")
    args = parser.parse_args()
    root = Path(__file__).parent
    path = root / "glyphs.bin"
    records = read(path) if args.extra_only else from_font(root)
    for code, record in extra_records().items():
        if not args.extra_only and code in records:
            raise SystemExit(f"{chr(code)} is in the font now: take it out of EXTRA")
        records[code] = record
    write(path, records)


if __name__ == "__main__":
    main()
