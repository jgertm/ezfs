"""The pictures the aircraft chooser shows are small: each aircraft's in
the list the page reads (assets/aircraft/aircraft.json) is WebP, the size it is
shown at twice over, and within the budget below, so that the chooser
costs a few kilobytes and not the megabyte a preview render is.

    pictures_test --manifest assets/aircraft/aircraft.json
"""

import argparse
import json
import os
import struct
import sys
import unittest

# Bytes a picture may take: a 240 by 144 WebP of an aircraft on a plain
# ground is about 2.2 kB at quality 90 (the 172S and the PC-21).
BUDGET = 10_000
# The size the chooser shows it at, CSS pixels (app/src/menus.rs), and
# the density it is drawn for.
SHOWN = (120, 72)
DENSITY = 2


def webp_size(data):
    """Width and height of a WebP picture, from its header."""
    if data[:4] != b"RIFF" or data[8:12] != b"WEBP":
        raise ValueError("not WebP")
    chunk = data[12:16]
    if chunk == b"VP8 ":
        width, height = struct.unpack("<HH", data[26:30])
        return width & 0x3FFF, height & 0x3FFF
    if chunk == b"VP8L":
        bits = int.from_bytes(data[21:25], "little")
        return (bits & 0x3FFF) + 1, ((bits >> 14) & 0x3FFF) + 1
    if chunk == b"VP8X":
        return int.from_bytes(data[24:27], "little") + 1, int.from_bytes(data[27:30], "little") + 1
    raise ValueError("unknown WebP chunk {!r}".format(chunk))


class Pictures(unittest.TestCase):
    manifest = None

    def test_every_aircraft_has_a_small_picture(self):
        with open(self.manifest) as f:
            entries = json.load(f)
        self.assertTrue(entries)
        for entry in entries:
            with self.subTest(aircraft=entry["id"]):
                path = entry["preview"]
                self.assertTrue(path and path.endswith(".webp"), path)
                with open(path, "rb") as f:
                    data = f.read()
                print("{}: {} bytes, {}".format(path, len(data), webp_size(data)))
                self.assertEqual(webp_size(data), (SHOWN[0] * DENSITY, SHOWN[1] * DENSITY))
                self.assertLessEqual(len(data), BUDGET)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(prog="pictures_test", description=__doc__.split("\n")[0])
    parser.add_argument("--manifest", required=True)
    args, rest = parser.parse_known_args()
    Pictures.manifest = args.manifest
    unittest.main(argv=[sys.argv[0]] + rest)
