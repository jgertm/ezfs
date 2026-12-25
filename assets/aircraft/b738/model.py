"""737-800 in metres aft, right and up from the tip of the nose and the ground.

The outlines are in airframe.toml, from Boeing's drawing for airport planning.
This file holds the shape between them: cross-sections, windows, engines and gear.
"""

import math

from ezfs_blender import geometry as g

AFT, FORWARD = (1, 0, 0), (-1, 0, 0)
RIGHT, LEFT = (0, 1, 0), (0, -1, 0)
UP, DOWN = (0, 0, 1), (0, 0, -1)
ORIGIN = (0, 0, 0)


def paint(color, mesh):
    return {"material": color, **mesh}


def lathe(color, at, axis, profile, segments=24):
    return paint(color, g.revolve(profile, at, axis, segments))


def rod(color, a, b, radius, segments=12):
    axis = g.sub(b, a)
    return lathe(color, a, axis, [(0, radius), (g.norm(axis), radius)], segments)


def turned(meshes, sign):
    """The meshes of the right side, or their mirror images."""
    return [mesh if sign == 1 else {**mesh, **g.mirrored(mesh)} for mesh in meshes]


def box(color, low, high):
    corners = [(low[0], high[0]), (low[1], high[1]), (low[2], high[2])]
    return paint(color, g.loft([[(x, y, z) for y, z in ((corners[1][0], corners[2][0]), (corners[1][1], corners[2][0]),
                                                       (corners[1][1], corners[2][1]), (corners[1][0], corners[2][1]))]
                                for x in corners[0]]))


# --- fuselage --------------------------------------------------------------

def columns(names, rows):
    """Smooth functions of the station, one for each column of a table."""
    return {name: g.smooth_curve([(row[0], row[i + 1]) for row in rows]) for i, name in enumerate(names)}


# The height of the greatest width: the upper lobe is a circle about it.
WIDEST = g.smooth_curve([(0, 2.97), (.5, 2.98), (1.5, 3.02), (3, 3.20), (5, 3.42), (8, 3.60), (26, 3.60), (30, 3.72), (34, 4.12), (38.02, 4.40)])


def body_curves(airframe):
    rows = [(x, top, bottom, width, WIDEST(x)) for x, top, bottom, width in airframe["fuselage"]["sections"]]
    return columns(("top", "bottom", "width", "middle"), rows)


UPPER, LOWER = 2.0, 2.15


def outline(body, x, angle):
    """Point (BL, WL) of a cross-section, -90 degrees at the keel to 90 at the crown."""
    return g.superellipse_point(body["width"](x), body["middle"](x), body["top"](x), body["bottom"](x), UPPER if angle >= 0 else LOWER, angle)


def half_width(body, x, z):
    middle = body["middle"](x)
    height, e = (body["top"](x) - middle, UPPER) if z >= middle else (middle - body["bottom"](x), LOWER)
    return body["width"](x) * max(0, 1 - min(1, abs(z - middle) / height) ** e) ** (1 / e)


def within(body, x, y, z):
    """Below one inside the skin, one on it."""
    middle = body["middle"](x)
    height, e = (body["top"](x) - middle, UPPER) if z >= middle else (middle - body["bottom"](x), LOWER)
    return (abs(y) / body["width"](x)) ** e + (abs(z - middle) / height) ** e


def skin(body, x, z, off=0.0):
    """Point of the right side of the skin, moved out by `off`."""
    p = (x, half_width(body, x, z), z)
    if not off:
        return p
    d = .002
    gradient = [within(body, *g.add(p, step)) - within(body, *g.sub(p, step)) for step in ((d, 0, 0), (0, d, 0), (0, 0, d))]
    x, y, z = g.add(p, g.scale(g.unit(gradient), off))
    return (x, max(y, 0), z)


# Where the paint of the belly ends.
BELLY = 2.42


def fuselage_skin(body, stations):
    lower, side, upper = 6, 4, 14

    def angles(x):
        top, middle, bottom = (body[k](x) for k in ("top", "middle", "bottom"))
        edge = g.theta_at_height(middle, top, bottom, LOWER, min(max(BELLY, bottom + .08 * (middle - bottom)), middle - .1 * (middle - bottom)))
        return ([-90 + (edge + 90) * i / lower for i in range(lower)] + [edge * (1 - i / side) for i in range(side)]
                + [90 * i / upper for i in range(upper + 1)])

    def ring(x):
        right = [(x, *outline(body, x, a)) for a in angles(x)]
        return right + [(x, -y, z) for x, y, z in reversed(right[1:-1])]
    rings = [ring(x) for x in stations]
    mesh, n = g.loft(rings), len(rings[0])
    band = lambda i: i if i < n // 2 else n - 1 - i
    colors = ["grey" if band(i) < lower else "white" for _ in stations[1:] for i in range(n)]
    return {**mesh, "face_materials": colors + ["exhaust"] * (len(mesh["faces"]) - len(colors))}


def patch(color, point, across, along):
    """An open piece of skin. The build turns it away from the origin."""
    rows = [[point(u, v) for v in along] for u in across]
    return paint(color, g.loft(rows, cap_start=False, cap_end=False, closed=False))


def fractions(n):
    return [i / n for i in range(n + 1)]


def windows(body):
    """The windows of the cabin, 20 inches apart."""
    # The corners of a window with rounded ends, in its half width and half height.
    shape = [(-.6, -1), (.6, -1), (1, -.7), (1, 0), (1, .7), (.6, 1), (-.6, 1), (-1, .7), (-1, 0), (-1, -.7)]
    for i in range(49):
        x = 6.35 + .508 * i
        # The duct of the air conditioning has no window.
        if i == 11:
            continue
        points = [skin(body, x + .115 * u, 3.87 + .165 * v, .008) for u, v in shape]
        yield paint("glass", dict(vertices=points, faces=[(0, 1, 2, 9), (9, 2, 3, 8), (8, 3, 4, 7), (7, 4, 5, 6)]))


