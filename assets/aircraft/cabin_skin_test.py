"""Check fitted cockpit pieces against the actual exported, faceted fuselage."""
import bisect
from collections import defaultdict
from pathlib import Path

import glb


def sections(aircraft, name, materials=None):
    data = glb.load(Path("assets/aircraft") / aircraft / (aircraft + ".glb"))
    doc = data["json"]
    node = next(n for n in doc["nodes"] if n["name"] == name)
    origin = glb.nodes(data)[name]["origin"]
    rings = defaultdict(set)
    for primitive in doc["meshes"][node["mesh"]]["primitives"]:
        material = doc["materials"][primitive["material"]]["name"]
        if materials is not None and material not in materials:
            continue
        for x, y, z in glb.accessor(data, primitive["attributes"]["POSITION"]):
            # Station, butt line and waterline in metres.
            rings[round(z + origin[2], 5)].add((x + origin[0], y + origin[1]))
    return rings


def cessna():
    skin = sections("c172sp", "fuselage", {"paint_white", "paint_trim", "paint_accent"})
    trim = sections("c172sp", "fuselage", {"panel_charcoal"})
    assert trim
    stations = sorted(skin)
    # Every exterior section is convex. Its starboard edge gives
    # the clearance to both sides by symmetry.
    sides = [sorted((y, x) for x, y in skin[station] if x >= -1e-6) for station in stations]
    for station, points in trim.items():
        # The skin is flat between its stations.
        k = min(max(bisect.bisect_right(stations, station), 1), len(stations) - 1)
        share = (station - stations[k-1]) / (stations[k] - stations[k-1])
        side = [(a[0] + (b[0]-a[0]) * share, a[1] + (b[1]-a[1]) * share) for a, b in zip(sides[k-1], sides[k], strict=True)]
        for x, y in points:
            widths = [x0 + (x1-x0) * (y-y0)/(y1-y0)
                      for (y0,x0), (y1,x1) in zip(side, side[1:]) if y0 <= y < y1]
            assert widths and abs(x) < max(widths), (station, x, y)


def pilatus():
    body = sections("pc21", "fuselage")
    canopy = sections("pc21", "canopy", {"paint_frame", "glass"})
    assert len(canopy) > 2
    for station, points in canopy.items():
        # The closed canopy seats on both fuselage sills at every station.
        sill_height = min(y for _, y in points)
        base = [x for x, y in points if abs(y - sill_height) < 1e-5]
        for side in (min(base), max(base)):
            assert any(abs(x-side) < 1e-5 and abs(y-sill_height) < 1e-5
                       for x, y in body[station]), (station, side, sill_height)


if __name__ == "__main__":
    cessna()
    pilatus()
