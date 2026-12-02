"""Sample DataSF canopy polygons at pixel centres on the corridor grid."""
import argparse
import gzip
import json
import math
from pathlib import Path

WEST, SOUTH, STEP = -122.477, 37.755, 0.00004
WIDTH, HEIGHT = 275, 1250


def rasterize(features, category):
    output = bytearray(WIDTH * HEIGHT)
    for feature in features:
        value = category(feature["properties"])
        if not value:
            continue
        geometry = feature["geometry"]
        polygons = geometry["coordinates"]
        if geometry["type"] == "Polygon":
            polygons = [polygons]
        for polygon in polygons:
            # Apply even/odd filling to all rings of this polygon together.
            cuts = {}
            for ring in polygon:
                for (x, y), (u, v) in zip(ring, ring[1:]):
                    y = (y - SOUTH) / STEP - 0.5
                    v = (v - SOUTH) / STEP - 0.5
                    start = max(0, math.ceil(min(y, v)))
                    stop = min(HEIGHT, math.ceil(max(y, v)))
                    for row in range(start, stop):
                        lon = x + (u - x) * (row - y) / (v - y)
                        cuts.setdefault(row, []).append((lon - WEST) / STEP - 0.5)
            for row, crossings in cuts.items():
                crossings.sort()
                for a, b in zip(crossings[::2], crossings[1::2]):
                    a, b = max(0, math.ceil(a)), min(WIDTH, math.ceil(b))
                    if b > a:
                        output[row * WIDTH + a:row * WIDTH + b] = bytes([value]) * (b - a)
    return output


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source")
    parser.add_argument("communities")
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    with gzip.open(args.source, "rt") as source:
        cover = rasterize(json.load(source)["features"], lambda props: 1)
    # Zero preserves unmapped community. Only measured crown pixels acquire a form.
    families = {"Sequoia": 2, "Eucalyptus": 3, "Hesperocyparis": 4, "Pinus": 4, "Quercus": 5}
    with gzip.open(args.communities, "rt") as source:
        forms = rasterize(json.load(source)["features"],
                          lambda p: families.get(p["MAP_CLASS_"].split()[0], 0))
    args.output.write_bytes(bytes((form or 1) if crown else 0 for crown, form in zip(cover, forms)))