def seam(body, corners, width=.018):
    """The line of a door around the corners (FS, WL)."""
    marks = [g.lerp3((a[0], 0, a[1]), (b[0], 0, b[1]), t) for a, b in zip(corners, corners[1:] + corners[:1]) for t in (.08, .22, .36, .5, .64, .78, .92)]
    path = [skin(body, x, z) for x, _, z in marks + marks[:1]]

    def section(i):
        along = g.unit(g.sub(path[(i + 1) % (len(path) - 1)], path[(i - 1) % (len(path) - 1)]))
        out = g.unit(g.sub(skin(body, path[i][0], path[i][2], 1), path[i]))
        side = g.unit(g.cross(along, out))
        return [g.add(g.scale(side, a * width / 2), g.scale(out, b)) for a, b in ((-1, -.01), (1, -.01), (1, .010), (-1, .010))]
    return paint("seam", g.tube(path, section))


def doors(body):
    rectangle = lambda x0, x1, z0, z1: [(x0, z0), (x1, z0), (x1, z1), (x0, z1)]
    for x0, x1 in ((4.55, 5.42), (31.62, 32.38)):
        for sign in (1, -1):
            yield from turned([seam(body, rectangle(x0, x1, 2.72, 4.56))], sign)
    for x in (16.15, 17.17):
        for sign in (1, -1):
            yield from turned([seam(body, rectangle(x, x + .51, 3.28, 4.26))], sign)
    for x0, x1 in ((8.6, 9.82), (25.4, 26.62)):
        yield seam(body, rectangle(x0, x1, 1.72, 2.58))


# The fairing between the wing and the fuselage. Its shape is estimated.
FAIRING = columns(("width", "bottom", "top"), [
    (12.2, .70, 1.62, 2.4), (12.9, 1.30, 1.50, 2.7), (13.9, 1.72, 1.45, 2.95), (15.0, 1.95, 1.43, 3.0), (18.0, 2.16, 1.43, 3.04),
    (21.0, 2.14, 1.43, 3.04), (22.5, 1.78, 1.44, 2.95), (24.0, 1.25, 1.51, 2.7), (25.2, .65, 1.62, 2.4)])


def fairing():
    def ring(x):
        width, bottom, top = (FAIRING[k](x) for k in ("width", "bottom", "top"))
        middle = min(2.15, (top + bottom) / 2)
        right = [(x, *g.superellipse_point(width, middle, top, bottom, 2.2 if a >= 0 else 2.7, a)) for a in (-90 + 15 * i for i in range(13))]
        return right + [(x, -y, z) for x, y, z in reversed(right[1:-1])]
    return paint("grey", g.loft([ring(x) for x in g.subdivide([12.2, 12.5, 12.9, 13.9, 15.0, 18.0, 21.0, 22.5, 24.0, 24.8, 25.2], .7)]))


# --- flight deck -------------------------------------------------------------

# The edges of the windows: the FS and the WL of their lower and upper ends, from the
# middle of the nose to the rear bulkhead. From the drawing of the view from the flight
# deck (acaps 4.4), about the published place of the pilot's eye.
EDGES = [(0.0, 0.0, 4.12, 4.61), (1.98, 2.24, 4.07, 4.52), (2.52, 2.66, 3.93, 4.45), (3.36, 3.14, 4.28, 4.50), (4.25, 4.25, 4.28, 4.50)]


class Glazing:
    """The skin about the windows, by `u` along the edges above and `v` from the lower to the upper end."""

    def __init__(self, body):
        self.body = body
        # Where the crown reaches the height of the front window's ends.
        self.nose = [self.crown(EDGES[0][k]) for k in (2, 3)]

    def crown(self, z):
        low, high = .5, 8.0
        for _ in range(50):
            middle = (low + high) / 2
            low, high = (middle, high) if self.body["top"](middle) < z else (low, middle)
        return high

    def edge(self, u):
        k = min(int(u), len(EDGES) - 2)
        a, b = EDGES[k], EDGES[k + 1]
        a = (*self.nose, *a[2:]) if k == 0 else a
        return [g.lerp(a[i], b[i], u - k) for i in range(4)]

    def point(self, u, v, off=0.0):
        """Ahead of the first post, `u` runs across the aircraft and not along it: the skin turns away from the middle fast."""
        x0, x1, z0, z1 = self.edge(max(u, 1.0))
        x, z = g.lerp(x0, x1, v), g.lerp(z0, z1, v)
        if u < 1:
            y = max(.002, half_width(self.body, x, z) * u)
            _, _, z0, z1 = self.edge(u)
            z = g.lerp(z0, z1, v)
            low, high = .5, x
            for _ in range(40):
                middle = (low + high) / 2
                low, high = (middle, high) if half_width(self.body, middle, z) < y else (low, middle)
            x = high
        z = min(z, self.body["top"](x) - 1e-4)
        return skin(self.body, x, z, off)


PANES = [(.03, .97), (1.03, 1.96), (2.04, 2.95)]


def glass(glazing):
    for a, b in PANES:
        for sign in (1, -1):
            yield from turned([patch("glass", lambda u, v: glazing.point(g.lerp(a, b, u), g.lerp(.03, .97, v), .010), fractions(8), fractions(5))], sign)


FLOOR = 3.05
# How far the lining goes over the edge of a window, so that no gap shows between them.
OVERLAP = .06


