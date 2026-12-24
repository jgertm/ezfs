"""The Pilatus PC-21 as a model description.

`build(airframe)` is a pure function from the parsed airframe.toml to the
plain-data description documented in tools/blender/ezfs_blender/
description.py. Everything is in the station frame, in the airframe file's
units (millimetres): x is the fuselage station (aft), y the butt line
(right), z the waterline (up).

Every dimension comes from airframe.toml, which records its source. What
is left in this file is shape: how many points, how round a tip is.
"""

import bisect
import functools
import math

from ezfs_blender import geometry as g

FORWARD = (-1.0, 0.0, 0.0)
AFT = (1.0, 0.0, 0.0)
RIGHT = (0.0, 1.0, 0.0)
LEFT = (0.0, -1.0, 0.0)
UP = (0.0, 0.0, 1.0)
DOWN = (0.0, 0.0, -1.0)


def tan(degrees):
    return math.tan(math.radians(degrees))


def piece(material, mesh):
    return {"material": material, **mesh}


def mirror_point(p):
    return (p[0], -p[1], p[2])


def mirror_pieces(pieces):
    """The pieces on the other side, with their own normals too."""
    def mirrored(p):
        out = {**p, **g.mirrored(p)}
        if "corner_normals" in p:
            # `g.mirrored` turns each face round.
            out["corner_normals"] = [n and [mirror_point(v) for v in reversed(n)] for n in p["corner_normals"]]
        return out
    return [mirrored(p) for p in pieces]


def articulation(airframe, name, axis):
    """The articulation record of part `name`: its entry in airframe.toml plus the hinge axis."""
    return {**airframe["parts"][name], "axis": axis}


def part(name, pivot, meshes, parent=None, articulation=None):
    return {"name": name, "parent": parent, "pivot": pivot, "meshes": meshes, "articulation": articulation}


def line(points):
    """Linear `y(x)` through two or more [x, y] points, extrapolated beyond the ends."""
    points = sorted(points)

    def at(x):
        (x0, y0), (x1, y1) = (points[0], points[1]) if x <= points[1][0] else (points[-2], points[-1])
        for a, b in zip(points, points[1:]):
            if a[0] <= x <= b[0]:
                (x0, y0), (x1, y1) = a, b
        return y0 + (y1 - y0) * (x - x0) / (x1 - x0)
    return at


def spline(points):
    """The natural cubic spline through `points`: its curvature has no steps, so that it shows no waves."""
    xs, ys = [p[0] for p in points], [p[1] for p in points]
    h = [b - a for a, b in zip(xs, xs[1:])]
    # The second derivatives, by elimination down the tridiagonal system.
    c, d = [0.0], [0.0]
    for i in range(1, len(xs) - 1):
        k = 2.0 * (h[i - 1] + h[i]) - h[i - 1] * c[-1]
        rhs = 6.0 * ((ys[i + 1] - ys[i]) / h[i] - (ys[i] - ys[i - 1]) / h[i - 1])
        c.append(h[i] / k)
        d.append((rhs - h[i - 1] * d[-1]) / k)
    bend = [0.0] * len(xs)
    for i in range(len(xs) - 2, 0, -1):
        bend[i] = d[i] - c[i] * bend[i + 1]

    def at(x):
        x = min(max(x, xs[0]), xs[-1])
        i = min(max(bisect.bisect_right(xs, x) - 1, 0), len(h) - 1)
        a, b = (xs[i + 1] - x) / h[i], (x - xs[i]) / h[i]
        return a * ys[i] + b * ys[i + 1] + ((a**3 - a) * bend[i] + (b**3 - b) * bend[i + 1]) * h[i] ** 2 / 6.0
    return at


def rounded(points, reach):
    """Straight lines through `points`, with a parabola over `reach` to each side of every corner."""
    straight = line(points)

    def at(x):
        for x1, y1 in points[1:-1]:
            if abs(x - x1) < reach:
                y0, y2, t = straight(x1 - reach), straight(x1 + reach), (x - x1 + reach) / (2.0 * reach)
                return (1 - t) ** 2 * y0 + 2 * t * (1 - t) * y1 + t * t * y2
        return straight(x)
    return at


def with_faces(mesh, materials):
    return {**mesh, "face_materials": materials}


# --- fuselage ------------------------------------------------------------

def fuselage_surface(airframe):
    """The skin of the fuselage without the canopy, as a function of station and angle.

    `at(fs)` gives the section at a fuselage station: its `top` and
    `bottom`, `point(phi)` on the right-hand side, from the keel at -90
    degrees to the crown at 90, `angle(wl)`, its inverse in height, and
    `normal(phi)`, the outward normal of the skin there.
    """
    body, shaft = airframe["fuselage"]["body"], airframe["propeller"]["thrust_line"]
    first, last = body["top"][0][0], body["top"][-1][0]
    top, half_width, centre = (spline(body[key]) for key in ("top", "half_width", "centre"))
    runs = [(run[0][0], run[-1][0], spline(run)) for run in body["bottom"]]
    terms = [spline([(row[0], row[k]) for row in body["shape"]]) for k in range(1, len(body["shape"][0]))]

    def bottom(fs):
        for a, b, curve in runs:
            if a <= fs <= b:
                return curve(fs)
        (_, a, before), (b, _, after) = next(pair for pair in zip(runs, runs[1:]) if pair[0][1] < fs < pair[1][0])
        return g.lerp(before(a), after(b), (fs - a) / (b - a))

    def widest(shape):
        """The largest value of radius(phi) cos(phi). A search over fixed angles alone puts creases in the skin."""
        def width(t):  # `t` is the angle from the keel, radians
            return sum(c * math.cos(k * t) for k, c in enumerate(shape)) * math.sin(t)

        def slope(t):
            return sum(c * (math.cos(k * t) * math.cos(t) - k * math.sin(k * t) * math.sin(t)) for k, c in enumerate(shape))

        step = math.radians(5.0)
        best = max((math.radians(t) for t in range(30, 151, 5)), key=width)
        a, b = best - step, best + step
        for _ in range(40):
            mid = (a + b) / 2
            a, b = (mid, b) if slope(mid) > 0.0 else (a, mid)
        return width((a + b) / 2)

    @functools.lru_cache(maxsize=None)
    def at(fs):
        hw, zm, high, low = half_width(fs), centre(fs), top(fs), bottom(fs)
        shape = [term(fs) for term in terms]
        radius = lambda phi: sum(c * math.cos(k * math.radians(phi + 90.0)) for k, c in enumerate(shape))
        # `half_width` is that of the widest point.
        hw /= widest(shape)
        # The front of the cowl is square to the thrust line.
        tilt = tan(shaft["down"]) * min(1.0, max(0.0, 1.0 - (fs - first) / 250.0))

        @functools.lru_cache(maxsize=None)
        def point(phi):
            r, a = radius(phi), math.radians(phi)
            y = 0.0 if abs(phi) >= 90.0 else hw * r * math.cos(a)
            z = zm + r * math.sin(a) * (high - zm if phi >= 0.0 else zm - low)
            return (fs - tilt * (z - shaft["hub_wl"]), y, z)

        def angle(wl):
            a, b = -90.0, 90.0
            for _ in range(40):
                mid = (a + b) / 2
                a, b = (mid, b) if point(mid)[2] < wl else (a, mid)
            return (a + b) / 2

        @functools.lru_cache(maxsize=None)
        def normal(phi):
            before, after = at(max(first, fs - 1.0)), at(min(last, fs + 1.0))
            along = g.sub(after["point"](phi), before["point"](phi))
            around = g.sub(point(min(90.0, phi + 0.5)), point(max(-90.0, phi - 0.5)))
            n = g.cross(around, along)
            return g.unit((n[0], 0.0 if abs(phi) >= 90.0 else n[1], n[2]))

        # The fitted shape moves the crown and the keel by a little.
        return {"fs": fs, "top": point(90.0)[2], "bottom": point(-90.0)[2], "half_width": hw, "centre": zm,
                "point": point, "angle": angle, "normal": normal, "at": at}

    return at


def canopy_surface(airframe):
    """The canopy as a function of station: a shell of its own on the sill, not a part of the body's curve.

    `at(fs)` has `point(a)` and `normal(a)`, from the sill at 0 to the
    crown at 90 degrees, and `angle(wl)`.
    """
    canopy, body = airframe["fuselage"]["canopy"], fuselage_surface(airframe)
    top, sill, (first, last) = spline(canopy["top"]), rounded(canopy["sill"], canopy["corner"]), canopy["fs"]
    up, across = canopy["up"], canopy["across"]

    @functools.lru_cache(maxsize=None)
    def size(fs):
        foot = body(fs)["point"](body(fs)["angle"](sill(fs)))
        return foot[1], foot[2], top(fs) - foot[2]

    @functools.lru_cache(maxsize=None)
    def at(fs):
        half, low, height = size(fs)

        def point(a):
            a = math.radians(a)
            return (fs, 0.0 if a >= math.pi / 2 else half * math.cos(a) ** (2.0 / across), low + height * math.sin(a) ** (2.0 / up))

        def normal(a):
            _, y, z = point(a)

            def level(x):
                w, base, h = size(x)
                return (y / w) ** across + (max(z - base, 0.0) / h) ** up

            before, after = max(first, fs - 1.0), min(last, fs + 1.0)
            return g.unit(((level(after) - level(before)) / (after - before), across * (y / half) ** (across - 1.0) / half,
                           up * ((z - low) / height) ** (up - 1.0) / height))

        def angle(wl):
            return math.degrees(math.asin(min(max((wl - low) / height, 0.0), 1.0) ** (up / 2.0)))

        return {"fs": fs, "point": point, "normal": normal, "angle": angle}

    return at


def skin_loft(rings, closure_edges=()):
    """Loft rings of (point, normal), with the skin's own normals except on the closures.

    The normals are those of the measured surface, however paint and glass
    split the rings, so the pieces meet smoothly.
    """
    mesh = g.loft([[p for p, _ in ring] for ring in rings])
    normals = [n for ring in rings for _, n in ring]
    per_ring = len(rings[0])
    mesh["corner_normals"] = [
        None if i % per_ring in closure_edges else [normals[j] for j in face]
        for i, face in enumerate(mesh["faces"][:-2])
    ] + [None, None]
    return mesh


