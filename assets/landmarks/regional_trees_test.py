"""Inspect the actual regional meshes, including their streaming payload size."""
import json
import math
from pathlib import Path
import struct
import zlib

root = Path("assets/landmarks")
entries = json.loads((root / "regional_trees.entries.json").read_bytes())
cells = set()
count = 0
hillside_latitudes = []
for entry in entries:
    levels = entry["levels"]
    assert len(levels) == 3
    path = Path(levels[0]["path"])
    y, x, group, part = map(int, path.name.split(".")[0].split("_"))
    cells.add((y, x))
    body = zlib.decompress(path.read_bytes()[8:], -15)
    instances, = struct.unpack_from("<I", body)
    assert 0 < instances <= 4096
    assert all(Path(level["path"]).stat().st_size == level["bytes"] for level in levels)
    count += instances
    # Tiles are 1/128 degree (TILES in landmark/vegetation/regional.rs).
    if (y // 4, x // 4) == (math.floor(37.831 * 32), math.floor(-122.183 * 32)):
        # Recover latitude from the shipped ECEF positions. At decimetre
        # precision the old hillside sampler put many trunks on each row.
        origin = struct.unpack_from("<3d", body, 4 + instances * 40)
        for placement in struct.iter_unpack("<10f", body[4:4 + instances * 40]):
            px, py, pz = (a+b for a,b in zip(origin, placement))
            radius = math.hypot(px, py)
            lat = math.atan2(pz, radius * (1 - 0.00669437999014))
            for _ in range(3):
                sinlat = math.sin(lat)
                n = 6378137 / math.sqrt(1 - 0.00669437999014 * sinlat**2)
                lat = math.atan2(pz + n * 0.00669437999014 * sinlat, radius)
            hillside_latitudes.append(round(math.degrees(lat), 6))

assert len(hillside_latitudes) > 100
assert len(set(hillside_latitudes)) > 0.8 * len(hillside_latitudes)

# Independent coverage checks near nine county seats, allowing a few km
# for the source to place a mapped tree or a woodland stand.
for lat, lon in [(37.775,-122.419), (37.804,-122.271), (37.339,-121.895),
                 (37.486,-122.232), (37.973,-122.531), (38.440,-122.714),
                 (38.297,-122.287), (38.249,-122.040), (38.019,-122.134)]:
    y, x = math.floor(lat * 128), math.floor(lon * 128)
    assert any(max(abs(y-a), abs(x-b)) <= 8 for a,b in cells), (lat, lon)
# Total includes the million-tree mapped and woodland baseline plus
# the curb population. Bound baked instance counts and streaming sizes.
assert 3_000_000 < count < 4_200_000, count
payload = sum(level["bytes"] for entry in entries for level in entry["levels"])
assert payload < 260_000_000, payload
print(f"{count:,} regional crowns in {len(cells):,} occupied cells, {len(entries):,} batches, {payload:,} bytes")
