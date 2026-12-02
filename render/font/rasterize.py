"""Regenerate glyphs.bin from the official WOFF with fontTools and Pillow."""
from io import BytesIO
from pathlib import Path
import struct

from fontTools.ttLib import TTFont
from PIL import Image, ImageDraw, ImageFont

root = Path(__file__).parent
font = TTFont(root / "DepartureMono-Regular.woff")
font.flavor = None
stream = BytesIO()
font.save(stream)
stream.seek(0)
face = ImageFont.truetype(stream, 11)
with (root / "glyphs.bin").open("wb") as output:
    for code in sorted(font.getBestCmap()):
        cell = Image.new("1", (16, 15))
        ImageDraw.Draw(cell).text((0, 11), chr(code), font=face, anchor="ls", fill=1)
        rows = [sum(cell.getpixel((x, y)) << x for x in range(16)) for y in range(15)]
        output.write(struct.pack("<I15H", code, *rows))