def side_points(section, a, b, count):
    """`count + 1` (point, normal) up the right side of `section`, from angle `a` to `b`."""
    return [(section["point"](phi), section["normal"](phi)) for phi in (g.lerp(a, b, k / count) for k in range(count + 1))]


def ring_from_right(right, across=0):
    """A closed ring of (point, normal) up the right side, mirrored down the left.

    Ends of `right` on the centreline are shared with the left. Where an
    end is off the centreline, `across` points on a straight line join it
    to its mirror image: a flat deck or base.
    """
    on_centre = lambda p: abs(p[0][1]) < 1e-3
    left = [(mirror_point(p), mirror_point(n)) for p, n in reversed(right)]
    if on_centre(right[0]):
        left = left[:-1]
    if on_centre(right[-1]):
        left = left[1:]
    bridge = lambda a, b: [(g.lerp3(a[0], b[0], k / (across + 1)), UP) for k in range(1, across + 1)]
    if not on_centre(right[-1]):
        return right + bridge(right[-1], left[0]) + left
    if not on_centre(right[0]):
        return right + left + bridge(left[-1], right[0])
    return right + left


# Bands up one side of the fuselage, keel to crown: belly, accent stripe,
# side up to the sill, and the crown. The canopy has the frame and the glass.
BANDS = [10, 2, 8, 8]
CANOPY_BANDS = [2, 12]


def band_angles(airframe, section):
    """The stripe's edges and the sill as angles, kept inside the section and in order."""
    fus, top, bottom, fs = airframe["fuselage"], section["top"], section["bottom"], section["fs"]
    canopy, stripe = fus["canopy"], fus["stripe"]["line"]
    span = top - bottom
    low = g.polyline([(s[0], s[1]) for s in stripe], fs)
    heights = [low, low + g.polyline([(s[0], s[2]) for s in stripe], fs)]
    start, end = canopy["fs"]
    if start <= fs <= end:
        heights.append(rounded(canopy["sill"], canopy["corner"])(fs))
    out, floor = [], bottom + 0.08 * span
    for z in heights:
        floor = min(max(z, floor), top)
        out.append(section["angle"](floor))
        floor += 0.03 * span
    if len(out) == 2:
        # Outside the canopy this row carries no paint edge. Ease its angle
        # from the sill to the shoulder slowly, so that the faces stay square.
        edge = min(max(fs, start), end)
        t = min(1.0, abs(fs - edge) / (900.0 if fs < start else 1500.0))
        sill = band_angles(airframe, section["at"](edge))[2]
        shoulder = section["angle"](section["centre"] + 0.6 * (top - section["centre"]))
        out.append(max(g.lerp(sill, shoulder, t * t * (3 - 2 * t)), section["angle"](min(floor, top))))
    return out


def banded(section, angles, bands):
    """Points up the right side of `section`, each band between two `angles` in its number of steps."""
    right = []
    for a, b, n in zip(angles, angles[1:], bands):
        right += side_points(section, a, b, n)[:-1]
    return right + side_points(section, angles[-1], angles[-1], 1)[-1:]


def body_materials(airframe, sections, bands):
    """Face materials of a loft of banded rings; the front face of the chin is the mouth of the intake."""
    stripe, intake = airframe["fuselage"]["stripe"]["line"], airframe["fuselage"]["intake"]
    per_side = sum(bands)
    out = []
    for a, b in zip(sections, sections[1:]):
        mid = (a["fs"] + b["fs"]) / 2
        mouth = intake["fs"][0] < mid < intake["fs"][1]
        lowest = band_angles(airframe, b)[0]
        for i in range(2 * per_side):
            band, _ = g.band_of_face(i, bands)
            k = min(i, 2 * per_side - 1 - i)
            outer = b["point"](g.lerp(-90.0, lowest, min(1.0, (k + 1) / bands[0])))[1]
            if mouth and band == 0 and outer <= intake["half_width"]:
                out.append("cockpit_dark")
            elif band == 1 and stripe[0][0] <= mid <= stripe[-1][0]:
                out.append("paint_accent")
            else:
                out.append("paint_base")
    return out + ["paint_base", "paint_base"]


def fuselage_stations(airframe, first, last, step=120.0):
    fus = airframe["fuselage"]
    canopy = fus["canopy"]
    marks = sorted({run[k][0] for run in fus["body"]["bottom"] for k in (0, -1)} | set(canopy["fs"]) | {fus["body"]["top"][0][0]}
                   | set(fus["intake"]["fs"]) | {fus["stripe"]["line"][0][0], fus["stripe"]["line"][-1][0]})
    return g.subdivide([fs for fs in marks if first <= fs <= last], step)


def edge_fin(outline, root, sense):
    """A thin fin along the fuselage from its `outline`, rows of [FS, WL of the edge, half thickness].

    `root(fs)` is the height it starts from, inside the skin, and `sense`
    is 1 where the fin rises from it and -1 where it hangs down. The edge is rounded.
    """
    rings = []
    for fs, edge, half in outline:
        base = root(fs)
        depth = max(edge - base if sense > 0 else base - edge, 1.0)
        round_ = min(half, 0.8 * depth)
        arc = [(half * math.cos(a), edge - sense * round_ * (1.0 - math.sin(a)))
               for a in (math.radians(18.0 * k) for k in range(11))]
        rings.append([(fs, half, base)] + [(fs, y, z) for y, z in arc] + [(fs, -half, base)])
    return g.loft(rings)


def resampled(points, count):
    """`count` points at equal distances along a polyline of points."""
    marks = [0.0]
    for a, b in zip(points, points[1:]):
        marks.append(marks[-1] + g.norm(g.sub(b, a)))
    axis = [[(m, p[i]) for m, p in zip(marks, points)] for i in range(3)]
    return [tuple(g.polyline(a, marks[-1] * k / (count - 1)) for a in axis) for k in range(count)]


def grid_normals(rows, outward):
    """The normals of a surface through a grid of points; `outward` is a direction on its outer side."""
    def normal(i, k):
        along = g.sub(rows[min(i + 1, len(rows) - 1)][k], rows[max(i - 1, 0)][k])
        across = g.sub(rows[i][min(k + 1, len(rows[i]) - 1)], rows[i][max(k - 1, 0)])
        n = g.cross(along, across)
        n = n if g.norm(n) > 1e-9 else outward
        return g.unit(n if g.dot(n, outward) >= 0.0 else g.scale(n, -1.0))
    return [[normal(i, k) for k in range(len(row))] for i, row in enumerate(rows)]


def fillet_curve(a, na, b, nb, hollow, count):
    """A hollow curve from `a` to `b` that leaves each skin along it, given the skins' normals."""
    middle = g.lerp3(a, b, 0.5)
    # The corner: the point nearest the middle on both tangent planes. The
    # small term keeps it near where the skins are almost parallel.
    p, q, c = g.dot(na, g.sub(a, middle)), g.dot(nb, g.sub(b, middle)), g.dot(na, nb)
    det = 1.02 * 1.02 - c * c
    corner = g.add(middle, g.add(g.scale(na, (1.02 * p - c * q) / det), g.scale(nb, (1.02 * q - c * p) / det)))
    p1, p2 = g.lerp3(a, corner, hollow), g.lerp3(b, corner, hollow)
    curve = []
    for k in range(count + 1):
        t = k / count
        weights = ((1 - t) ** 3, 3 * t * (1 - t) ** 2, 3 * t * t * (1 - t), t**3)
        curve.append(tuple(sum(w * v[i] for w, v in zip(weights, (a, p1, p2, b))) for i in range(3)))
    return curve, corner


def wing_fillet(airframe):
    """The fillet from the fuselage to the right wing, from the trailing edge round the leading edge to the belly."""
    data, skin = airframe["fuselage"]["wing_fillet"], fuselage_surface(airframe)
    lead = line(airframe["wing"]["planform"]["leading_edge"])
    root = lambda d: math.copysign(math.sqrt(abs(d)), d)
    rows = [(fs, wl, root(aft), bl) for fs, wl, aft, bl in data["edges"]]
    marks = [0.0]
    for a, b in zip(rows, rows[1:]):
        marks.append(marks[-1] + math.hypot(b[0] - a[0], b[1] - a[1]))
    edges = [spline([(m, row[i]) for m, row in zip(marks, rows)]) for i in range(4)]

    def on_wing(along, bl):
        """The point and normal on the wing's skin, `along` the root of the distance aft of the leading edge."""
        def at(s, y):
            st = wing_station(airframe, y)
            x = min(fraction_at_fs(st, lead(y) + s * s), 1.0)
            return chord_point(st, x, st["section"][0 if s >= 0.0 else 1](max(x, 0.0)) * st["chord"])
        n = g.unit(g.cross(g.sub(at(along + 0.3, bl), at(along - 0.3, bl)), g.sub(at(along, bl + 5.0), at(along, bl - 5.0))))
        return at(along, bl), n

    count = 10
    curves, rings = [], []
    # Closer together round the leading edge, where it turns.
    steps = sorted({*g.subdivide(marks, 110.0), *g.subdivide([marks[7], marks[-3]], 28.0)})
    for m in steps:
        fs, wl, along, bl = (edge(m) for edge in edges)
        section = skin(fs)
        phi = section["angle"](wl)
        a, na = section["point"](phi), section["normal"](phi)
        b, nb = on_wing(along, bl)
        curve, corner = fillet_curve(a, na, b, nb, data["hollow"], count)
        curves.append((curve, na, nb))
        # It closes inside the fuselage and the wing.
        rings.append(curve + [g.add(b, g.scale(nb, -25.0)), g.add(corner, g.scale(g.add(na, nb), -25.0)), g.add(a, g.scale(na, -25.0))])
    normals = grid_normals([c for c, _, _ in curves], RIGHT)
    for k, (_, na, nb) in enumerate(curves):
        row = grid_normals([c for c, _, _ in curves[max(k - 1, 0):k + 2]], g.unit(g.add(na, nb)))[min(k, 1)]
        normals[k] = [na] + row[1:-1] + [nb]
    return shell(rings, normals, count), curves[0][0], normals[0]