def lining(glazing):
    """The inside of the flight deck, with holes at the windows. Each piece is closed."""
    body = glazing.body

    def slab(color, point, across, along, depths=(-.030, -.055)):
        """A sheet between two depths below the skin."""
        n = len(along)
        rows = [[point(u, v, depths[0]) for v in along] + [point(u, v, depths[1]) for v in reversed(along)] for u in across]
        assert len(rows[0]) == 2 * n
        return paint(color, g.loft(rows))

    def below(u, v, off):
        x, _, z = glazing.point(u, 0)
        x = max(x, glazing.nose[0] + .07)
        return skin(body, x, min(g.lerp(FLOOR - .02, z + 1.5 * OVERLAP, v), body["top"](x) - .03), off)

    def above(u, v, off):
        x, _, z = glazing.point(u, 1)
        # At the middle, the edge is ahead of the lining and not below it.
        x = max(x, glazing.nose[1] + .02) - .06 * max(1 - u, 0)
        angle = g.theta_at_height(body["middle"](x), body["top"](x), body["bottom"](x), UPPER, min(z - OVERLAP, body["top"](x) - .012))
        angle = g.lerp(angle, 90, v)
        y, z = outline(body, x, angle)
        return (x, max(y, 0) * (1 + off / body["width"](x)), z + off * math.sin(math.radians(angle)))
    across = g.subdivide([0, .3, 1, 2, 3, 4], .12)
    ends = [g.lerp(-.04, 1.07, v) for v in fractions(7)]

    def post(u, v, off):
        """The upper end of a post goes behind the ceiling."""
        return glazing.point(u, v, off + .012 * min(max((v - .8) / .1, 0), 1))
    # The post in the middle is one piece.
    half = PANES[0][0] + .060
    yield slab("interior", lambda u, v, off: turned([dict(vertices=[post(abs(u), v, off)], faces=[])], 1 if u >= 0 else -1)[0]["vertices"][0],
               g.subdivide([-half, 0, half], .05), ends, (-.020, -.040))
    for sign in (1, -1):
        yield from turned([slab("interior", below, across, fractions(6)), slab("ceiling", above, across, fractions(7))], sign)
        for a, b in ((PANES[0][1], PANES[1][0]), (PANES[1][1], PANES[2][0]), (PANES[2][1], 4)):
            # The ends of a post are in the pieces above and below it.
            a, b = max(a - (.15 if b == 4 else .095), 0), min(b + .045, 4)
            yield from turned([slab("interior", post, g.subdivide([a, b], .15), ends, (-.032, -.052))], sign)

    # The floor, the bulkhead behind the seats, and the one ahead of the panel.
    front, rear = glazing.nose[0] + .06, 4.20

    def cross(x, z0, z1, color, gap=.02):
        heights = [g.lerp(z0, z1, i / 12) for i in range(13)]
        right = [(x, max(.01, half_width(body, x, z) - gap), z) for z in heights]
        ring = right + [(x, -y, z) for x, y, z in reversed(right)]
        return paint(color, g.loft([ring, [(x + .02, y, z) for x, y, z in ring]]))
    yield cross(rear, FLOOR, body["top"](rear) - .03, "interior")
    wide = lambda x: half_width(body, x, FLOOR) - .02
    yield paint("dark", g.loft([[(x, -wide(x), FLOOR - .02), (x, wide(x), FLOOR - .02), (x, wide(x), FLOOR), (x, -wide(x), FLOOR)]
                                for x in g.subdivide([front, rear + .02], .3)]))
    yield cross(front, FLOOR, body["top"](front) - .008, "dark", .008)


# The face of the instrument panel, and the edge of the shield above it.
PANEL, SHIELD = 1.755, (1.845, 4.08)


def flight_deck(glazing):
    body = glazing.body

    def shield(x, z0, z1):
        """A row across the flight deck, with its ends at the lining."""
        y0, y1 = (max(.02, half_width(body, x, z) - .06) for z in (z0, z1))
        return [(x, -y0, z0), (x, y0, z0), (x, y1, z1), (x, -y1, z1)]
    yield paint("dark", g.loft([shield(PANEL - .11, FLOOR + .74, FLOOR + .85), shield(PANEL - .07, FLOOR + .83, FLOOR + 1.01), shield(SHIELD[0] - .02, FLOOR + .96, SHIELD[1]), shield(SHIELD[0], FLOOR + .98, SHIELD[1] - .015)]))
    # The panel leans forward at its lower end.
    wide = half_width(body, PANEL - .06, FLOOR + .98) - .06
    yield paint("dark", g.loft([[(x, y, z) for x, z in ((PANEL, FLOOR + .98), (PANEL - .03, FLOOR + .22), (PANEL - .09, FLOOR + .22), (PANEL - .06, FLOOR + .98))] for y in (-wide, wide)]))
    # The pedestal between the seats, with the thrust levers.
    yield paint("dark", g.loft([[(PANEL + x, y, FLOOR + z) for y, z in ((-.24, 0), (.24, 0), (.24, top), (-.24, top))]
                                for x, top in ((-.05, .40), (.15, .52), (.48, .50), (1.08, .38))]))
    at = lambda x, y, z: (PANEL + x, y, FLOOR + z)
    for y in (-.045, .045):
        yield rod("steel", at(.31, y, .50), at(.25, y, .66), .012, 8)
        yield box("grey", at(.215, y - .035, .66), at(.27, y + .035, .70))
    # The speed brake lever and the flap lever.
    yield rod("steel", at(.29, -.17, .50), at(.21, -.17, .62), .010, 8)
    yield rod("steel", at(.35, .17, .50), at(.29, .17, .62), .010, 8)
    # The panel overhead.
    ceiling = lambda x: body["top"](x) - .16
    yield paint("dark", g.loft([[(x, y, z) for y, z in ((-.40, ceiling(x) - d), (.40, ceiling(x) - d), (.40, ceiling(x) + .01), (-.40, ceiling(x) + .01))]
                                for x, d in ((2.50, .015), (2.63, .07), (3.33, .07))]))
    for y in (-.51, .51):
        yield box("seat", at(.68, y - .24, .32), at(1.13, y + .24, .46))
        yield paint("seat", g.loft([[at(x + dx, y + dy, z) for dx, dy in ((0, -w), (0, w), (.10, w), (.10, -w))]
                                    for x, z, w in ((1.09, .40, .24), (1.19, .98, .23), (1.21, 1.04, .13), (1.23, 1.32, .12))]))
        yield box("dark", at(.73, y - .12, 0), at(1.05, y + .12, .33))


