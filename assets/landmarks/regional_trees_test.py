"""The trees that the page receives: how many, what they take, and whether the
kinds stand where they do in the world. The file: landmark/src/trees.rs."""
import collections
import hashlib
import json
import math
import struct
import zlib
from pathlib import Path

ROOT = Path("assets/landmarks")
TILES = 64
ROWS = 132
KINDS = ["broadleaf", "live_oak", "oak", "eucalyptus", "redwood", "fir", "cedar", "pine", "cypress", "palm", "cactus", "agave"]
CONIFERS = {"redwood", "fir", "cedar", "pine", "cypress"}


def decode(path):
    """The kind and the height of each tree of a file, the places of those with
    their own, and the middles of the cells that hold the others."""
    encoded = path.read_bytes()
    assert encoded[:4] == b"LMK4", path
    body = zlib.decompress(encoded[8:], -15)
    assert len(body) == struct.unpack_from("<I", encoded, 4)[0]
    y, x = struct.unpack_from("<2i", body)
    halved = body[12]
    columns = max(1, round(ROWS * math.cos(math.radians((y + 0.5) / TILES))))
    at = 14 + (ROWS * columns + 7) // 8
    cells = [n for n in range(ROWS * columns) if body[14 + n // 8] >> n % 8 & 1]
    lattice = len(cells)
    middles = [((y + (n // columns + 0.5) / ROWS) / TILES, (x + (n % columns + 0.5) / columns) / TILES) for n in cells]
    own, = struct.unpack_from("<I", body, at)
    at += 4
    short = lambda at, n: [body[at + k] + 256 * body[at + n + k] for k in range(n)]
    east, north = short(at, own), short(at + 2 * own, own)
    places = [((y + (n + 0.5) / 65536) / TILES, (x + (e + 0.5) / 65536) / TILES) for e, n in zip(east, north)]
    at += 6 * own
    count = lattice + own
    kinds = [KINDS[k] for k in body[at:at + count]]
    heights = [h / 8 for h in short(at + count, count)]
    assert at + 5 * count == len(body)
    return halved, kinds, heights, places, middles


def main():
    entries = json.loads((ROOT / "regional_trees.entries.json").read_bytes())
    tiles = {tuple(map(int, Path(e["levels"][0]["path"]).name.split(".")[0].split("_"))): e for e in entries}
    assert len(tiles) == len(entries)
    payload = sum(level["bytes"] for e in entries for level in e["levels"])
    assert payload < 260_000_000, payload

    def around(lat, lon, reach=0):
        """The trees of the tile that a place is in, and of `reach` tiles round it."""
        kinds, heights = [], []
        for y in range(math.floor(lat * TILES) - reach, math.floor(lat * TILES) + reach + 1):
            for x in range(math.floor(lon * TILES) - reach, math.floor(lon * TILES) + reach + 1):
                if (y, x) in tiles:
                    levels = tiles[y, x]["levels"]
                    whole = decode(Path(levels[0]["path"]))
                    kinds += whole[1]
                    heights += whole[2]
                    for n, level in enumerate(levels):
                        path = Path(level["path"])
                        assert path.stat().st_size == level["bytes"]
                        assert hashlib.sha256(path.read_bytes()).hexdigest()[:16] == level["digest"]
                        halved, coarser, *_ = decode(path)
                        assert halved == 2 * n and len(coarser) <= len(whole[1]) / 4**n + len(KINDS)
        return kinds, heights

    # What is known to grow in a place: the least and the most of its trees
    # that are of some kinds, and how many stand on a hectare at least.
    redwood, oaks = {"redwood"}, {"oak", "live_oak"}
    for name, lat, lon, kinds, least, most, dense in [
        ("Big Basin", 37.172, -122.222, redwood, 0.45, 0.9, 30),
        ("Muir Woods", 37.892, -122.572, redwood | {"fir"}, 0.5, 1.0, 30),
        ("Butano", 37.21, -122.32, redwood | {"fir"}, 0.5, 1.0, 30),
        ("Redwood Regional Park", 37.808, -122.150, redwood, 0.08, 0.6, 20),
        ("Mount Hamilton", 37.341, -121.643, redwood, 0.0, 0.01, 3),
        ("Mount Hamilton", 37.341, -121.643, oaks, 0.4, 1.0, 3),
        ("Mount Diablo", 37.882, -121.914, redwood, 0.0, 0.01, 3),
        ("the hills of Livermore", 37.60, -121.70, oaks, 0.5, 1.0, 0),
        ("Palo Alto", 37.443, -122.150, CONIFERS, 0.12, 0.35, 8),
        ("Menlo Park", 37.455, -122.180, CONIFERS, 0.18, 0.35, 8),
        ("San Jose", 37.310, -121.900, CONIFERS, 0.12, 0.35, 5),
        ("the Presidio", 37.797, -122.470, {"eucalyptus", "cypress", "pine"}, 0.4, 1.0, 5),
    ]:
        found, heights = around(lat, lon)
        area = (111_320 / TILES) ** 2 * math.cos(math.radians(lat)) / 10_000
        share = sum(k in kinds for k in found) / max(1, len(found))
        print(f"{name}: {len(found) / area:.0f} a hectare, {100 * share:.0f} % {'/'.join(sorted(kinds))}, the highest {max(heights, default=0):.0f} m, {dict(collections.Counter(found).most_common(4))}")
        assert least <= share <= most, (name, share)
        assert len(found) / area >= dense, name

    # Old redwoods stand above their wood, and those of the suburbs above the roofs.
    assert max(around(37.892, -122.572)[1]) > 60
    kinds, heights = around(37.443, -122.150)
    tall = sorted(h for k, h in zip(kinds, heights) if k == "redwood")
    assert tall[len(tall) // 2] > 20, tall[len(tall) // 2]

    # Trees by each county seat: https://www.counties.org/county-map
    for lat, lon in [(37.775, -122.419), (37.804, -122.271), (37.339, -121.895), (37.486, -122.232), (37.973, -122.531), (38.440, -122.714), (38.297, -122.287), (38.249, -122.040), (38.019, -122.134)]:
        assert len(around(lat, lon)[0]) > 500, (lat, lon)

    # Two street trees of San Francisco's inventory, records 3 and 4, are at
    # their surveyed places, to what the file rounds them to.
    for lat, lon in [(37.786528, -122.471140), (37.786301, -122.471304)]:
        places = decode(Path(tiles[math.floor(lat * TILES), math.floor(lon * TILES)]["levels"][0]["path"]))[3]
        off = min(math.hypot((a - lat) * 111_320, (b - lon) * 111_320 * math.cos(math.radians(lat))) for a, b in places)
        assert off < 0.1, off

    # None on a runway or beside it: the middle of each, and 40 m either side.
    for name, a, b in [("SFO 28R", (37.6135, -122.3571), (37.6287, -122.3933)), ("PAO 31", (37.4567, -122.1121), (37.4655, -122.1180))]:
        for n in range(21):
            lat, lon = (p + (q - p) * n / 20 for p, q in zip(a, b))
            tile = tiles.get((math.floor(lat * TILES), math.floor(lon * TILES)))
            for p, q in decode(Path(tile["levels"][0]["path"]))[3] if tile else []:
                assert math.hypot((p - lat) * 111_320, (q - lon) * 111_320 * math.cos(math.radians(lat))) > 40, (name, p, q)

    def standing(lat, lon):
        tile = tiles.get((math.floor(lat * TILES), math.floor(lon * TILES)))
        return sum(decode(Path(tile["levels"][0]["path"]))[3:], []) if tile else []

    # None on ground that is known to be bare: a place, and how far round it.
    for name, lat, lon, radius in [
        ("Kezar Stadium", 37.76695, -122.45665, 60), ("California Memorial Stadium", 37.87105, -122.25080, 80),
        ("Levi's Stadium", 37.40300, -121.96980, 90), ("the Oakland Coliseum", 37.75160, -122.20050, 90),
        ("Oracle Park", 37.77860, -122.38930, 80), ("Costco Vallejo", 38.12757, -122.22431, 40),
        ("Costco Newark", 37.52603, -121.99922, 40), ("the closed runway of NAS Alameda", 37.7855, -122.318, 40),
        ("the SLAC tunnel's west portal", 37.41226, -122.24001, 25),
    ]:
        near = [p for p in standing(lat, lon) if math.hypot((p[0] - lat) * 111_320, (p[1] - lon) * 111_320 * math.cos(math.radians(lat))) < radius]
        assert not near, (name, near)

    print(f"{len(entries):,} tiles, {payload:,} bytes")


if __name__ == "__main__":
    main()