def shell(rings, normals, count):
    """Loft `rings`, whose first `count + 1` points are the skin with these normals and the others are inside."""
    mesh, n = g.loft(rings), len(rings[0])
    flat = [v for row in normals for v in row + [None] * (n - len(row))]
    mesh["corner_normals"] = [[flat[v] for v in face] if len(face) == 4 and i % n < count else None for i, face in enumerate(mesh["faces"])]
    return mesh


def wing_fairing_aft(airframe, fillet_end, end_normals):
    """What the fillet goes on as behind the wing: an upper side, an edge that fades, and a lower side to the belly."""
    data, skin = airframe["fuselage"]["wing_fillet"], fuselage_surface(airframe)
    count = 10

    def on_skin(fs, wl):
        section = skin(fs)
        return section["point"](section["angle"](wl))

    stations = []
    for row in data["aft"]:
        fs, place = row["fs"], lambda points: [(row["fs"], y, z) for y, z in points]
        # The fillet's own end is the first upper side.
        upper = [on_skin(fs, row["upper"][0][1])] + place(row["upper"][1:]) if "upper" in row else fillet_end
        lower = place(row["lower"][:-1]) + [on_skin(fs, row["lower"][-1][1])]
        stations.append((fs, (upper if upper is fillet_end else resampled(upper, count + 1)) + resampled(lower, count + 1)))
    # The aft end is half an ellipse on the skin.
    fs0, last = stations[-1]
    end, middle = data["nose"]
    for turn in (30.0, 55.0, 75.0, 90.0):
        c, s = math.cos(math.radians(turn)), math.sin(math.radians(turn))
        fs = g.lerp(fs0, end, s)
        ring = []
        for p in last:
            q = on_skin(fs, middle + (p[2] - middle) * max(c, 0.02))
            proud = max(p[1] - on_skin(fs0, p[2])[1], 0.0) * c
            ring.append((fs, q[1] + proud, q[2]))
        stations.append((fs, ring))
    # Smooth along the fuselage, point by point.
    axes = [[g.smooth_curve([(fs, ring[k][i]) for fs, ring in stations]) for i in (1, 2)] for k in range(2 * count + 2)]
    rings = [stations[0][1]]
    for fs in g.subdivide([fs for fs, _ in stations], 45.0)[1:]:
        points = [(fs, y(fs), z(fs)) for y, z in axes]
        # Everywhere outside the skin, which it meets at its ends.
        rings.append([(fs, max(p[1], on_skin(fs, p[2])[1] + 4.0 * math.sin(math.pi * k / (len(points) - 1))), p[2]) for k, p in enumerate(points)])
    upper, lower = (grid_normals([r[a:b] for r in rings], out) for a, b, out in ((0, count + 1, RIGHT), (count + 1, None, (0.0, 0.5, -1.0))))
    upper[0] = end_normals
    normals = []
    for u, v in zip(upper, lower):
        # Where the edge has faded, both sides share its normal.
        if g.dot(u[-1], v[0]) > 0.8:
            u[-1] = v[0] = g.unit(g.add(u[-1], v[0]))
        normals.append(u + v)
    inside = [r + [(r[0][0], 0.5 * r[-1][1], (r[0][2] + r[-1][2]) / 2)] for r in rings]
    return shell(inside, normals, 2 * count + 1)


def fairings(airframe):
    """The fillet of the wing root and the strake into the tailplane root, on each side."""
    def tail_ring(section):
        fs, points = section["fs"], section["outline"]
        upper = resampled([(fs, y, z) for y, z in points[:3]], 7)
        lower = resampled([(fs, y, z) for y, z in points[2:]], 7)
        return upper + lower[1:]

    fillet, *end = wing_fillet(airframe)
    sides = [piece("paint_base", fillet), piece("paint_base", wing_fairing_aft(airframe, *end)),
             piece("paint_base", g.loft([tail_ring(s) for s in airframe["fuselage"]["tail_strakes"]["sections"]]))]
    return sides + mirror_pieces(sides)


def fuselage(airframe):
    """Fuselage skin in three closed pieces: ahead of the canopy, under it (open to a dark
    cockpit deck at the sill), and behind it; with the fins along it and the tail light."""
    fus = airframe["fuselage"]
    profile = fus["profile"]
    at = fuselage_surface(airframe)
    first, last = fus["body"]["top"][0][0], fus["body"]["top"][-1][0]
    c0, c1 = fus["canopy"]["fs"]

    def full(a, b):
        sections = [at(fs) for fs in fuselage_stations(airframe, a, b, step=60.0)]
        rings = [ring_from_right(banded(s, [-90.0] + band_angles(airframe, s) + [90.0], BANDS)) for s in sections]
        return with_faces(skin_loft(rings), body_materials(airframe, sections, BANDS))

    # Under the canopy: the three lower bands, then a flat deck across at the sill.
    lower, deck = BANDS[:3], 6
    side = sum(lower)
    deck_edges = range(side, side + deck + 1)
    sections = [at(fs) for fs in fuselage_stations(airframe, c0, c1, step=60.0)]
    rings = [ring_from_right(banded(s, [-90.0] + band_angles(airframe, s), lower), across=deck) for s in sections]
    per_ring = len(rings[0])
    # Right side keel to sill, the deck, then the left side sill to keel.
    band = lambda i: g.band_of_face(i if i < side else per_ring - 1 - i, lower)[0]
    around = ["cockpit_dark" if i in deck_edges else "paint_accent" if band(i) == 1 else "paint_base" for i in range(per_ring)]
    cockpit = with_faces(skin_loft(rings, deck_edges), around * (len(rings) - 1) + ["paint_base", "paint_base"])

    dorsal = edge_fin(fus["dorsal"]["outline"], lambda fs: at(fs)["top"] - 25.0, 1.0)
    ventral = edge_fin(fus["ventral"]["outline"], lambda fs: at(fs)["bottom"] + 25.0, -1.0)
    radius, reach = profile["tail_light_radius"], profile["tail_light_fs"] - last
    light = g.revolve([(-5.0, radius), (0.45 * reach, radius), (0.7 * reach, 0.8 * radius), (0.9 * reach, 0.5 * radius), (reach, 0.0)],
                      (last, 0.0, profile["tail_light_wl"]), AFT, 12)
    return [
        full(first, c0),
        cockpit,
        full(c1, last),
        piece("paint_base", dorsal),
        piece("paint_base", ventral),
        piece("light_clear", light),
    ]


def canopy_part(airframe):
    """The canopy above the sill, closed underneath by a dark base, hinged along the right sill."""
    canopy = airframe["fuselage"]["canopy"]
    at = canopy_surface(airframe)
    sections = [at(fs) for fs in fuselage_stations(airframe, *canopy["fs"], step=60.0)]
    across = 6
    around = sum(CANOPY_BANDS)
    edge = rounded(canopy["glass"], canopy["corner"])
    glass = lambda s: min(max(s["angle"](edge(s["fs"])), 4.0), 86.0)

    rings = [ring_from_right(banded(s, [0.0, glass(s), 90.0], CANOPY_BANDS), across=across) for s in sections]
    per_ring = len(rings[0])
    base_edges = range(2 * around, per_ring)
    faces = []
    for a, b in zip(sections, sections[1:]):
        glazed = canopy["glass"][0][0] <= (a["fs"] + b["fs"]) / 2 <= canopy["glass"][-1][0]
        for i in range(per_ring):
            framed = min(i, 2 * around - 1 - i) < CANOPY_BANDS[0] or not glazed
            faces.append("cockpit_dark" if i in base_edges else "paint_frame" if framed else "glass")
    mesh = with_faces(skin_loft(rings, base_edges), faces + ["paint_frame", "paint_frame"])

    # Only the front of a face is drawn, so the pilot needs a lining to see
    # the frame: a closed shell inside each run of the frame.
    def lining(run):
        ring = lambda points: [g.add(p, g.scale(n, -d)) for d, row in ((2.0, points), (7.0, points[::-1])) for p, n in row]
        return piece("cockpit_dark", g.loft([ring(points) for points in run]))

    def lip(a, b, share=0.2):
        """A point (or a row of points) that goes on from `a` towards `b`, over the edge of the glass."""
        if isinstance(a, list):
            return [lip(p, q, share) for p, q in zip(a, b)]
        return g.lerp3(a[0], b[0], share), g.unit(g.lerp3(a[1], b[1], share))

    middle = [(a["fs"] + b["fs"]) / 2 for a, b in zip(sections, sections[1:])]
    front = sum(m < canopy["glass"][0][0] for m in middle)
    rear = sum(m <= canopy["glass"][-1][0] for m in middle)
    over = [ring[:2 * around + 1] for ring in rings]
    linings = [lining(run) for run in (
        over[:front + 1] + [lip(over[front], over[front + 1])] if front else [],
        [lip(over[rear], over[rear - 1])] + over[rear:] if rear < len(over) - 1 else [],
    ) if run]
    foot = CANOPY_BANDS[0]
    right = [row[:foot + 1] + [lip(row[foot], row[foot + 1])] for row in over[front:rear + 1]]
    linings += [lining(right), lining([[(mirror_point(p), mirror_point(n)) for p, n in row] for row in right])]

    # The arch between the cockpits: a strap over the glass, leaning forward from the crown to the sills.
    (s0, s1), (c0, c1) = canopy["arch"]["sill"], canopy["arch"]["crown"]
    foot_wl, crown_wl = edge(s0), at(c0)["point"](90.0)[2]

    def strap(t):
        """A section of the strap: `t` runs from the right sill at 0 over the crown at 0.5 to the left at 1."""
        up = 1.0 - abs(2.0 * t - 1.0)
        rows = []
        for foot, crown in ((s0, c0), (s1, c1)):
            fs = foot
            for _ in range(6):  # the station at which the leaning edge reaches this height on the skin
                section = at(fs)
                phi = g.lerp(0.0, 90.0, up)
                fs = g.lerp(foot, crown, min(1.0, max(0.0, (section["point"](phi)[2] - foot_wl) / (crown_wl - foot_wl))))
            section = at(fs)
            phi = g.lerp(0.0, 90.0, up)
            p, n = section["point"](phi), section["normal"](phi)
            rows.append([g.add(p, g.scale(n, d)) for d in (4.0, -10.0)])
        (front_out, front_in), (rear_out, rear_in) = rows
        ring = [front_out, rear_out, rear_in, front_in]
        return ring if t <= 0.5 else [mirror_point(p) for p in ring]

    arch = piece("paint_frame", g.loft([strap(k / 24) for k in range(25)]))

    def hinge_point(fs):
        return at(fs)["point"](0.0)

    front, rear = (hinge_point(fs) for fs in canopy["hinge_fs"])
    axis = g.unit(g.sub(front, rear))
    pivot = g.lerp3(front, rear, 0.5)
    return [part("canopy", pivot, [mesh] + linings, articulation=articulation(airframe, "canopy", axis)),
            part("canopy_arch", pivot, [arch], parent="canopy")]