# --- lifting surfaces --------------------------------------------------------

# Thickness over chord along the span. Boeing's drawing does not give it: estimates.
THICKNESS = {"wing": [(0, .150), (5.5, .125), (17, .105)], "stabilizer": [(0, .11), (7.2, .09)], "fin": [(5, .11), (12.55, .09)]}


def planform(spec):
    """Section of a surface as a function of its span coordinate. The edges are straight between the stations."""
    vertical = spec["span_axis"] == "wl"
    i = 2 if vertical else 1
    rows = spec["stations"]
    lead, height, chord, twist = ([(r[i], r[k]) for r in rows] for k in (0, 2, 3, 4))

    def at(s, x0=0.0, x1=1.0):
        a = math.radians(g.polyline(twist, s))
        section = g.naca4(.012 if spec["name"] == "wing" else 0, .45, g.polyline(THICKNESS[spec["name"]], s))
        return dict(le=(g.polyline(lead, s), 0, s) if vertical else (g.polyline(lead, s), s, g.polyline(height, s)), chord=g.polyline(chord, s),
                    chord_dir=(math.cos(a), 0, -math.sin(a)), up=LEFT if vertical else (math.sin(a), 0, math.cos(a)), section=section, x0=x0, x1=x1)
    return at


def on_section(st, x, side, off=0.0):
    """Point on a section at a chord fraction. Side 0 is the upper skin and 1 the lower."""
    z = st["section"][side](x) * st["chord"] + (off if side == 0 else -off)
    return g.add(st["le"], g.add(g.scale(st["chord_dir"], x * st["chord"]), g.scale(st["up"], z)))


def inside(st, x):
    """The middle of a section at a chord fraction."""
    return g.scale(g.add(on_section(st, x, 0), on_section(st, x, 1)), .5)


def strip(at, color, lo, hi, x0, x1, chordwise=12):
    return paint(color, g.surface([at(s, x0(s), x1(s)) for s in g.subdivide([lo, hi], 1.3)], chordwise=chordwise))


def bull_nose(at, color, lo, hi, x, length):
    """The round nose that a part shows when the one ahead of it moves away."""
    def ring(s):
        st = at(s)
        top, bottom, middle = on_section(st, x(s), 0, -.002), on_section(st, x(s), 1, -.002), inside(st, x(s))
        half = g.scale(g.sub(top, bottom), .5)
        ahead = g.scale(st["chord_dir"], -length * st["chord"])
        return [g.add(middle, g.add(g.scale(half, math.cos(a)), g.scale(ahead, math.sin(a)))) for a in (math.pi * i / 8 for i in range(9))]
    return paint(color, g.loft([ring(s) for s in g.subdivide([lo, hi], 3)]))


def axis_of(ends, sense):
    direction = g.unit(g.sub(ends[1], ends[0]))
    return g.scale(direction, sense)


def wing(add, airframe, sign):
    spec = airframe["aero"]["surface"][0]
    at = planform(spec)
    side = "_right" if sign == 1 else "_left"
    reflect = lambda p: (p[0], sign * p[1], p[2])
    tip = spec["stations"][-1][1]
    controls = {c["part"].removesuffix("_right"): c for c in spec["controls"]}

    def moving(name, meshes, ends, sense):
        """`ends` are points of the axis on the right side, from the inner to the outer one."""
        axis = axis_of([reflect(p) for p in ends], sense * sign)
        add(name + side, turned(meshes, sign), reflect(ends[0]), axis)

    ahead = {name: airframe["slats"][name] for name in ("krueger", "slat")}
    cut = .15

    def hinge(name):
        c = controls[name]
        return lambda s: 1 - g.lerp(*c["chord_fraction"], (s - c["from"]) / (c["to"] - c["from"]))
    behind = {name: (controls[name]["from"], controls[name]["to"], hinge(name)) for name in ("flap_inner", "flap_outer", "aileron")}

    # What stays, between each pair of ends of the parts.
    root = 1.0
    marks = sorted({root, tip, *(s for ends in ahead.values() for s in ends), *(s for lo, hi, _ in behind.values() for s in (lo, hi))})
    fixed = []
    for lo, hi in zip(marks, marks[1:]):
        middle = (lo + hi) / 2
        x0 = (lambda s: cut) if any(a < middle < b for a, b in ahead.values()) else (lambda s: 0.0)
        x1 = next((h for a, b, h in behind.values() if a < middle < b), lambda s: 1.0)
        fixed.append(strip(at, "grey", lo, hi, x0, x1))
        if x0(middle):
            fixed.append(bull_nose(at, "metal", lo, hi, x0, .075))

    # The slats turn about an axis below and behind their nose, which takes them ahead and down.
    for name, (lo, hi) in ahead.items():
        gap = .02
        joints = g.subdivide([lo + gap, hi - gap], 3.0)
        panels = [strip(at, "metal", a + .008, b - .008, lambda s: 0.0, lambda s: cut - .002, 8) for a, b in zip(joints, joints[1:])]
        below = .14 if name == "slat" else .10
        ends = [g.add(inside(at(s), .22), g.scale(UP, -below * at(s)["chord"])) for s in (lo, hi)]
        moving(name, panels, ends, -1)

    # The flaps turn about an axis below them, which takes them aft as well.
    for name in ("flap_inner", "flap_outer"):
        lo, hi, h = behind[name]
        gap = .015
        meshes = [strip(at, "grey", lo + gap, hi - gap, lambda s: h(s) + .002, lambda s: 1.0), bull_nose(at, "metal", lo + gap, hi - gap, lambda s: h(s) + .002, .05)]
        for s in ((3.55,) if name == "flap_inner" else (6.75, 8.75)):
            front, rear = track_fairing(at(s), h(s))
            fixed.append(front)
            meshes.append(rear)
        ends = [g.add(inside(at(s), h(s) + .06), g.scale(UP, -.20 * at(s)["chord"])) for s in (lo, hi)]
        moving(name, meshes, ends, 1)

    lo, hi, h = behind["aileron"]
    moving("aileron", [strip(at, "grey", lo + .012, hi - .012, lambda s: h(s) + .004, lambda s: 1.0)], [inside(at(s), h(s)) for s in (lo, hi)], 1)

    # The spoilers lie on the skin ahead of the flaps.
    for name, panels in (("ground_spoiler", 1), ("flight_spoiler", 4)):
        c = controls[name]
        rear = behind["flap_inner" if name == "ground_spoiler" else "flap_outer"][2]
        front = lambda s, c=c, rear=rear: rear(s) - g.lerp(*c["chord_fraction"], (s - c["from"]) / (c["to"] - c["from"]))
        joints = [g.lerp(c["from"], c["to"], i / panels) for i in range(panels + 1)]
        meshes = []
        for a, b in zip(joints, joints[1:]):
            rows = []
            for s in g.subdivide([a + .012, b - .012], 1.3):
                xs = [g.lerp(front(s), rear(s) - .004, i / 3) for i in range(4)]
                rows.append([on_section(at(s), x, 0, .012) for x in xs] + [on_section(at(s), x, 0, .001) for x in reversed(xs)])
            meshes.append(paint("grey", g.loft(rows)))
        moving(name, meshes, [on_section(at(s), front(s), 0, .004) for s in (c["from"], c["to"])], -1)

    fixed += [winglet(airframe), light_glass(at, tip)]
    fixed += nacelle(airframe)
    fixed += pylon(at)
    add("wing" + side, turned(fixed, sign))
    engine(add, airframe, side, sign)


