"""Check fitted cockpit pieces against the actual exported, faceted fuselage."""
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
    skin = sections("c172sp", "fuselage", {"paint_white", "paint_trim", "paint_accent", "glass"})
    trim = sections("c172sp", "fuselage", {"panel_charcoal"})
    assert trim
    for station, points in trim.items():
        # Every exterior section is convex. Its starboard edge gives
        # the clearance to both sides by symmetry.
        side = sorted((y, x) for x, y in skin[station] if x >= -1e-6)
        for x, y in points:
            widths = [x0 + (x1-x0) * (y-y0)/(y1-y0)
                      for (y0,x0), (y1,x1) in zip(side, side[1:]) if y0 <= y < y1]
            assert widths and abs(x) < max(widths), (station, x, y)


def pilatus():
    body = sections("pc21", "fuselage")
    canopy = sections("pc21", "canopy")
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