def exhausts(airframe):
    """A stack on each side: oval sections from the cowl to the outlet, with a dark bore."""
    rows = airframe["fuselage"]["exhaust"]["sections"]

    def ring(row, size=1.0, back=0.0):
        (x0, y0), (x1, y1), wl, half = row
        middle = ((x0 + x1) / 2, (y0 + y1) / 2, wl)
        across = (size * (x0 - x1) / 2, size * (y0 - y1) / 2, 0.0)
        inward = g.unit((-across[1], across[0], 0.0))
        inward = inward if inward[0] < 0.0 else g.scale(inward, -1.0)
        return [g.add(g.add(middle, g.scale(inward, back)), p) for p in g.ellipse(across, UP, 1.0, size * half, 20)]

    tube = g.loft([ring(r) for r in rows] + [ring(rows[-1], 0.93), ring(rows[-1], 0.88, 90.0)])
    bore = 20 * len(rows)   # the faces from the lip inwards
    materials = ["exhaust_metal" if i < bore else "cockpit_dark" for i in range(len(tube["faces"]) - 2)] + ["exhaust_metal", "cockpit_dark"]
    pieces = [with_faces(tube, materials)]
    root = rows[0]
    return part("exhaust", (root[0][0], root[0][1], root[2]), pieces + mirror_pieces(pieces))


# --- wing ----------------------------------------------------------------

def tabulated_section(xs, upper, lower):
    """Functions `upper(x)`, `lower(x)` through heights in percent of the chord at `xs` percent.

    They are smooth in the square root of x, which makes the nose round.
    """
    def side(zs):
        at = g.smooth_curve([(0.0, 0.0)] + [(math.sqrt(x / 100.0), z / 100.0) for x, z in zip(xs, zs)])
        return functools.lru_cache(maxsize=None)(lambda x: at(math.sqrt(max(x, 0.0))))
    return side(upper), side(lower)


def wing_section(airframe, bl):
    """The aerofoil at butt line `bl`, between the drawn sections."""
    table = airframe["wing"]["section"]
    row = lambda key: [g.polyline([(s["bl"], s[key][i]) for s in table["sections"]], bl) for i in range(len(table["x"]))]
    return tabulated_section(table["x"], row("upper"), row("lower"))


def wing_station(airframe, bl):
    """The wing section at butt line `bl`, right-hand wing."""
    wing = airframe["wing"]
    plan = wing["planform"]
    inc = math.radians(g.polyline(wing["section"]["incidence"], bl))
    lead, trail = line(plan["leading_edge"])(bl), line(plan["trailing_edge"])(bl)
    return {
        "le": (lead, bl, line(wing["dihedral"]["leading_edge_wl"])(bl)),
        "chord": (trail - lead) / math.cos(inc),
        "chord_dir": (math.cos(inc), 0.0, -math.sin(inc)),
        "up": (math.sin(inc), 0.0, math.cos(inc)),
        "section": wing_section(airframe, bl),
    }


def tip_station(airframe, row):
    """A section of the tip fairing: the last wing section, fitted between the drawn edges and heights."""
    (bl, lead, trail, high, low), joint = row, wing_station(airframe, airframe["wing"]["planform"]["tip_bl"])
    upper, lower = joint["section"]
    xs = airframe["wing"]["section"]["x"]
    most, least = max(upper(x / 100.0) for x in xs), min(lower(x / 100.0) for x in xs)
    chord = trail - lead
    squash = (high - low) / ((most - least) * chord)
    chord_dir, up = joint["chord_dir"], joint["up"]
    middle = low - least * squash * chord
    return {
        "le": (lead, bl, middle - 0.35 * chord * chord_dir[2]),
        "chord": chord, "chord_dir": chord_dir, "up": up,
        "section": (lambda x: squash * upper(x), lambda x: squash * lower(x)),
    }


def chord_point(station, x, lift=0.0):
    """The point at chord fraction `x` on a station's chord line, `lift` units above it."""
    return g.add(station["le"], g.add(g.scale(station["chord_dir"], x * station["chord"]), g.scale(station["up"], lift)))


def fraction_at_fs(station, fs):
    """The chord fraction at which a station's chord line reaches fuselage station `fs`."""
    return (fs - station["le"][0]) / (station["chord"] * station["chord_dir"][0])


def wing_parts(airframe, side):
    """Fixed wing, flap, spoiler and aileron of one side (`side` is +1 right, -1 left)."""
    wing, flap, spoiler, aileron = airframe["wing"], airframe["flap"], airframe["spoiler"], airframe["aileron"]
    plan = wing["planform"]
    name = "right" if side > 0 else "left"
    station = lambda bl, **kw: {**wing_station(airframe, bl), **kw}
    front, spoiler_front, spoiler_rear = line(aileron["front"]), line(spoiler["front"]), line(spoiler["rear"])
    aileron_x = lambda bl: fraction_at_fs(station(bl), front(bl))
    flap_span = g.subdivide([flap["inboard_bl"], flap["outboard_bl"]], 400.0)
    aileron_span = g.subdivide([aileron["inboard_bl"], aileron["outboard_bl"]], 350.0)
    spoiler_span = g.subdivide([spoiler["inboard_bl"], spoiler["outboard_bl"]], 300.0)

    tip_mesh = g.surface([station(plan["tip_bl"])] + [tip_station(airframe, row) for row in plan["tip"]], chordwise=14)
    nav = wing["nav_light"]
    light = g.revolve([(-40.0, 19.0), (0.0, 19.0), (0.6 * nav["protrusion"], 16.0), (0.9 * nav["protrusion"], 9.0), (nav["protrusion"], 0.0)],
                      (nav["fs"], plan["tip"][-1][0], nav["wl"]), RIGHT, 10)

    fixed = [
        piece("paint_base", g.surface([station(plan["root_bl"]), station(flap["inboard_bl"])], chordwise=16)),
        piece("paint_base", g.surface([station(bl) for bl in flap_span], x1=flap["nose_fraction"], chordwise=16)),
        piece("paint_base", g.surface([station(bl, x1=aileron_x(bl)) for bl in [flap["outboard_bl"]] + aileron_span], chordwise=16)),
        piece("paint_base", tip_mesh),
        piece("nav_green" if side > 0 else "nav_red", light),
    ]
    flap_pieces = [piece("paint_base", g.surface([station(bl) for bl in flap_span], x0=flap["nose_fraction"], chordwise=8))]

    # Flap hinge brackets: a fixed fairing under the wing down to the pivot,
    # and an arm from the pivot up into the flap.
    brackets = flap["brackets"]
    pivots = [(fs, bl, wl) for bl, fs, wl in flap["pivots"]]

    def fairing(points, bl, half):
        """A plate in the plane of a bracket with bevelled edges."""
        middle = g.scale(functools.reduce(g.add, points), 1.0 / len(points))
        ring = lambda y, inset: [(lambda q: (q[0], bl + y, q[2]))(g.lerp3(p, middle, inset)) for p in points]
        return g.loft([ring(-half, 0.12), ring(-0.6 * half, 0.0), ring(0.6 * half, 0.0), ring(half, 0.12)])

    for k, bl in enumerate(brackets["bl"]):
        st = station(bl)
        at = lambda key: (brackets[key][k][0], bl, brackets[key][k][1])
        inside = lambda fs: chord_point(st, fraction_at_fs(st, fs))
        nose = chord_point(st, flap["nose_fraction"] - 0.005)[0]
        joint = lambda fs, a, b: g.lerp3(at(a), at(b), (fs - at(a)[0]) / (at(b)[0] - at(a)[0]))
        # The fixed part ends under the flap's nose; the arm turns with the flap behind it.
        split = pivots[k][0] + 35.0
        fixed.append(piece("paint_base", fairing(
            [at("front"), inside(at("front")[0]), inside(nose - 60.0), (split, bl, pivots[k][2] + 60.0),
             joint(split, "foot", "rear_foot"), at("foot")], bl, brackets["thickness"] / 2)))
        flap_pieces.append(piece("paint_base", fairing(
            [(split - 60.0, bl, pivots[k][2] + 30.0), chord_point(st, flap["nose_fraction"] + 0.03), inside(at("rear")[0]), at("rear"),
             at("rear_foot"), (split - 40.0, bl, pivots[k][2] - 8.0)], bl, 0.42 * brackets["thickness"])))
    aileron_pieces = [piece("paint_base", g.surface([station(bl, x0=aileron_x(bl)) for bl in aileron_span], chordwise=8))]

    # The spoiler: a thin plate lying on the upper surface.
    def spoiler_station(bl):
        st = station(bl)
        upper, _ = st["section"]
        t = spoiler["thickness"] / st["chord"]
        return {**st, "section": (lambda x: upper(x) + t, upper),
                "x0": fraction_at_fs(st, spoiler_front(bl)), "x1": fraction_at_fs(st, spoiler_rear(bl))}

    spoiler_pieces = [piece("paint_base", g.surface([spoiler_station(bl) for bl in spoiler_span], chordwise=4))]

    # Hinge lines, inboard end to outboard end on the right-hand wing.
    def on_surface(st, x):
        upper, _ = st["section"]
        return chord_point(st, x, upper(x) * st["chord"])

    flap_line = pivots
    aileron_line = [chord_point(station(bl), plan["hinge_fraction"]) for bl in (aileron_span[0], aileron_span[-1])]
    spoiler_line = [on_surface(spoiler_station(bl), spoiler_station(bl)["x0"]) for bl in (spoiler_span[0], spoiler_span[-1])]

    def hinge(points, sense=1.0):
        """Pivot at mid span and the axis about which positive rotation lowers the trailing edge
        (raises it with `sense` -1), on either wing."""
        a, b = (points if side > 0 else [mirror_point(p) for p in reversed(points)])
        return g.lerp3(a, b, 0.5), g.scale(g.unit(g.sub(b, a)), sense)

    flip = (lambda pieces: pieces) if side > 0 else mirror_pieces
    flap_pivot, flap_axis = hinge(flap_line)
    aileron_pivot, aileron_axis = hinge(aileron_line)
    spoiler_pivot, spoiler_axis = hinge(spoiler_line, -1.0)
    root = station(plan["root_bl"])["le"]
    return [
        part("wing_" + name, (root[0], side * root[1], root[2]), flip(fixed)),
        part("flap_" + name, flap_pivot, flip(flap_pieces), parent="wing_" + name,
             articulation=articulation(airframe, "flap_" + name, flap_axis)),
        part("spoiler_" + name, spoiler_pivot, flip(spoiler_pieces), parent="wing_" + name,
             articulation=articulation(airframe, "spoiler_" + name, spoiler_axis)),
        part("aileron_" + name, aileron_pivot, flip(aileron_pieces), parent="wing_" + name,
             articulation=articulation(airframe, "aileron_" + name, aileron_axis)),
    ]


