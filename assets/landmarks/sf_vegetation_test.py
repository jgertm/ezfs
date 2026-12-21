"""Verify the population the browser actually receives in all three LODs."""
import hashlib
import json
import math
import struct
import zlib
from pathlib import Path


def horizontal(lat, lon, ecef):
    """Local east/north displacement from a WGS 84 geodetic location."""
    lat, lon = math.radians(lat), math.radians(lon)
    e2 = 0.0066943799901413165
    n = 6378137 / math.sqrt(1 - e2 * math.sin(lat) ** 2)
    x = ecef[0] - n * math.cos(lat) * math.cos(lon)
    y = ecef[1] - n * math.cos(lat) * math.sin(lon)
    z = ecef[2] - n * (1 - e2) * math.sin(lat)
    return math.hypot(-x * math.sin(lon) + y * math.cos(lon),
                      -math.sin(lat) * (x * math.cos(lon) + y * math.sin(lon)) + z * math.cos(lat))


def main():
    roots = set()
    geocentric = []
    total = inferred = resident = 0
    for report in sorted(Path("assets/landmarks").glob("sf_street_trees_*.coverage.json")):
        name = report.name.split(".")[0]
        directory = report.parent
        coverage = json.loads(report.read_bytes())
        # A band is cut into tiles of the grid, each a landmark.
        entries = json.loads((directory / f"{name}.landmark.json").read_bytes())
        count = coverage["trees"]
        assert count > 0
        total += count
        inferred += coverage["inferred"]
        finest = far = 0
        for entry in entries:
            positions = None
            for lod, level in enumerate(entry["levels"]):
                encoded = Path(level["path"]).read_bytes()
                assert encoded[:4] == b"LMK2"
                assert hashlib.sha256(encoded).hexdigest()[:16] == level["digest"]
                body = zlib.decompress(encoded[8:], -15)
                assert len(body) + 8 == level["inflated"]
                n = struct.unpack_from("<I", body)[0]
                assert 0 < n <= count
                if lod == 0:
                    finest += n
                if lod == 2:
                    far += n
                instances = body[4:4 + n * 40]
                if positions is None:
                    positions = instances
                    origin = struct.unpack_from("<3d", body, 4 + n * 40)
                    for x, y, z, *_, width, depth, height in struct.iter_unpack("<10f", instances):
                        root = (x, y, z)
                        assert root not in roots
                        roots.add(root)
                        geocentric.append(tuple(a + b for a, b in zip(root, origin)))
                        assert 0 < depth <= width < height <= 40
                elif lod == 1:
                    assert positions == instances
                # Instance buffer plus the small mesh, including index data.
                # The tiles of a band share each level's mesh (the renderer's
                # prototype), so the band holds it once.
                upper = n * 44 + 16_384
                assert upper < 256 * 1024
                resident += n * 44
            triangles = [level["triangles"] for level in entry["levels"]]
            assert triangles[0] > triangles[1] > triangles[2]
        resident += len(entries[0]["levels"]) * 16_384
        assert finest == count
        assert far == coverage["far_patches"]
    assert len(roots) == total and total > 8000
    # Public Works records 3 (yew pine) and 4 (evergreen pear).
    for lat, lon in [(37.786528, -122.471140), (37.786301, -122.471304)]:
        assert min(horizontal(lat, lon, p) for p in geocentric) < 0.02
    # Record 1 is 2.59 m from the mapped 10th Avenue centreline (way 406547247).
    assert min(horizontal(37.786610, -122.468983, p) for p in geocentric) > 3
    assert inferred > 4000
    assert resident < 5 * 1024 * 1024
    print(f"{total} unique roots, {inferred} inferred, all LOD buffers <= {resident} bytes")


if __name__ == "__main__":
    main()
