"""Check that the exported fuselage has no waves, and that the closed canopy fits it."""

from collections import defaultdict
import sys

import glb
from ezfs_blender import geometry as g

SKIN = {"paint_base", "paint_accent", "glass", "paint_frame"}

# Along the forward fuselage and along the tail cone: stations, and heights
# at which the skin runs from end to end, metres. The profile has a hollow
# at the wing or behind the canopy, so the curvature may change its sign a
# few times. The curves of a trace changed it 24 times or more.
WATERLINES = [((2.45, 6.40), (0.0, 0.2, 0.4)), ((6.90, 9.90), (0.6, 0.7, 0.8))]
MAX_TURNS = 5
# A bend that no eye sees, 1/m.
FLAT = 0.004
# The fins on the crown and the keel are within this of the centreline, metres.
FINS = 0.07


def exterior(model, name, origin):
    """The skin of a node: by station, the normals at each point (x, y)."""
    doc = model["json"]
    node = next(node for node in doc["nodes"] if node["name"] == name)
    skin = defaultdict(lambda: defaultdict(set))
    for primitive in doc["meshes"][node["mesh"]]["primitives"]:
        if doc["materials"][primitive["material"]]["name"] not in SKIN:
            continue
        attributes = primitive["attributes"]
        points = glb.accessor(model, attributes["POSITION"])
        normals = glb.accessor(model, attributes["NORMAL"])
        indices = [i for (i,) in glb.accessor(model, primitive["indices"])]
        for face in zip(indices[::3], indices[1::3], indices[2::3]):
            stations = [points[i][2] for i in face]
            if max(stations) - min(stations) < 1e-6:
                continue  # End caps have their own normals.
            for i in face:
                x, y, fs = (p + offset for p, offset in zip(points[i], origin))
                skin[round(fs, 5)][(x, y)].add(normals[i])
    return skin


def slope(section, height):
    """How much the skin turns towards the nose at a height on the right side."""
    side = sorted((y, max(n[2] / n[0] for n in normals)) for (x, y), normals in section.items()
                  if x > FINS and all(n[0] > 0.2 for n in normals))
    return g.polyline(side, height) if side and side[0][0] <= height <= side[-1][0] else None


def turns(body, stations, height):
    """How often the curvature of a waterline changes its sign."""
    rows = [(fs, slope(body[fs], height)) for fs in sorted(body) if stations[0] <= fs <= stations[1]]
    rows = [(fs, s) for fs, s in rows if s is not None]
    assert len(rows) > 25, (stations, height, "too few stations")
    bends = [(b[1] - a[1]) / (b[0] - a[0]) for a, b in zip(rows, rows[1:]) if b[0] - a[0] > 0.005]
    signs = [bend > 0.0 for bend in bends if abs(bend) > FLAT]
    return sum(a != b for a, b in zip(signs, signs[1:]))


def check(path):
    model = glb.load(path)
    nodes = glb.nodes(model)
    body = exterior(model, "fuselage", nodes["fuselage"]["origin"])
    canopy = exterior(model, "canopy", nodes["canopy"]["origin"])

    for stations, heights in WATERLINES:
        for height in heights:
            count = turns(body, stations, height)
            print("FS {} to {} m, WL {} m: the curvature changes its sign {} times".format(*stations, height, count))
            assert count <= MAX_TURNS, (stations, height, count, "the skin has waves")

    assert len(canopy) > 2
    for station, rim in canopy.items():
        sill = min(y for _, y in rim)
        points = [p for p in rim if abs(p[1] - sill) < 1e-6]
        assert len(points) == 2, (station, "expected two sills")
        for x, y in points:
            # Each mesh stores positions relative to its own pivot.
            assert any(abs(bx - x) < 1e-5 and abs(by - y) < 1e-5 for bx, by in body[station]), (
                station, x, y, "the canopy does not fit the sill")
    # The paint and the pieces split the body, but its skin is one surface apart from the fins.
    # The front of the cowl is a flat, tilted face, so this starts behind it.
    for station, points in body.items():
        if not WATERLINES[0][0][0] <= station <= WATERLINES[-1][0][1]:
            continue
        for normals in (normals for (x, _), normals in points.items() if abs(x) > FINS):
            assert all(g.dot(a, b) > 0.9999 for a in normals for b in normals), (station, "a crease in the skin")


if __name__ == "__main__":
    check(sys.argv[1])