# --- horizontal tail -----------------------------------------------------

def tail_section(airframe):
    """The symmetrical section of the tailplane and the fin."""
    half = airframe["stabilizer"]["half_thickness"]
    return tabulated_section(airframe["wing"]["section"]["x"], half, [-z for z in half])


def tail_station(airframe, bl):
    """The horizontal tail section at butt line `bl`, stabilizer and elevator as one aerofoil."""
    stab, elev = airframe["stabilizer"], airframe["elevator"]
    te = line(elev["trailing_edge"])
    tip_start = stab["leading_edge"][-1][0]
    lead = line(stab["leading_edge"])(bl) if bl <= tip_start else g.polyline(stab["leading_edge"][-1:] + stab["tip"], bl)
    chord = te(bl) - lead
    split = elev["horn_front_fs"] if bl >= elev["horn_bl"] else stab["hinge_fs"]
    # Set at its incidence about the hinge line.
    inc = math.radians(stab["incidence"])
    return {
        "le": (lead, bl, stab["wl"] + (stab["hinge_fs"] - lead) * math.tan(inc)),
        "chord": chord / math.cos(inc),
        "chord_dir": (math.cos(inc), 0.0, -math.sin(inc)),
        "up": (math.sin(inc), 0.0, math.cos(inc)),
        "section": tail_section(airframe),
        "split": min(max((split - lead) / chord, 0.01), 0.97),
    }


def tail_parts(airframe):
    stab, elev, tab = airframe["stabilizer"], airframe["elevator"], airframe["elevator_tab"]
    station = lambda bl: tail_station(airframe, bl)
    tip_start = stab["leading_edge"][-1][0]
    inner_end = elev["horn_bl"] - 0.5   # just inboard of the horn, where the split is still the hinge
    stab_levels = g.subdivide([0.0, elev["root_bl"], tab["inboard_bl"], tab["outboard_bl"], inner_end], 400.0)
    horn_levels = [elev["horn_bl"], tip_start] + [bl for bl, _ in stab["tip"]]
    tab_x = lambda bl: (tab["front_fs"] - station(bl)["le"][0]) / station(bl)["chord"]

    def cut(bl, x0=None, x1=None):
        s = station(bl)
        return {**s, "x0": s["split"] if x0 is None else x0, "x1": 1.0 if x1 is None else x1}

    def joint_surface(levels, moving=False, end=None, chordwise=14):
        # The elevator has a rounded nose inside a recessed stabilizer lip,
        # not the exposed flat cut that surface() makes. See Pilatus's model
        # building plan, detail photographs, "TAIL & ANTENNA". Clearance is
        # estimated (mm); the published hinge and the outer horn stay put.
        rings = []
        for bl in levels:
            s = station(bl)
            chord, split = s["chord"], s["split"]
            upper, lower = s["section"]

            def point(x, z):
                return g.add(s["le"], g.add(g.scale(s["chord_dir"], x * chord),
                                           g.scale(s["up"], z)))

            if moving:
                xs = g.chord_fractions(split, 1.0 if end is None else end(bl), chordwise)
                # Ease the small radial clearance into the unchanged skin.
                def height(x):
                    return upper(x) * chord - 2.0 * max(0.0, 1.0 - (x - split) * chord / 25.0)
                top = [point(x, height(x)) for x in xs]
                bottom = [point(x, -height(x)) for x in reversed(xs)]
                radius = height(split)
                arc = [point(split + radius * math.cos(a) / chord, radius * math.sin(a))
                       for a in (math.radians(-90.0 - 180.0 * i / 16) for i in range(1, 16))]
                rings.append(top + bottom + arc)
            else:
                lip = split - 3.0 / chord
                xs = g.chord_fractions(0.0, lip, chordwise)
                top = [point(x, upper(x) * chord) for x in xs]
                bottom = [point(x, lower(x) * chord) for x in reversed(xs)]
                height = upper(lip) * chord
                radius = math.hypot(3.0, height)
                angle = math.atan2(height, -3.0)
                arc = [point(split + radius * math.cos(a) / chord, radius * math.sin(a))
                       for a in (g.lerp(angle, 2 * math.pi - angle, i / 16) for i in range(1, 16))]
                rings.append(top + arc + bottom[:-1])
        return g.loft(rings)

    stabilizer = [
        piece("paint_base", joint_surface(stab_levels)),
        # Outboard of the horn's inner edge the fixed part ends at the horn.
        piece("paint_base", g.surface([cut(bl, 0.0, station(bl)["split"]) for bl in [elev["horn_bl"], tip_start] + [bl for bl, lead in stab["tip"] if lead < elev["horn_front_fs"]]], chordwise=14)),
    ]
    horn = [piece("paint_base", g.surface([cut(bl) for bl in horn_levels], chordwise=8))]
    tab_half = [
        piece("paint_base", joint_surface((elev["root_bl"], tab["inboard_bl"]), moving=True, chordwise=6)),
        piece("paint_base", joint_surface((tab["inboard_bl"], tab["outboard_bl"]), moving=True, end=tab_x, chordwise=6)),
        piece("paint_base", joint_surface(g.subdivide([tab["outboard_bl"], inner_end], 400.0), moving=True, chordwise=6)),
    ] + horn
    tab_mesh = [piece("paint_base", g.surface([cut(bl, tab_x(bl)) for bl in (tab["inboard_bl"], tab["outboard_bl"])], chordwise=3))]
    tab_mid = (tab["inboard_bl"] + tab["outboard_bl"]) / 2
    tab_pivot = (tab["front_fs"], tab_mid,
                 stab["wl"] + (stab["hinge_fs"] - tab["front_fs"]) * math.tan(math.radians(stab["incidence"])))
    hinge = (stab["hinge_fs"], 0.0, stab["wl"])
    # Both elevator halves have a tab; the right one carries the trim.
    return [
        part("stabilizer", (station(0.0)["le"][0], 0.0, stab["wl"]), stabilizer + mirror_pieces(stabilizer)),
        part("elevator", hinge, tab_half + mirror_pieces(tab_half), parent="stabilizer",
             articulation=articulation(airframe, "elevator", RIGHT)),
        part("elevator_tab_left", mirror_point(tab_pivot), mirror_pieces(tab_mesh), parent="elevator",
             articulation=articulation(airframe, "elevator_tab_left", RIGHT)),
        part("elevator_tab_right_trim", tab_pivot, [], parent="elevator",
             articulation=articulation(airframe, "elevator_tab_right_trim", RIGHT)),
        part("elevator_tab_right_airbrake", tab_pivot, [], parent="elevator_tab_right_trim",
             articulation=articulation(airframe, "elevator_tab_right_airbrake", RIGHT)),
        part("elevator_tab_right", tab_pivot, tab_mesh, parent="elevator_tab_right_airbrake",
             articulation=articulation(airframe, "elevator_tab_right", RIGHT)),
    ]


# --- vertical tail -------------------------------------------------------

def fin_station(airframe, wl):
    """The vertical tail section at waterline `wl`, fin and rudder as one aerofoil."""
    fin, r = airframe["fin"], airframe["rudder"]
    straight = fin["leading_edge"]
    lead = line(straight)(wl) if wl <= straight[-1][0] else g.polyline(straight[-1:] + fin["top"], wl)
    trail = line([(w, fs) for fs, w in r["trailing_edge"]])(wl)
    hinge = line([(w, fs) for fs, w in r["hinge"]])(wl)
    chord = max(trail - lead, 30.0)
    return {
        "le": (trail - chord, 0.0, wl),
        "chord": chord,
        "chord_dir": AFT,
        "up": RIGHT,
        "section": tail_section(airframe),
        "hinge": min(max((hinge - (trail - chord)) / chord, 0.01), 0.97),
    }


