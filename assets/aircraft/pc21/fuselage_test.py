"""Check that the exported exterior meets smoothly around the closed canopy."""

from collections import defaultdict
import sys

import glb
from flightsim_blender import geometry as g


def exterior_normals(model, name, origin):
    doc = model["json"]
    node = next(node for node in doc["nodes"] if node["name"] == name)
    skin = defaultdict(lambda: defaultdict(set))
    for primitive in doc["meshes"][node["mesh"]]["primitives"]:
        material = doc["materials"][primitive["material"]]["name"]
        if material not in {"paint_base", "paint_accent", "glass", "paint_frame"}:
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


def check(path):
    model = glb.load(path)
    nodes = glb.nodes(model)
    body = exterior_normals(model, "fuselage", nodes["fuselage"]["origin"])
    canopy = exterior_normals(model, "canopy", nodes["canopy"]["origin"])
    assert len(canopy) > 2
    ends = {min(canopy), max(canopy)}
    for station, rim in canopy.items():
        if station in ends:
            # The full rim meets the windscreen or rear fuselage here.
            points = rim
            for normals in body[station].values():
                check_normals(normals, station)
        else:
            sill = min(y for _, y in rim)
            points = [p for p in rim if abs(p[1] - sill) < 1e-6]
            assert len(points) == 2, (station, "expected two sills")
        for x, y in points:
            # Each mesh stores positions relative to its own pivot.
            matches = {n for (bx, by), normals in body[station].items()
                       if abs(bx - x) < 1e-5 and abs(by - y) < 1e-5 for n in normals}
            assert matches, (station, x, y, "canopy rim does not fit")
            check_normals(matches | rim[x, y], station)


def check_normals(normals, station):
    assert all(g.dot(a, b) > 0.9999 for a in normals for b in normals), (
        station, "exterior normal discontinuity",
    )


if __name__ == "__main__":
    check(sys.argv[1])