def light_glass(at, tip):
    a, b = (on_section(at(tip - d), .03, 0, -.02) for d in (.35, .05))
    return rod("light", a, b, .035, 8)


def track_fairing(st, h):
    """The two halves of a fairing of the flap's tracks. The rear one moves with the flap."""
    start, joint, end = .48, h, 1.0 + .42 / st["chord"]

    def ring(x, k):
        low = on_section(st, min(x, .97), 1)
        px = g.add(st["le"], g.scale(st["chord_dir"], x * st["chord"]))[0]
        return [g.add((px, low[1], low[2] - .09 * k), p) for p in g.ellipse(RIGHT, UP, .115 * k, .19 * k, 10)]
    size = g.smooth_curve([(start, .10), (start + .10, .72), (joint, 1.0), (g.lerp(joint, end, .5), .85), (end, .08)])
    front = [start + (joint - start) * t for t in (0, .1, .35, .7, 1)]
    rear = [joint + .004 + (end - joint - .004) * t for t in (0, .35, .7, .9, 1)]
    return [paint("grey", g.loft([ring(x, size(x)) for x in xs])) for xs in (front, rear)]


# From the tip of the wing to the tip of the winglet: LE (FS, BL, WL), chord, and the lean of the section, degrees.
WINGLET = [((23.49, 17.0, 4.20), 1.290, 0), ((23.62, 17.24, 4.26), 1.24, 25), ((23.77, 17.43, 4.42), 1.18, 50), ((23.95, 17.55, 4.68), 1.11, 68),
           ((24.45, 17.70, 5.40), .93, 77), ((25.00, 17.83, 6.30), .72, 79), ((25.23, 17.868, 6.60), .55, 79), ((25.36, 17.875, 6.63), .42, 79)]


def winglet(airframe):
    section = g.naca4(0, .4, .09)
    stations = [dict(le=le, chord=chord, chord_dir=AFT, up=(0, -math.sin(math.radians(a)), math.cos(math.radians(a))), section=section, x0=0, x1=1)
                for le, chord, a in WINGLET]
    return paint("tail", g.surface(stations, chordwise=10))


def tail(add, airframe):
    spec = airframe["aero"]["surface"][2]
    at = planform(spec)
    parts = {c["part"].removesuffix("_right"): c for c in spec["controls"]}
    elevator = parts["elevator"]
    tip = spec["stations"][-1][1]
    lo, hi = elevator["from"], elevator["to"]
    h = lambda s: 1 - g.lerp(*elevator["chord_fraction"], (s - lo) / (hi - lo))
    one, zero = lambda s: 1.0, lambda s: 0.0
    for sign, side in ((1, "_right"), (-1, "_left")):
        reflect = lambda p, sign=sign: (p[0], sign * p[1], p[2])
        # The pivot is estimated.
        pivot = inside(at(.3), .62)
        fixed = [strip(at, "grey", .12, lo, zero, one), strip(at, "grey", lo, hi, zero, h), strip(at, "grey", hi, tip, zero, one)]
        add("stabilizer" + side, turned(fixed, sign), reflect((pivot[0], 0, pivot[2])), RIGHT)
        ends = [reflect(inside(at(s), h(s))) for s in (lo, hi)]
        add("elevator" + side, turned([strip(at, "grey", lo + .015, hi - .012, lambda s: h(s) + .006, one)], sign), ends[0], axis_of(ends, sign), "stabilizer" + side)

    spec = airframe["aero"]["surface"][3]
    at = planform(spec)
    rudder = spec["controls"][0]
    lo, hi, tip = rudder["from"], rudder["to"], spec["stations"][-1][2]
    h = lambda s: 1 - g.lerp(*rudder["chord_fraction"], (s - lo) / (hi - lo))
    root = spec["stations"][0][2] + .2
    fixed = [strip(at, "tail", root, lo, zero, one), strip(at, "tail", lo, hi, zero, h), strip(at, "tail", hi, tip, zero, one)]
    # The dorsal fin. Side view: [FS, WL].
    edge = [(29.0, 5.40), (29.6, 5.56), (30.4, 5.78), (31.2, 6.05), (31.95, 6.36), (32.5, 6.66), (33.05, 7.10)]

    def nose(x, z):
        rear = on_section(at(max(z, 5.0)), .20, 0)
        right = [(g.lerp(x, rear[0], t), k * abs(rear[1]), z) for t, k in ((0, .05), (.10, .25), (.45, .65), (1, .98))]
        return right + [(px, -y, z) for px, y, z in reversed(right)]
    fixed.append(paint("tail", g.loft([nose(x, z) for x, z in edge])))
    add("fin", fixed)
    ends = [inside(at(s), h(s)) for s in (lo, hi)]
    add("rudder", [strip(at, "tail", lo + .015, hi - .012, lambda s: h(s) + .006, one)], ends[0], axis_of(ends, -1))