def fin_parts(airframe):
    fin, r, tab = airframe["fin"], airframe["rudder"], airframe["rudder_tab"]
    station = lambda wl: fin_station(airframe, wl)
    top = fin["top"][-1][0]
    (foot_fs, foot_wl), (heel_fs, heel_wl) = r["foot"]
    horn_levels = [r["horn_wl"]] + [wl for wl, _ in fin["top"]]
    front = line([(wl, fs) for fs, wl in tab["front"]])
    tab_x = lambda s: (front(s["le"][2]) - s["le"][0]) / s["chord"]

    def cut(wl, x0=None, x1=None):
        """The section at `wl` from the hinge or `x0` to the trailing edge or `x1`; each may be a function of the section."""
        s = station(wl)
        value = lambda x, default: default if x is None else x(s) if callable(x) else x
        return {**s, "x0": value(x0, s["hinge"]), "x1": value(x1, 1.0)}

    def foot(below):
        """The rudder's section along its foot, `below` it, which slopes down towards the trailing edge."""
        s = cut((foot_wl + heel_wl) / 2)
        slope = g.unit((heel_fs - foot_fs, 0.0, heel_wl - foot_wl))
        start = g.sub((foot_fs, 0.0, foot_wl - below), g.scale(slope, s["hinge"] * s["chord"]))
        return {**s, "le": start, "chord_dir": slope}

    fin_levels = g.subdivide([fin["root_wl"], foot_wl, r["horn_wl"]], 300.0)
    hinge = lambda s: s["hinge"]
    fixed = [
        piece("paint_base", g.surface([cut(wl, 0.0, hinge) for wl in fin_levels], chordwise=14)),
        # The tail cone's fairing below the rudder.
        piece("paint_base", g.surface([cut(fin["root_wl"]), foot(8.0)], chordwise=6)),
    ]
    levels = lambda a, b: g.subdivide([a, b], 300.0)
    rudder = [
        piece("paint_base", g.surface([{**foot(0.0), "x1": tab_x(foot(0.0))}]
                                      + [cut(wl, None, tab_x) for wl in levels(foot_wl + 40.0, tab["top_wl"])], chordwise=6)),
        piece("paint_base", g.surface([cut(wl) for wl in levels(tab["top_wl"], r["horn_wl"])], chordwise=6)),
        # The mass balance horn: the whole top of the tail.
        piece("paint_accent", g.surface([cut(wl, 0.0) for wl in horn_levels], chordwise=12)),
    ]
    tab_mesh = [piece("paint_base", g.surface([cut(wl, tab_x) for wl in (tab["bottom_wl"], tab["top_wl"])], chordwise=3))]
    (h0, w0), (h1, w1) = r["hinge"]
    hinge_axis = g.unit((h0 - h1, 0.0, w0 - w1))   # downwards along the hinge: positive turns the trailing edge left
    hinge_at = lambda wl: (h0 + (h1 - h0) * (wl - w0) / (w1 - w0), 0.0, wl)
    tab_mid = (tab["bottom_wl"] + tab["top_wl"]) / 2
    return [
        part("fin", (station(fin["root_wl"])["le"][0], 0.0, fin["root_wl"]), fixed),
        part("rudder", hinge_at((foot_wl + top) / 2), rudder, parent="fin",
             articulation=articulation(airframe, "rudder", hinge_axis)),
        part("rudder_tab", (front(tab_mid), 0.0, tab_mid), tab_mesh, parent="rudder",
             articulation=articulation(airframe, "rudder_tab", DOWN)),
    ]


# --- propeller -----------------------------------------------------------

def thrust_axis(airframe):
    """Unit vector along the thrust line, pointing forward."""
    t = airframe["propeller"]["thrust_line"]
    return g.unit((-1.0, tan(t["right"]), -tan(t["down"])))


def propeller_part(airframe):
    prop, t, blade = airframe["propeller"], airframe["propeller"]["thrust_line"], airframe["propeller"]["blade"]
    axis = thrust_axis(airframe)
    hub = (t["hub_fs"], t["hub_bl"], t["hub_wl"])
    # Distance along the axis from the hub to the spinner's tip.
    ahead = (t["hub_fs"] - t["spinner_tip_fs"]) / -axis[0]
    base, radius = t["spinner"][-1]
    spinner = g.revolve([(ahead - base - 10.0, radius * 0.97)] + [(ahead - x, r) for x, r in reversed(t["spinner"])], hub, axis, 36)

    tip_radius = prop["diameter"] / 2
    outline = blade["outline"]
    edge = lambda i: g.smooth_curve([(row[0], row[i]) for row in outline])
    ahead_of_axis, behind_axis = edge(1), edge(2)
    # A constant pitch (advance per turn) that gives the drawn angle at its station.
    pitch = 2 * math.pi * blade["pitch_station"] * tan(blade["drawn_angle"])
    up = g.unit(g.cross(g.cross(axis, UP), axis))      # the first blade points up, square to the shaft

    def blade_station(r, radial):
        # The blade turns towards `motion`, its leading edge ahead of its trailing edge along the shaft.
        motion = g.cross(axis, radial)
        beta = math.atan2(pitch, 2 * math.pi * r)
        chord_dir = g.add(g.scale(motion, -math.cos(beta)), g.scale(axis, -math.sin(beta)))
        front, rear = ahead_of_axis(r), behind_axis(r)
        return {
            "le": g.sub(g.add(hub, g.scale(radial, r)), g.scale(chord_dir, front)),
            "chord": front + rear,
            "chord_dir": chord_dir,
            "up": g.add(g.scale(axis, math.cos(beta)), g.scale(motion, -math.sin(beta))),
            "section": g.naca4(0.03, 0.4, g.polyline([(0.2, 0.26), (0.35, 0.15), (0.6, 0.09), (1.0, 0.05)], r / tip_radius)),
        }

    marks = sorted({0.8 * radius, tip_radius} | {row[0] for row in outline if row[0] < tip_radius} | {r for band in blade["bands"] for r in band})
    chordwise = 8
    white = lambda r: any(a <= r <= b for a, b in blade["bands"])
    materials = [m for a, b in zip(marks, marks[1:]) for m in ["propeller_white" if white((a + b) / 2) else "propeller_black"] * (2 * chordwise + 1)]
    blades = []
    for k in range(prop["blades"]):
        radial = g.rotate(up, axis, 2 * math.pi * k / prop["blades"])
        mesh = g.surface([blade_station(r, radial) for r in marks], chordwise=chordwise)
        blades.append(with_faces(mesh, materials + ["propeller_black"] * 2))
    return part("propeller", hub, [piece("spinner", spinner)] + blades,
                articulation=articulation(airframe, "propeller", axis))


# --- landing gear --------------------------------------------------------

def ring(profile, base, axis, segments):
    """A closed `profile` of (distance along `axis`, radius) turned about it: a solid with a hole, so with no caps."""
    turned, first = g.revolve(profile, base, axis, segments, cap_start=False, cap_end=False), (len(profile) - 1) * segments
    joint = [(first + k, k, (k + 1) % segments, first + (k + 1) % segments) for k in range(segments)]
    return {**turned, "faces": turned["faces"] + joint}


def wheel(centre, diameter, width, rim):
    """Tyre and wheel, turning about the butt line through `centre`; `rim` is the edge of the tyre as a fraction of the diameter."""
    r, w = diameter / 2, width / 2
    edge = r * rim
    tyre = ring(
        [(-w * 0.80, edge), (-w * 0.94, g.lerp(edge, r, 0.2)), (-w, g.lerp(edge, r, 0.5)), (-w * 0.92, g.lerp(edge, r, 0.78)),
         (-w * 0.72, r * 0.975), (-w * 0.4, r * 0.995), (0.0, r), (w * 0.4, r * 0.995), (w * 0.72, r * 0.975),
         (w * 0.92, g.lerp(edge, r, 0.78)), (w, g.lerp(edge, r, 0.5)), (w * 0.94, g.lerp(edge, r, 0.2)), (w * 0.80, edge)],
        centre, RIGHT, 40,
    )
    # A dished wheel with a flange at the tyre and a hub in the middle.
    side = [(0.72, 0.0), (0.72, 0.2), (0.45, 0.24), (0.32, 0.5), (0.45, 0.84), (0.84, 0.9), (0.86, 1.03)]
    hub = g.revolve([(-a * w, b * edge) for a, b in side] + [(a * w, b * edge) for a, b in reversed(side)], centre, RIGHT, 28)
    return [piece("rubber", tyre), piece("gear_white", hub)]


def rod(a, b, radius, end_radius=None, segments=12):
    """A round bar from `a` to `b`, tapered if `end_radius` differs."""
    return g.revolve([(0.0, radius), (g.norm(g.sub(b, a)), radius if end_radius is None else end_radius)], a, g.sub(b, a), segments)


def pin(centre, half, radius, segments=12):
    """A round pin along the butt line through `centre`."""
    y = (0.0, half, 0.0)
    return rod(g.sub(centre, y), g.add(centre, y), radius, segments=segments)


def bar(path, widths, thicknesses):
    """A bar with bevelled edges along `path`, a width in the side view and a thickness along the butt line at each point."""
    rings = []
    for i, (p, w, t) in enumerate(zip(path, widths, thicknesses)):
        along = g.sub(path[min(i + 1, len(path) - 1)], path[max(i - 1, 0)])
        across = g.unit(g.cross(along, RIGHT))
        out = g.unit(g.cross(across, along))
        rings.append([g.add(p, g.add(g.scale(across, a * w / 2), g.scale(out, b * t / 2)))
                      for a, b in ((-1, -0.6), (-0.6, -1), (0.6, -1), (1, -0.6), (1, 0.6), (0.6, 1), (-0.6, 1), (-1, 0.6))])
    return g.loft(rings)


