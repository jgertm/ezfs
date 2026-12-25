"""Check fitted cockpit pieces against the actual exported, faceted fuselage."""
import bisect
import math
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


def light(aircraft):
    skin = sections(aircraft, "fuselage", {"paint_white", "paint_trim", "paint_accent"})
    trim = sections(aircraft, "fuselage", {"panel_charcoal"})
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


def triangles(aircraft, names, materials):
    """The triangles of some nodes with these materials: corners as (butt line, waterline, station)."""
    data = glb.load(Path("assets/aircraft") / aircraft / (aircraft + ".glb"))
    doc = data["json"]
    for node in doc["nodes"]:
        if node["name"] not in names:
            continue
        origin = glb.nodes(data)[node["name"]]["origin"]
        for primitive in doc["meshes"][node["mesh"]]["primitives"]:
            if doc["materials"][primitive["material"]]["name"] in materials:
                points = [tuple(a + b for a, b in zip(p, origin)) for p in glb.accessor(data, primitive["attributes"]["POSITION"])]
                corners = [points[i] for (i,) in glb.accessor(data, primitive["indices"])]
                yield from zip(corners[::3], corners[1::3], corners[2::3])


def inside(aircraft, first, last, inner, outer):
    """The `inner` materials of the fuselage and the cabin top stay inside its `outer` ones between two stations."""
    near = lambda t: max(p[2] for p in t) > first and min(p[2] for p in t) < last
    # The two sides are not mirror images: their faces have different diagonals.
    for side in (-1, 1):
        def half(materials):
            mirrored = ([(side*x, y, z) for x, y, z in t] for t in triangles(aircraft, ("fuselage", "cabin_top"), materials) if near(t))
            return [t for t in mirrored if max(p[0] for p in t) > 1e-6]
        # Points all over each part: a face can come out where its corners do not.
        shares = [(i/4, j/4, (4-i-j)/4) for i in range(5) for j in range(5-i)]
        points = {tuple(sum(w*q for w, q in zip(share, axis)) for axis in zip(*t))
                  for t in half(inner) for share in shares}
        points = sorted((p for p in points if first < p[2] < last and p[0] > 0), key=lambda p: p[2])
        along = [p[2] for p in points]
        widest = dict.fromkeys(points, 0.0)
        for (x0, y0, z0), (x1, y1, z1), (x2, y2, z2) in half(outer):
            area = (y1-y0)*(z2-z0) - (y2-y0)*(z1-z0)
            if abs(area) < 1e-12:
                continue
            low, high = min(z0, z1, z2), max(z0, z1, z2)
            for p in points[bisect.bisect_left(along, low):bisect.bisect_right(along, high)]:
                u = ((p[1]-y0)*(z2-z0) - (y2-y0)*(p[2]-z0)) / area
                v = ((y1-y0)*(p[2]-z0) - (p[1]-y0)*(z1-z0)) / area
                if min(u, v, 1-u-v) >= -1e-9:
                    widest[p] = max(widest[p], x0 + u*(x1-x0) + v*(x2-x0))
        outside = [p for p in points if p[0] > widest[p]]
        assert points and not outside, "{} of {} points come out through the skin: {}".format(len(outside), len(points), outside[:5])


def inlets(aircraft):
    """The cooling air inlets show from ahead, one on each side of the spinner."""
    step = .005
    faces = [(material == "inlet_black", t) for material in ("inlet_black", "paint_white", "paint_trim", "paint_accent")
             for t in triangles(aircraft, ("fuselage",), {material})]
    lows, highs = zip(*[(min(p[1] for p in t), max(p[1] for p in t)) for black, t in faces if black])
    first = {}
    for black, ((x0, y0, z0), (x1, y1, z1), (x2, y2, z2)) in faces:
        area = (x1-x0)*(y2-y0) - (x2-x0)*(y1-y0)
        # A face is drawn from its front only, and the nose points to -z.
        if area > -1e-9:
            continue
        for i in range(math.ceil(min(x0, x1, x2)/step), math.floor(max(x0, x1, x2)/step) + 1):
            for j in range(math.ceil(max(min(y0, y1, y2), min(lows))/step), math.floor(min(max(y0, y1, y2), max(highs))/step) + 1):
                u = ((i*step-x0)*(y2-y0) - (x2-x0)*(j*step-y0)) / area
                v = ((x1-x0)*(j*step-y0) - (i*step-x0)*(y1-y0)) / area
                if min(u, v, 1-u-v) >= 0:
                    first[i, j] = min(first.get((i, j), (math.inf, False)), (z0 + u*(z1-z0) + v*(z2-z0), black))
    for side in (-1, 1):
        seen = sum(black for (i, _), (_, black) in first.items() if i*side > 0) * step**2
        assert seen > .01, "{}: {:.4f} m2 of the inlet on side {} show".format(aircraft, seen, side)


def airliner(aircraft):
    """No part of the lining is outside the skin and the glass, on parallel rays from the side, above and ahead."""
    step, cabin = .01, 4.6
    lining = {"interior", "ceiling"}
    faces = [(material in lining, t) for material in ("white", "glass", *lining) for t in triangles(aircraft, ("fuselage", "cabin_top"), {material}) if min(p[2] for p in t) < cabin]
    dot = lambda a, b: sum(x*y for x, y in zip(a, b))
    # The direction of each view, and two axes across it.
    for toward, right, up in (((1, 0, 0), (0, 0, 1), (0, 1, 0)), ((.5, .866, 0), (0, 0, 1), (.866, -.5, 0)), ((0, .6, -.8), (1, 0, 0), (0, .8, .6))):
        first = {}
        for inside, t in faces:
            (x0, y0, d0), (x1, y1, d1), (x2, y2, d2) = [(dot(p, right)/step, dot(p, up)/step, dot(p, toward)) for p in t]
            area = (x1-x0)*(y2-y0) - (x2-x0)*(y1-y0)
            if abs(area) < 1e-9:
                continue
            for i in range(math.ceil(min(x0, x1, x2)), math.floor(max(x0, x1, x2)) + 1):
                for j in range(math.ceil(min(y0, y1, y2)), math.floor(max(y0, y1, y2)) + 1):
                    u = ((i-x0)*(y2-y0) - (x2-x0)*(j-y0)) / area
                    v = ((x1-x0)*(j-y0) - (i-x0)*(y1-y0)) / area
                    if min(u, v, 1-u-v) >= 0:
                        first[i, j] = max(first.get((i, j), (-math.inf, False)), (d0 + u*(d1-d0) + v*(d2-d0), inside))
        outside = [ray for ray, (_, inside) in first.items() if inside]
        assert first and not outside, "{}: the lining shows on {} of {} rays along {}".format(aircraft, len(outside), len(first), toward)


if __name__ == "__main__":
    light("c172sp")
    for aircraft in ("c172sp", "pa28", "sr22"):
        inlets(aircraft)
    # At the instrument panel and at the baggage wall, where the skin draws in.
    for first, last in ((1.2, 1.6), (3.8, 4.1)):
        inside("pa28", first, last, {"panel_charcoal"}, {"paint_white", "paint_trim", "paint_accent", "glass"})
    for first, last in ((2.6, 3.1), (5.2, 5.6)):
        inside("sr22", first, last, {"panel_charcoal"}, {"paint_white", "paint_trim", "paint_accent", "glass"})
    pilatus()
    # Beside the windshield, where the fuselage narrows fast. The black skin ends ahead of it.
    inside("t38a", 2.95, 3.4, {"interior", "black"}, {"white", "glass"})
    airliner("b738")
    airliner("crj7")