# --- engines -----------------------------------------------------------------

# The fan cowl: [FS, half width, top, bottom]. Boeing's drawing gives the outline and the
# clearances the lowest point. The cowl is flat below.
COWL = columns(("width", "top", "bottom"), [
    (13.36, .90, 2.50, .74), (13.40, .955, 2.55, .685), (13.55, 1.04, 2.61, .62), (13.9, 1.14, 2.65, .575), (14.5, 1.215, 2.665, .56),
    (15.2, 1.215, 2.65, .575), (15.9, 1.13, 2.58, .67), (16.55, 1.00, 2.47, .80)])
FAN_FACE, FAN_RADIUS, JOINT = 14.35, .775, 15.55


def cowl_ring(x, y0, inset=0.0, scale=1.0):
    width, top, bottom = (COWL[k](x) for k in ("width", "top", "bottom"))
    middle = 1.64
    points = []
    for i in range(28):
        a = math.tau * i / 28
        c, s = math.cos(a), math.sin(a)
        # Below the middle the corners are full.
        e = 1.0 if s >= 0 else .80
        point = (y0 + (width - inset) * math.copysign(abs(c) ** e, c), middle + ((top if s >= 0 else 2 * middle - bottom) - middle - inset) * math.copysign(abs(s) ** e, s))
        points.append((x, y0 + (point[0] - y0) * scale, middle + (point[1] - middle) * scale))
    return points


def circle_ring(x, y0, z0, r):
    return [(x, y0 + r * math.cos(a), z0 + r * math.sin(a)) for a in (math.tau * i / 28 for i in range(28))]


def nacelle(airframe):
    """What of an engine stays: the front of the cowl, the duct, and the core."""
    _, y, z = airframe["aero"]["jet"][0]["intake"]
    outer = [cowl_ring(x, y) for x in (13.40, 13.55, 13.9, 14.5, 15.2, JOINT)]
    yield paint("tail", g.loft(outer + [cowl_ring(JOINT, y, .05)], cap_start=False, cap_end=True))
    # The lip is bare metal, and goes on into the duct.
    at_x = lambda x, ring: [(x, b, c) for _, b, c in ring]
    lip = [cowl_ring(13.40, y), cowl_ring(13.36, y, .02), at_x(13.37, cowl_ring(13.37, y, .055)), at_x(13.45, cowl_ring(13.45, y, .115))]
    yield paint("metal", g.loft(lip + [at_x(13.47, cowl_ring(13.45, y, .02)), lip[0]], cap_start=False, cap_end=False))
    throat = at_x(13.45, cowl_ring(13.45, y, .114))
    duct = [throat] + [at_x(g.lerp(13.45, FAN_FACE + .35, t), [g.lerp3(a, b, min(1, t * 1.6)) for a, b in zip(throat, circle_ring(0, y, z, FAN_RADIUS))]) for t in (.25, .5, .75, 1)]
    # The duct is a closed body about the air in it: its outside faces the cowl, so it has a second skin.
    wall = duct + [[g.add(p, (0, .03 * (p[1] - y), .03 * (p[2] - z))) for p in ring] for ring in reversed(duct)]
    yield paint("duct", g.loft(wall + [duct[0]], cap_start=False, cap_end=False))
    yield lathe("dark", (FAN_FACE + .34, y, z), AFT, [(0, FAN_RADIUS), (.02, FAN_RADIUS)], 28)
    # The cascades, which the reverser's sleeve covers.
    yield paint("dark", g.loft([cowl_ring(x, y, .09) for x in (JOINT - .1, 15.9, 16.15)]))
    # The core, its nozzle and the plug.
    centre = (0, y, z + .06)
    yield lathe("metal", centre, AFT, [(16.0, .74), (16.5, .735), (17.0, .62), (17.62, .42), (17.62, .39), (17.4, .38), (17.4, 0)], 28)
    yield lathe("exhaust", centre, AFT, [(17.3, .27), (17.6, .25), (17.95, .10), (18.05, 0)], 20)


def pylon(at):
    """Between the engine and the wing. The heights come from the cowl and the section of the wing."""
    y = 4.83
    st = at(y)
    low = lambda x: g.polyline([(14.6, COWL["top"](14.6) - .12), (16.5, 2.1), (17.7, 2.0), (18.6, 2.25), (19.9, on_section(st, .62, 1)[2] + .03)], x)

    def high(x):
        lead = st["le"][0]
        if x < lead + .25:
            return g.polyline([(14.6, COWL["top"](14.6) - .02), (15.4, 2.70), (lead + .25, on_section(st, .05, 0)[2] + .02)], x)
        t = min(.75, (x - lead) / st["chord"])
        return g.lerp(on_section(st, t, 0)[2] + .012, inside(st, t)[2], g.smooth_step(.05, .3, t))
    rows = []
    for x, half in ((14.6, .02), (14.9, .09), (15.5, .15), (16.5, .19), (17.2, .20), (18.0, .19), (18.8, .13), (19.6, .05), (19.9, .015)):
        z0, z1 = low(x), high(x)
        rows.append([(x, y - half, z0), (x, y + half, z0), (x, y + half, g.lerp(z0, z1, .8)), (x, y + half * .5, z1), (x, y - half * .5, z1), (x, y - half, g.lerp(z0, z1, .8))])
    yield paint("grey", g.loft(rows))