def nose_gear(airframe):
    """The nose leg: a barrel folding aft about the trunnion with its braces and lamps, the
    fork sliding in it, the torque links ahead of both, and the wheel."""
    gear, tires, legs, lamp = (airframe["gear"][k] if k else airframe["gear"] for k in ("", "tires", "legs", "lamps"))
    white = lambda meshes: [piece("gear_white", m) for m in meshes]
    trunnion, axle = tuple(gear["nose_trunnion"]), tuple(gear["nose_axle"])
    along = g.unit(g.sub(axle, trunnion))
    barrel = legs["nose_barrel"]
    top, foot, radius = tuple(barrel["top"]), tuple(barrel["foot"]), barrel["radius"]
    at = lambda wl: g.lerp3(top, foot, (wl - top[2]) / (foot[2] - top[2]))
    collar = lambda a, b, r: rod(at(a), at(b), r, segments=16)
    sides = lambda f: [f(-1.0), f(1.0)]
    reach = legs["nose_trunnion_bl"]
    brace = [tuple(p) for p in legs["nose_brace"]]
    upper = [
        rod(top, foot, radius, segments=16), collar(-535.0, -580.0, radius + 6.0), collar(-625.0, -650.0, radius + 7.0), collar(-205.0, -260.0, radius + 6.0),
        pin(trunnion, reach + 25.0, 17.0),
        rod(brace[0], brace[1], 13.0, 15.0), rod(brace[1], brace[2], 24.0, 20.0), pin(brace[1], 34.0, 17.0), pin(brace[0], 30.0, 16.0),
        bar([at(brace[0][2] - 10.0), brace[0]], [70.0, 40.0], [44.0, 36.0]),
    ] + sides(lambda s: rod((trunnion[0], s * reach, trunnion[2]), g.add(at(-440.0), (0.0, s * 0.9 * radius, 0.0)), 17.0, 13.0))
    # The lamps hang from a plate ahead of the barrel.
    r, half = lamp["radius"], lamp["bl"]
    plate_wl = lamp["wl"] + r + 26.0
    lamps = white([
        bar([(lamp["fs"] - 12.0, 0.0, plate_wl), (at(plate_wl)[0], 0.0, plate_wl)], [11.0, 11.0], [200.0, 110.0]),
    ] + sides(lambda s: g.revolve([(-46.0, 0.45 * r), (-26.0, 0.9 * r), (0.0, r), (8.0, r)], (lamp["fs"] + 8.0, s * half, lamp["wl"]), FORWARD, 20))
      + sides(lambda s: rod((lamp["fs"] + 34.0, s * half, lamp["wl"]), at(lamp["wl"]), 13.0)))
    lamps += [piece("light_clear", m) for m in sides(
        lambda s: g.revolve([(0.0, 0.9 * r), (4.0, 0.86 * r), (9.0, 0.5 * r), (10.0, 0.0)], (lamp["fs"] + 2.0, s * half, lamp["wl"]), FORWARD, 20))]

    # The fork, as it stands: the tube, the crown, an arm each side and the mudguard behind the wheel.
    crown = g.add(axle, g.scale(along, (legs["nose_crown_wl"] - axle[2]) / along[2]))
    fork_bl, wheel_r = legs["nose_fork_bl"], tires["nose_diameter"] / 2
    arm = lambda s: bar(
        [g.add(crown, (0.0, s * 34.0, -20.0)), g.add(crown, (0.0, s * 0.72 * fork_bl, -62.0)), (g.lerp(crown[0], axle[0], 0.45), s * fork_bl, crown[2] - 122.0),
         (axle[0], s * fork_bl, axle[2] - 24.0)], [84.0, 66.0, 50.0, 42.0], [34.0, 30.0, 27.0, 25.0])
    guard = [[(axle[0] + q * math.cos(a), y, axle[2] + q * math.sin(a)) for q, y in
              ((wheel_r + 13.0, -44.0), (wheel_r + 20.0, 0.0), (wheel_r + 13.0, 44.0), (wheel_r + 9.0, 44.0), (wheel_r + 16.0, 0.0), (wheel_r + 9.0, -44.0))]
             for a in (math.radians(g.lerp(82.0, 8.0, k / 10)) for k in range(11))]
    fork = white([
        bar([g.add(crown, (0.0, 0.0, 26.0)), g.add(crown, (0.0, 0.0, -44.0))], [86.0, 96.0], [94.0, 86.0]),
        g.loft(guard), pin(axle, fork_bl + 27.0, 17.0),
    ] + sides(arm) + sides(lambda s: pin((axle[0], s * fork_bl, axle[2]), 15.0, 30.0))) + [
        piece("gear_chrome", rod(at(-400.0), crown, legs["nose_tube_radius"], segments=16))]

    # The torque links: each a fork that narrows to the knee, and lugs that carry them.
    links = {k: tuple(p) for k, p in legs["torque_links"].items()}

    def link(root, knee):
        return white(sides(lambda s: bar([g.add(root, (0.0, s * 34.0, 0.0)), g.add(knee, (0.0, s * 9.0, 0.0))], [30.0, 20.0], [13.0, 13.0]))
                     + [pin(root, 44.0, 10.0), pin(knee, 22.0, 9.0)])

    upper.append(bar([at(links["upper"][2]), links["upper"]], [52.0, 30.0], [54.0, 50.0]))
    fork += white([bar([g.lerp3(crown, axle, 0.02), links["lower"]], [60.0, 32.0], [54.0, 50.0])])
    record = lambda name, axis: articulation(airframe, name, axis)
    return [
        part("nose_gear", trunnion, white(upper) + lamps, articulation=record("nose_gear", LEFT)),
        part("nose_strut", crown, fork, parent="nose_gear", articulation=record("nose_strut", g.scale(along, -1.0))),
        part("nose_link_upper", links["upper"], link(links["upper"], links["knee"]), parent="nose_gear", articulation=record("nose_link_upper", RIGHT)),
        part("nose_link_lower", links["lower"], link(links["lower"], links["knee"]), parent="nose_strut", articulation=record("nose_link_lower", LEFT)),
        part("nose_wheel", axle, wheel(axle, tires["nose_diameter"], tires["nose_width"], tires["nose_rim"]),
             parent="nose_strut", articulation=record("nose_wheel", LEFT)),
    ]


def main_gear(airframe, side):
    """One main leg, folding inwards about a fore-and-aft trunnion: the post and its beam, the
    trailing arm with the wheel, the shock absorber between them, the side brace and the leg's door."""
    gear, tires, legs, doors = (airframe["gear"][k] if k else airframe["gear"] for k in ("", "tires", "legs", "doors"))
    plan = airframe["wing"]["planform"]
    name = "right" if side > 0 else "left"
    flip = (lambda p: p) if side > 0 else mirror_point
    white = lambda meshes: [piece("gear_white", m) for m in meshes]
    placed = lambda pieces: pieces if side > 0 else mirror_pieces(pieces)
    trunnion, axle, pivot = (tuple(gear[k]) for k in ("main_trunnion", "main_axle", "main_arm_pivot"))
    post, damper, brace = legs["main_post"], legs["main_damper"], legs["side_brace"]
    top, foot = tuple(post["top"]), tuple(post["foot"])
    d_top, d_foot, d_r = tuple(damper["top"]), tuple(damper["foot"]), damper["radius"]
    f0, f1 = legs["main_beam"]
    on_beam = lambda fs: (fs, trunnion[1], trunnion[2])

    # The leg's door: a plate whose outer face lies on the wing's lower
    # skin with the gear up. The leg swings inboard about the beam.
    thick, up_angle = doors["leg_door_thickness"], math.radians(gear["retraction"]["main_angle"])

    @functools.lru_cache(maxsize=None)
    def door_bl(fs, wl):
        """The BL of the door's outer face at a station and a height with the gear down."""
        bl = trunnion[1] + 60.0
        for _ in range(12):
            _, shut_bl, shut_wl = g.rotate_about((fs, bl, wl), trunnion, FORWARD, up_angle)
            st = wing_station(airframe, max(shut_bl, plan["root_bl"]))
            x = fraction_at_fs(st, fs)
            bl += shut_wl - chord_point(st, x, st["section"][1](x) * st["chord"])[2] + 2.0
        return bl

    outline = doors["leg_door"]
    middle = (sum(p[0] for p in outline) / len(outline), sum(p[1] for p in outline) / len(outline))
    shrunk = lambda k: [(g.lerp(fs, middle[0], k), g.lerp(wl, middle[1], k)) for fs, wl in outline]
    plate = lambda points, out: [(fs, door_bl(fs, wl) + out - thick, wl) for fs, wl in points]
    leaf = g.loft([plate(outline, thick), plate(outline, 0.6 * thick), plate(shrunk(0.10), 0.0)])
    leaf_paint = ["paint_base"] * len(outline) + ["gear_white"] * len(outline) + ["paint_base", "gear_white"]

    fixed = white([
        rod(on_beam(f0), on_beam(f1), 32.0, segments=12),
        bar([top, g.lerp3(top, foot, 0.5), foot], [92.0, 70.0, 74.0], [70.0, 62.0, 66.0]),
        rod(*(tuple(p) for p in legs["main_brace"]), 17.0),
        bar([foot, pivot], [80.0, 74.0], [70.0, 128.0]), pin(pivot, 66.0, 40.0, 16),
        rod((d_top[0], trunnion[1], d_top[2]), d_top, 26.0),
    ] + [rod(stud, (stud[0], door_bl(stud[0], stud[2]) - 0.7 * thick, stud[2]), 14.0) for stud in (g.lerp3(top, foot, 0.35), g.lerp3(top, foot, 0.88))])
    fixed += [with_faces(leaf, leaf_paint)]
    # The arm runs from the pivot down ahead of the tyre and bends inboard to the hub.
    hub_bl = axle[1] - tires["main_width"] / 2 - 27.0
    at = lambda f, bl, rise=0.0: (g.lerp(pivot[0], axle[0], f), bl, g.lerp(pivot[2], axle[2], f) + rise)
    arm = white([
        bar([at(0.0, pivot[1] - 10.0), at(0.10, pivot[1] - 28.0), at(0.32, hub_bl + 12.0), at(0.65, hub_bl), at(1.0, hub_bl)],
            [86.0, 92.0, 88.0, 74.0, 84.0], [92.0, 80.0, 54.0, 40.0, 40.0]),
        rod((axle[0], hub_bl - 21.0, axle[2]), (axle[0], axle[1] + 0.2 * tires["main_width"], axle[2]), 27.0),
        rod((axle[0], hub_bl + 10.0, axle[2]), (axle[0], axle[1] - 0.25 * tires["main_width"], axle[2]), 104.0, segments=24),
        bar([at(0.86, hub_bl), d_foot], [64.0, 50.0], [40.0, 40.0]),
        pin(d_foot, 32.0, 20.0),
    ])
    reach = g.lerp3(d_top, d_foot, 0.55)
    record = lambda what, axis: articulation(airframe, what + "_" + name, axis)
    fold = FORWARD if side > 0 else AFT
    root, leg = tuple(brace["root"]), tuple(brace["leg"])
    knee = g.lerp3(root, leg, 0.66)
    return [
        part("main_gear_" + name, flip(trunnion), placed(fixed), articulation=record("main_gear", fold)),
        part("main_damper_" + name, flip(d_top), placed(white([rod(d_top, reach, d_r, segments=16), rod(g.lerp3(d_top, reach, 0.9), reach, d_r + 5.0, segments=16)])),
             parent="main_gear_" + name, articulation=record("main_damper", LEFT)),
        part("main_strut_" + name, flip(pivot), placed(arm), parent="main_gear_" + name, articulation=record("main_strut", LEFT)),
        part("main_rod_" + name, flip(d_foot), placed([piece("gear_chrome", rod(g.lerp3(d_top, d_foot, 0.3), d_foot, 0.62 * d_r, segments=16))]),
             parent="main_strut_" + name, articulation=record("main_rod", RIGHT)),
        part("main_wheel_" + name, flip(axle), placed(wheel(axle, tires["main_diameter"], tires["main_width"], tires["main_rim"])),
             parent="main_strut_" + name, articulation=record("main_wheel", LEFT)),
        part("main_brace_" + name, flip(root), placed(white([rod(root, knee, 15.0, 13.0), rod(knee, leg, 20.0, 17.0)])),
             articulation=record("main_brace", AFT if side > 0 else FORWARD)),
    ]


