"""Inspect the actual regional meshes, including their streaming payload size."""
import json
from pathlib import Path
import struct
import zlib

root = Path("assets/landmarks")
entries = json.loads((root / "regional_trees.entries.json").read_bytes())
cells = set()
count = 0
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

# Independent coverage checks near nine county seats, allowing a few km
# for the source to place a mapped tree or a woodland stand.
for lat, lon in [(37.775,-122.419), (37.804,-122.271), (37.339,-121.895),
                 (37.486,-122.232), (37.973,-122.531), (38.440,-122.714),
                 (38.297,-122.287), (38.249,-122.040), (38.019,-122.134)]:
    y, x = int(lat * 32), int(lon * 32 // 1)
    assert any(max(abs(y-a), abs(x-b)) <= 2 for a,b in cells), (lat, lon)
print(f"{count:,} regional crowns in {len(cells):,} occupied cells")