def engine(add, airframe, side, sign):
    _, y, z = airframe["aero"]["jet"][0]["intake"]
    # The rear of the cowl slides aft and shows the cascades.
    outer = [cowl_ring(x, y) for x in (JOINT + .006, 15.9, 16.25, 16.55)]
    inner = [cowl_ring(x, y, inset) for x, inset in ((16.54, .03), (16.2, .07), (15.9, .075), (JOINT + .006, .07))]
    add("reverser" + side, turned([paint("tail", g.loft(outer + inner + [outer[0]], cap_start=False, cap_end=False))], sign), (16.0, sign * y, z), AFT, "wing" + side)

    at = lambda r, a, x: (FAN_FACE + x, y + r * math.cos(a), z + r * math.sin(a))
    blades, count = [], 24
    for k in range(count):
        rows = []
        # The blade twists from the hub to its end, and lies back at mid-span.
        for r, lean, width in ((.23, 25, .20), (.45, 42, .24), (.768, 62, .26)):
            a = math.tau * k / count
            c, s = math.cos(math.radians(lean)), math.sin(math.radians(lean))
            row = []
            for u, t in ((-.5, 0), (0, .006), (.5, 0), (0, -.006)):
                along, thick = u * width, t
                row.append(at(r, a + (along * s + thick * c) / r, along * c - thick * s))
            rows.append(row)
        blades.append(paint("fan", g.loft(rows)))
    spinner = lathe("dark", (FAN_FACE, y, z), AFT, [(-.42, 0), (-.36, .05), (-.20, .15), (.0, .235), (.14, .25)], 20)
    mark = lathe("white", (FAN_FACE - .235, y + .10, z + .05), (-.75, .60, .28), [(-.01, .035), (.012, .035)], 10)
    # The direction of rotation is the same on both sides: the mirror image is of the place alone.
    meshes = [*blades, spinner, mark]
    if sign == -1:
        meshes = [{**m, "vertices": [(a, b - 2 * y, c) for a, b, c in m["vertices"]]} for m in meshes]
    add("fan" + side, meshes, (FAN_FACE, sign * y, z), FORWARD, "wing" + side)


# --- landing gear --------------------------------------------------------------

def wheel_meshes(axle, radius, width, segments=24):
    """A tyre with a rounded shoulder and a dished hub. Width is half the tyre."""
    tire = [(-.80, .58), (-.97, .68), (-1, .80), (-.86, .92), (-.5, .99), (0, 1), (.5, .99), (.86, .92), (1, .80), (.97, .68), (.80, .58)]
    face = [(.98, 0), (.90, .20), (.62, .30), (.62, .46), (.86, .57), (.78, .60)]
    hub = [(-u, r) for u, r in face] + list(reversed(face))
    return [lathe(color, axle, RIGHT, [(u * width, v * radius) for u, v in profile], segments) for color, profile in (("rubber", tire), ("steel", hub))]


def main_gear(add, gear, side, sign):
    """The leg folds inboard. The wheels lie in the belly without a door."""
    axle = (gear["main_fs"], sign * gear["track"] / 2, gear["main_wheel"] / 2)
    pivot = (axle[0] - .06, axle[1], 2.075)
    y, half = axle[1], gear["main_spacing"] / 2
    leg = [rod("steel", (axle[0], y, .95), axle, .075), rod("white", pivot, (axle[0] - .02, y, .92), .115), rod("steel", (axle[0], y - half, axle[2]), (axle[0], y + half, axle[2]), .06),
           rod("white", (axle[0] - .55, y, 1.98), (axle[0] - .05, y, 1.25), .045)]
    # The torque links.
    leg += [rod("steel", (axle[0] + .09, y, 1.02), (axle[0] + .34, y, .80), .028, 8), rod("steel", (axle[0] + .34, y, .80), (axle[0] + .07, y, .60), .028, 8)]
    # The door on the outer side of the leg.
    out = y + sign * .16
    leg.append(paint("grey", g.loft([[(x, out + d, z) for x, z in ((axle[0] - .42, 1.98), (axle[0] + .42, 1.98), (axle[0] + .30, 1.02), (axle[0] - .30, 1.02))] for d in (0, sign * .02)])))
    add("main_gear_" + side, leg, pivot, FORWARD if sign == 1 else AFT)
    # The side brace turns up about its inner end, and does not go with the leg.
    inner = (axle[0], y - sign * .95, 2.0)
    add("main_brace_" + side, [rod("white", inner, (axle[0], y, 1.25), .05)], inner, AFT if sign == 1 else FORWARD)
    wheels = [m for d in (-half, half) for m in wheel_meshes((axle[0], y + d, axle[2]), gear["main_wheel"] / 2, gear["main_tyre"] / 2, 28)]
    add("main_wheel_" + side, wheels, axle, LEFT, "main_gear_" + side)


def wells(gear):
    """The dark openings of the main wheels in the belly."""
    pivot = (gear["main_fs"] - .06, gear["track"] / 2, 2.075)
    reach = pivot[2] - gear["main_wheel"] / 2
    for sign in (1, -1):
        yield lathe("dark", (gear["main_fs"], sign * (pivot[1] - reach), 1.422), UP, [(0, gear["main_wheel"] / 2 + .05), (.12, gear["main_wheel"] / 2 + .05)], 28)