def gear_doors(airframe):
    """The nose bay's doors and the main wells' doors."""
    doors = airframe["gear"]["doors"]
    skin = fuselage_surface(airframe)

    # Nose bay doors, hinged along the bay's edges, hanging open.
    f0, f1 = doors["nose_bay_fs"]
    hw = doors["nose_bay_half_width"]
    belly = min(skin(f0)["bottom"], skin(f1)["bottom"])
    open_angle = math.radians(doors["nose_door_open"])

    def door(side):
        name = "right" if side > 0 else "left"
        hinge = ((f0 + f1) / 2, side * hw, belly)
        # Closed, the door spans from its hinge to the centreline; open, it hangs down.
        panel = box(((f0 + f1) / 2, side * hw / 2, belly - 6.0), ((f1 - f0) / 2, hw / 2, 6.0))
        axis = AFT if side < 0 else FORWARD
        panel = g.transformed(panel, lambda v: g.rotate_about(v, hinge, axis, -open_angle))
        return part("nose_door_" + name, hinge, [piece("paint_base", panel)],
                    articulation=articulation(airframe, "nose_door_" + name, axis))

    # Main wheel well doors: plates on the wing's lower surface over each
    # well, hinged along their inboard edge, shut at rest.
    def well_door(side):
        name = "right" if side > 0 else "left"
        (f0, f1), (b0, b1) = doors["main_well_fs"], doors["main_well_bl"]

        def under(fs, bl, below):
            st = wing_station(airframe, bl)
            x = fraction_at_fs(st, fs)
            _, lower = st["section"]
            return g.add(chord_point(st, x, lower(x) * st["chord"]), (0.0, 0.0, -below))

        across = [g.lerp(b0, b1, k / 6) for k in range(7)]
        rings = [[under(fs, bl, 3.0) for bl in across] + [under(fs, bl, 15.0) for bl in reversed(across)]
                 for fs in g.subdivide([f0, f1], 100.0)]
        plate = g.loft(rings)
        hinge = under((f0 + f1) / 2, b0, 9.0)
        pieces = [piece("paint_base", plate)]
        return part("main_door_" + name, hinge if side > 0 else mirror_point(hinge),
                    pieces if side > 0 else mirror_pieces(pieces),
                    articulation=articulation(airframe, "main_door_" + name, FORWARD if side > 0 else AFT))

    return [door(-1), door(1), well_door(1), well_door(-1)]


def box(centre, half):
    """An axis-aligned box."""
    (x, y, z), (a, b, c) = centre, half
    corners = [(x + i * a, y + j * b, z + k * c) for i in (-1, 1) for j in (-1, 1) for k in (-1, 1)]
    faces = [(0, 1, 3, 2), (4, 6, 7, 5), (0, 4, 5, 1), (2, 3, 7, 6), (0, 2, 6, 4), (1, 5, 7, 3)]
    return {"vertices": corners, "faces": faces}


def airbrake_part(airframe):
    """A panel that lies against the belly: the lower of the fuselage and the wing below it."""
    ab, skin = airframe["airbrake"], fuselage_surface(airframe)
    f0, f1, half = ab["hinge_fs"], ab["hinge_fs"] + ab["length"], ab["half_width"]

    def belly(fs, y):
        body = skin(fs)
        phi = next(p for p in (-90.0 + 0.5 * k for k in range(181)) if body["point"](p)[1] >= abs(y))
        st = wing_station(airframe, abs(y))
        x = min(max(fraction_at_fs(st, fs), 0.0), 1.0)
        return min(body["point"](phi)[2], chord_point(st, x, st["section"][1](x) * st["chord"])[2])

    def panel(start, end, inner, outer, columns):
        across = [g.lerp(inner, outer, k / columns) for k in range(columns + 1)]
        return g.loft([[(fs, y, belly(fs, y) - below) for y, below in [(y, 0.0) for y in across] + [(y, ab["thickness"]) for y in reversed(across)]]
                       for fs in g.subdivide([start, end], 80.0)])

    arm_end, (b0, b1) = f0 + ab["arms"]["length"], ab["arms"]["bl"]
    meshes = [panel(arm_end, f1, -half, half, 8), panel(f0, arm_end, b0, b1, 2), panel(f0, arm_end, -b1, -b0, 2)]
    hinge = (f0, 0.0, belly(f0, 0.0) - ab["thickness"] / 2)
    return part("airbrake", hinge, [piece("paint_base", m) for m in meshes],
                articulation=articulation(airframe, "airbrake", RIGHT))


# --- the airplane --------------------------------------------------------

def metadata(airframe):
    """What a loader needs besides geometry, in SI and the model file's axes."""
    cg, gear, units, eye = airframe["cg"]["reference"], airframe["gear"], airframe["units"], airframe["cabin"]["pilot_eye"]
    metre = units["length_m"]
    pitch = math.radians(gear["attitude"]["pitch"])
    to_model = lambda fs, bl, wl: [bl * metre, wl * metre, fs * metre]
    return {
        "name": airframe["name"],
        "icao_type": airframe["icao_type"],
        "units": "metres, radians",
        "axes": "x right, y up, z aft (the nose points along -z)",
        "origin": "manufacturer's datum: 3000 mm ahead of the firewall on the centreline, at the fuselage reference plane",
        "reference_cg": to_model(cg["fs"], cg.get("bl", 0.0), cg["wl"]),
        "reference_weight_kg": cg["weight"] * units["weight_kg"],
        "ground_y": (gear["main_ground_wl"] - gear["main_axle"][0] * math.tan(pitch)) * metre,
        "ground_pitch": pitch,
        "pilot_eye": to_model(eye["fs"], eye["bl"], eye["wl"]),
        "controls": airframe["controls"],
        "sources": {key: "{} ({}), {}".format(s["title"], s.get("number", "-"), s.get("revision", "")) for key, s in airframe["sources"].items()},
        "lights": lights(airframe, to_model),
    }


def lights(airframe, to_model):
    """The airplane's own lights, where the model draws them: a position
    light and a strobe in each wingtip's light fairing, the white
    position light in the tail cone, and the landing and taxi lights on
    the nose leg. Model frame; the fixtures' photometry is the `lights`
    crate's. The strobes' rate and the landing lights' beams are rules:
    no figure for them was read."""
    nav = airframe["wing"]["nav_light"]
    end = (nav["fs"], airframe["wing"]["planform"]["tip"][-1][0] + nav["protrusion"], nav["wl"])
    profile = airframe["fuselage"]["profile"]
    forward = [0.0, 0.0, -1.0]

    def down(degrees):
        return [0.0, -math.sin(math.radians(degrees)), -math.cos(math.radians(degrees))]

    out = []
    for side, sign in (("left", -1.0), ("right", 1.0)):
        at = to_model(end[0], sign * end[1], end[2])
        out.append({"fixture": {"kind": "position", "side": side}, "position": at, "axis": forward, "switch": "exterior", "source": "the wingtip's light fairing, [wing.nav_light]"})
        out.append({"fixture": {"kind": "anticollision", "white": True, "rate": 50.0}, "position": at, "axis": forward, "switch": "exterior", "source": "in the wingtip's light fairing: rule"})
    out.append({"fixture": {"kind": "position", "side": "aft"}, "position": to_model(profile["tail_light_fs"], 0.0, profile["tail_light_wl"]),
                "axis": forward, "switch": "exterior", "source": "[fuselage.profile] tail_light_fs and tail_light_wl"})
    lamp = airframe["gear"]["lamps"]
    for name, side, degrees, peak, half in (("landing", -1.0, 3.0, 150000.0, 5.0), ("taxi", 1.0, 7.0, 40000.0, 12.0)):
        out.append({"fixture": {"kind": "beam", "peak": peak, "half": half}, "position": to_model(lamp["fs"], side * lamp["bl"], lamp["wl"]), "axis": down(degrees),
                    "switch": "landing", "source": "the {} light on the nose leg, [gear.lamps]: the beam is a rule".format(name)})
    return out


def build(airframe):
    """The whole airplane as a model description."""
    parts = (
        [part("fuselage", (airframe["datum"]["firewall_fs"], 0.0, 0.0), fuselage(airframe)),
         part("fairings", (airframe["datum"]["firewall_fs"], 0.0, 0.0), fairings(airframe)),
         *canopy_part(airframe),
         exhausts(airframe)]
        + wing_parts(airframe, 1)
        + wing_parts(airframe, -1)
        + tail_parts(airframe)
        + fin_parts(airframe)
        + [propeller_part(airframe), airbrake_part(airframe)]
        + nose_gear(airframe) + main_gear(airframe, 1) + main_gear(airframe, -1) + gear_doors(airframe)
    )
    return {
        "name": "pc21",
        "unit_scale": airframe["units"]["length_m"],
        "metadata": metadata(airframe),
        "materials": airframe["livery"]["materials"],
        "parts": parts,
    }