def nose_gear(add, body, gear):
    axle = (gear["nose_fs"], 0, gear["nose_wheel"] / 2)
    pivot = (axle[0] + .02, 0, 1.78)
    half = gear["nose_spacing"] / 2
    upper = [rod("white", pivot, (axle[0] + .01, 0, .78), .075),
             rod("white", (pivot[0], -.22, pivot[2]), (pivot[0], .22, pivot[2]), .05)]
    add("nose_gear", upper, pivot, RIGHT)
    rear = (axle[0] + .62, 0, 1.75)
    add("nose_brace", [rod("white", rear, (axle[0] + .04, 0, 1.05), .035)], rear, RIGHT)
    lower = [rod("steel", (axle[0], 0, .85), axle, .048), rod("steel", (axle[0], -half, axle[2]), (axle[0], half, axle[2]), .035),
             rod("steel", (axle[0] + .06, 0, .74), (axle[0] + .22, 0, .60), .018, 8), rod("steel", (axle[0] + .22, 0, .60), (axle[0] + .04, 0, .45), .018, 8),
             lathe("light", (axle[0] - .15, 0, .98), FORWARD, [(-.03, .03), (0, .085), (.02, .085)], 16), rod("steel", (axle[0] - .13, 0, .98), (axle[0], 0, .98), .02, 8)]
    add("nose_strut", lower, (axle[0], 0, .98), DOWN, "nose_gear")
    wheels = [m for d in (-half, half) for m in wheel_meshes((axle[0], d, axle[2]), gear["nose_wheel"] / 2, gear["nose_tyre"] / 2)]
    add("nose_wheel", wheels, axle, LEFT, "nose_strut")
    # The doors turn about their outer edges, and close below the dark well.
    front, rear, wide = 2.45, 4.30, .34
    for sign, side in ((1, "right"), (-1, "left")):
        edge = lambda x: body["bottom"](x) + .035
        door = [[(x, sign * (wide + .012 - d), edge(x) + dz) for d, dz in ((0, 0), (.022, 0), (.022, -wide), (0, -wide))] for x in g.subdivide([front, rear], .5)]
        add("nose_door_" + side, [paint("grey", g.loft(door))], (front, sign * (wide + .012), edge(front)), g.unit((-1 if sign == 1 else 1, 0, 0)))


def nose_well(body):
    front, rear, wide = 2.47, 4.28, .31
    rows = [[(x, y, body["bottom"](x) + dz) for y, dz in ((-wide, .035), (0, -.004), (wide, .035), (wide, .12), (-wide, .12))] for x in g.subdivide([front, rear], .4)]
    return paint("dark", g.loft(rows))


# --- the complete aircraft -------------------------------------------------------

def lamps(airframe, body):
    """Where each light is: its kind, place, axis, switch and source."""
    estimated = "estimated; the drawing does not show the lights"
    ahead = [0, 0, -1]
    for side, sign in (("left", -1), ("right", 1)):
        tip = (23.62, sign * 17.0, 4.22)
        yield "position", dict(side=side), tip, ahead, "exterior", estimated
        yield "anticollision", dict(white=True, rate=50.0), tip, ahead, "exterior", estimated + "; 14 CFR 25.1401: 40 to 100 flashes a minute"
        # In the leading edge at the root, three degrees down.
        yield "beam", dict(peak=600000, half=6), (15.10, sign * 2.0, 2.18), [0, -.052336, -.99863], "landing", estimated
    end = airframe["fuselage"]["sections"][-1]
    yield "position", dict(side="aft"), (end[0], 0, (end[1] + end[2]) / 2), ahead, "exterior", estimated
    for x, z in ((14.5, body["top"](14.5)), (17.0, FAIRING["bottom"](17.0))):
        yield "anticollision", dict(white=False, rate=45.0), (x, 0, z), ahead, "exterior", estimated + "; 14 CFR 25.1401"


def build(airframe):
    spec = airframe["aero"]["surface"][0]["stations"]
    area = sum((b[1] - a[1]) * (a[3] + b[3]) for a, b in zip(spec, spec[1:]))
    if abs(area / airframe["overall"]["area"] - 1) > .02:
        raise ValueError(f"The wing's plan of {area:.2f} m² differs from the published area by over 2%")
    parts = []

    def add(name, meshes, pivot=ORIGIN, axis=None, parent=None):
        joint = {**airframe["parts"][name], "axis": axis} if axis else None
        parts.append(dict(name=name, meshes=list(meshes), pivot=pivot, articulation=joint, parent=parent))

    body = body_curves(airframe)
    glazing = Glazing(body)
    gear = airframe["gear"]
    marks = [0, .05, .12, .2, .35, .5, .75, 1.0, 1.25, 1.4, 1.5, 1.6, 1.7, 1.8, 1.9, 2.0, 2.1, 2.2, 2.3, 2.4, 2.5, 2.65, 2.8, 3, 3.25, 3.5, 4, 5, 6, 7, 8, 26, 27, 28, 29, 30, 31, 32, 33, 34, 35, 36, 36.6, 37, 37.5, 37.8, 38.02]
    add("fuselage", [fuselage_skin(body, g.subdivide(marks, 2.0)), fairing(), nose_well(body), *wells(gear), *glass(glazing), *lining(glazing), *flight_deck(glazing), *doors(body)]
        + [m for pane in windows(body) for sign in (1, -1) for m in turned([pane], sign)])
    for sign in (1, -1):
        wing(add, airframe, sign)
    tail(add, airframe)
    for side, sign in (("left", -1), ("right", 1)):
        main_gear(add, gear, side, sign)
    nose_gear(add, body, gear)
    cg, ground = airframe["cg"]["reference"], airframe["checks"]["ground"]
    lights = [dict(fixture=dict(kind=kind, **more), position=[at[1], at[2], at[0]], axis=axis, switch=switch, source=source)
              for kind, more, at, axis, switch, source in lamps(airframe, body)]
    metadata = dict(lights=lights, name=airframe["name"], icao_type=airframe["icao_type"], units="metres, radians",
                    axes="x right, y up, z aft", origin="tip of the nose, on the ground", reference_cg=[0, cg["wl"], cg["fs"]],
                    reference_weight_kg=cg["weight"], pilot_eye=airframe["panel"]["attitude"]["eye"],
                    ground_y=ground["wl"], ground_pitch=0.0, controls=airframe["controls"],
                    sources={k: v["title"] for k, v in airframe["sources"].items()})
    return dict(name="b738", unit_scale=1, metadata=metadata, materials=airframe["livery"]["materials"], parts=parts)
