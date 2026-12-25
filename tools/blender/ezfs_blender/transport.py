"""The parts that the models of transport aircraft share.

A point is (aft, right, up) in metres. A description's station zero is the
tip of the nose, and its waterline zero the ground at the main wheels.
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


def fractions(n):
    return [i / n for i in range(n + 1)]


# --- fuselage --------------------------------------------------------------

def columns(names, rows):
    """Smooth functions of the station, one for each column of a table."""
    return {name: g.smooth_curve([(row[0], row[i + 1]) for row in rows]) for i, name in enumerate(names)}


def body_curves(airframe, widest, upper=2.0, lower=2.0):
    """The fuselage as functions of the station. `widest` is the height of the
    greatest width; `upper` and `lower` are the exponents of the section above
    and below it. An exponent is a number, or points by the station."""
    rows = [(x, top, bottom, width, widest(x)) for x, top, bottom, width in airframe["fuselage"]["sections"]]
    exponent = lambda e: g.smooth_curve(e if isinstance(e, list) else [(0, e), (1, e)])
    return {**columns(("top", "bottom", "width", "middle"), rows), "upper": exponent(upper), "lower": exponent(lower)}


def outline(body, x, angle):
    """Point (BL, WL) of a cross-section, -90 degrees at the keel to 90 at the crown."""
    return g.superellipse_point(body["width"](x), body["middle"](x), body["top"](x), body["bottom"](x), body["upper" if angle >= 0 else "lower"](x), angle)


def lobe(body, x, z):
    """The height and the exponent of the part of a cross-section that `z` is in."""
    middle = body["middle"](x)
    return (body["top"](x) - middle, body["upper"](x)) if z >= middle else (middle - body["bottom"](x), body["lower"](x))


def half_width(body, x, z):
    height, e = lobe(body, x, z)
    return body["width"](x) * max(0, 1 - min(1, abs(z - body["middle"](x)) / height) ** e) ** (1 / e)


def within(body, x, y, z):
    """Below one inside the skin, one on it."""
    height, e = lobe(body, x, z)
    return (abs(y) / body["width"](x)) ** e + (abs(z - body["middle"](x)) / height) ** e


def skin(body, x, z, off=0.0):
    """Point of the right side of the skin, moved out by `off`."""
    p = (x, half_width(body, x, z), z)
    if not off:
        return p
    d = .002
    gradient = [within(body, *g.add(p, step)) - within(body, *g.sub(p, step)) for step in ((d, 0, 0), (0, d, 0), (0, 0, d))]
    x, y, z = g.add(p, g.scale(g.unit(gradient), off))
    return (x, max(y, 0), z)


def fuselage_skin(body, stations, belly):
    """The skin, white above the height `belly` and grey below it."""
    lower, side, upper = 6, 4, 14

    def angles(x):
        top, middle, bottom = (body[k](x) for k in ("top", "middle", "bottom"))
        edge = g.theta_at_height(middle, top, bottom, body["lower"](x), min(max(belly, bottom + .08 * (middle - bottom)), middle - .1 * (middle - bottom)))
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


def cabin_window(body, x, z, half):
    """A window with rounded ends, by its centre and its half width and half height."""
    shape = [(-.6, -1), (.6, -1), (1, -.7), (1, 0), (1, .7), (.6, 1), (-.6, 1), (-1, .7), (-1, 0), (-1, -.7)]
    points = [skin(body, x + half[0] * u, z + half[1] * v, .008) for u, v in shape]
    return paint("glass", dict(vertices=points, faces=[(0, 1, 2, 9), (9, 2, 3, 8), (8, 3, 4, 7), (7, 4, 5, 6)]))


def door_seam(body, x0, x1, z0, z1, width=.018):
    """The line of a door between two stations and two heights."""
    corners = [(x0, z0), (x1, z0), (x1, z1), (x0, z1)]
    marks = [g.lerp3((a[0], 0, a[1]), (b[0], 0, b[1]), t) for a, b in zip(corners, corners[1:] + corners[:1]) for t in (.08, .22, .36, .5, .64, .78, .92)]
    path = [skin(body, x, z) for x, _, z in marks + marks[:1]]

    def section(i):
        along = g.unit(g.sub(path[(i + 1) % (len(path) - 1)], path[(i - 1) % (len(path) - 1)]))
        out = g.unit(g.sub(skin(body, path[i][0], path[i][2], 1), path[i]))
        side = g.unit(g.cross(along, out))
        return [g.add(g.scale(side, a * width / 2), g.scale(out, b)) for a, b in ((-1, -.01), (1, -.01), (1, .010), (-1, .010))]
    return paint("seam", g.tube(path, section))


# The exponent of the superellipse of the fairing's lower half.
LOWER = 2.7


def belly_fairing(rows, middle, stations):
    """The fairing between the wing and the fuselage, from rows of station, half width, bottom and top."""
    curves = columns(("width", "bottom", "top"), rows)

    def ring(x):
        width, bottom, top = (curves[k](x) for k in ("width", "bottom", "top"))
        centre = min(middle, (top + bottom) / 2)
        right = [(x, *g.superellipse_point(width, centre, top, bottom, 2.2 if a >= 0 else LOWER, a)) for a in (-90 + 15 * i for i in range(13))]
        return right + [(x, -y, z) for x, y, z in reversed(right[1:-1])]
    return paint("grey", g.loft([ring(x) for x in g.subdivide(stations, .7)]))


# --- flight deck -------------------------------------------------------------

# How far the lining and the glass go over the edge of a window: metres up and
# down, and `u` along, which is about a metre. No gap thus shows between them.
LAP = .016
# The depth of the inner side of the lining below the skin, metres. A thin lining keeps a
# post as narrow from the pilot's eye as it is outside.
INNER = -.045
# The depths of its outer side: at the edge of a window, below the glass, and elsewhere,
# where the flat faces of the skin lie below the round shape.
RIM, OUTER = -.005, -.030


class Glazing:
    """The skin about the windows of the flight deck, by `u` along their edges
    and `v` from the lower to the upper end.

    An edge is the FS and the WL of its lower and upper ends. They go from
    the middle of the nose to the rear bulkhead; the first one's stations
    come from the outline. `panes` has the ends of each pane by `u`. A post
    fills the space between two panes.
    """

    def __init__(self, body, edges, panes):
        self.body, self.edges, self.panes = body, edges, panes
        # Where the crown reaches the height of the front window's ends.
        self.nose = [self.crown(edges[0][k]) for k in (2, 3)]
        # Where the last window ends, and the places of the lining's points, by `u`.
        self.rear = panes[-1][1] + LAP
        self.across = g.subdivide(sorted({0, .3, *range(1, len(edges)), self.rear, self.rear + .02}), .12)

    def crown(self, z):
        low, high = .5, 8.0
        for _ in range(50):
            middle = (low + high) / 2
            low, high = (middle, high) if self.body["top"](middle) < z else (low, middle)
        return high

    def edge(self, u):
        k = min(int(u), len(self.edges) - 2)
        a, b = self.edges[k], self.edges[k + 1]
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


def glass(glazing):
    for a, b in glazing.panes:
        for sign in (1, -1):
            yield from turned([patch("glass", lambda u, v: glazing.point(g.lerp(a - LAP, b + LAP, u), g.lerp(-.03, 1.03, v), .010), fractions(8), fractions(5))], sign)


def slab(color, point, across, along, rim):
    """A closed sheet of the lining below the skin. It meets the glass where `rim` of `u` and `v` holds."""
    rows = [[point(u, v, RIM if rim(u, v) else OUTER) for v in along] + [point(u, v, INNER) for v in reversed(along)] for u in across]
    return paint(color, g.loft(rows))


def cross_wall(body, x, z0, z1, color, gap):
    """A wall across the fuselage between two heights."""
    right = [(x, max(.01, half_width(body, x, z) - gap), z) for z in (g.lerp(z0, z1, i / 12) for i in range(13))]
    ring = right + [(x, -y, z) for x, y, z in reversed(right)]
    return paint(color, g.loft([ring, [(x + .02, y, z) for x, y, z in ring]]))


def lining(glazing, floor, rear, deck_end):
    """The inside of the flight deck below the sill, from the nose to the
    bulkhead at the station `rear`. Each piece is closed.

    Behind it, a deck inside the skin goes from the sill up to the crown at
    the station `deck_end`: the cockpit view shows the cabin without its roof.
    """
    body = glazing.body

    def below(u, v, off):
        x, _, z = glazing.point(u, 0)
        x = max(x, glazing.nose[0] + .02)
        return skin(body, x, min(g.lerp(floor - .02, z + LAP, v), body["top"](x) - .002), off)
    for sign in (1, -1):
        yield from turned([slab("interior", below, glazing.across, [*fractions(6)[:-1], .97, 1], lambda u, v: v == 1 and u <= glazing.rear)], sign)
    sill = glazing.edges[-1][2] + LAP
    yield cross_wall(body, rear, floor, sill, "interior", .035)
    # The floor, and the bulkhead ahead of the panel.
    front = glazing.nose[0] + .01
    wide = lambda x: half_width(body, x, floor) - .02
    yield paint("dark", g.loft([[(x, -wide(x), floor - .02), (x, wide(x), floor - .02), (x, wide(x), floor), (x, -wide(x), floor)]
                                for x in g.subdivide([front, rear + .02], .3)]))
    yield cross_wall(body, front, floor, body["top"](front) - .008, "interior", .008)

    # So far inside the skin, no sunlight gets to its edges past the shadow of the skin.
    inset = .40

    def lid(x):
        z = g.lerp(sill - .15, body["top"](deck_end) - inset, (x - rear) / (deck_end - rear))
        y = max(.02, half_width(body, x, z) - inset)
        return [(x, -y, z - .02), (x, y, z - .02), (x, y, z), (x, -y, z)]
    yield paint("interior", g.loft([lid(x) for x in g.subdivide([rear + .01, deck_end], .3)]))


def cabin_top(glazing, rear, panel):
    """What is above the sill, from the nose to the bulkhead: the ceiling, the
    posts, the upper part of the bulkhead, and the panel overhead."""
    body, last = glazing.body, len(glazing.edges) - 1

    def above(u, v, off):
        x, _, z = glazing.point(u, 1)
        # At the middle, the edge is ahead of the lining and not below it.
        x = max(x, glazing.nose[1] + .02) - .03 * max(1 - u, 0)
        angle = g.theta_at_height(body["middle"](x), body["top"](x), body["bottom"](x), body["upper"](x), min(z - LAP, body["top"](x) - .012))
        angle = g.lerp(angle, 90, v)
        # The ceiling is thin at the edge, below the glass.
        off = max(off, g.lerp(.3 * INNER, INNER, min(1, v / .07)))
        y, z = outline(body, x, angle)
        return (x, max(y, 0) * (1 + off / body["width"](x)), z + off * math.sin(math.radians(angle)))
    ends = [-.04, *fractions(6), 1.07]

    def post(u, v, off):
        """A post goes behind the ceiling, which is thin there."""
        return glazing.point(u, v, max(1.1 * off, INNER * g.polyline([(0, 1.1), (.1, 1), (.85, 1), (.97, .3), (1.07, .6)], v)))
    # The post in the middle is one piece.
    half = glazing.panes[0][0] + LAP
    yield slab("interior", lambda u, v, off: turned([dict(vertices=[post(abs(u), v, off)], faces=[])], 1 if u >= 0 else -1)[0]["vertices"][0],
               [-half, -half + 2 * LAP, 0, half - 2 * LAP, half], ends, lambda u, v: abs(u) == half and 0 <= v <= 1)
    starts = [a for a, _ in glazing.panes[1:]] + [last]
    for sign in (1, -1):
        yield from turned([slab("ceiling", above, glazing.across, [0, .05, *fractions(7)[1:]], lambda u, v: v == 0 and u <= glazing.rear)], sign)
        for (_, a), b in zip(glazing.panes, starts):
            # The ends of a post are in the pieces above and below it.
            sides = [a - LAP] if b == last else [a - LAP, b + LAP]
            yield from turned([slab("interior", post, [a - LAP, a + LAP, b - LAP, min(b + LAP, last)], ends, lambda u, v: u in sides and 0 <= v <= 1)], sign)
    yield cross_wall(body, rear, glazing.edges[-1][2] + LAP, body["top"](rear) - .04, "interior", .04)
    ceiling = lambda x: body["top"](x) - .16
    yield paint("dark", g.loft([[(x, y, z) for y, z in ((-.40, ceiling(x) - d), (.40, ceiling(x) - d), (.40, ceiling(x) + .01), (-.40, ceiling(x) + .01))]
                                for x, d in ((panel + .745, .015), (panel + .875, .07), (panel + 1.575, .07))]))


def flight_deck(glazing, floor, panel, seat):
    """The furniture about the station of the instrument panel, on the
    floor. `seat` is the buttock line of a seat's middle."""
    body = glazing.body

    def shield(x, z0, z1):
        """A row across the flight deck, with its ends at the lining."""
        y0, y1 = (max(.02, half_width(body, x, floor + z) - .06) for z in (z0, z1))
        return [(x, -y0, floor + z0), (x, y0, floor + z0), (x, y1, floor + z1), (x, -y1, floor + z1)]
    yield paint("dark", g.loft([shield(panel - .11, .74, .83), shield(panel - .07, .83, .97), shield(panel + .07, .94, .99), shield(panel + .09, .95, .98)]))
    # The panel leans forward at its lower end.
    wide = half_width(body, panel - .06, floor + .98) - .06
    yield paint("dark", g.loft([[(panel + x, y, floor + z) for x, z in ((0, .98), (-.03, .22), (-.09, .22), (-.06, .98))] for y in (-wide, wide)]))
    # The pedestal between the seats, with the thrust levers.
    yield paint("dark", g.loft([[(panel + x, y, floor + z) for y, z in ((-.24, 0), (.24, 0), (.24, top), (-.24, top))]
                                for x, top in ((-.05, .40), (.15, .52), (.48, .50), (1.08, .38))]))
    lever = lambda x, y, z: (panel + x, y, floor + z)
    for y in (-.045, .045):
        yield rod("steel", lever(.31, y, .50), lever(.25, y, .66), .012, 8)
        yield box("grey", lever(.215, y - .035, .66), lever(.27, y + .035, .70))
    # The speed brake lever and the flap lever.
    yield rod("steel", lever(.29, -.17, .50), lever(.21, -.17, .62), .010, 8)
    yield rod("steel", lever(.35, .17, .50), lever(.29, .17, .62), .010, 8)
    for y in (-seat, seat):
        yield box("seat", lever(.68, y - .24, .32), lever(1.13, y + .24, .46))
        yield paint("seat", g.loft([[lever(x + dx, y + dy, z) for dx, dy in ((0, -w), (0, w), (.10, w), (.10, -w))]
                                    for x, z, w in ((1.09, .40, .24), (1.19, .98, .23), (1.21, 1.04, .13), (1.23, 1.17, .12))]))
        yield box("dark", lever(.73, y - .12, 0), lever(1.05, y + .12, .33))


# --- lifting surfaces --------------------------------------------------------

def surface_named(airframe, name):
    return next(s for s in airframe["aero"]["surface"] if s["name"] == name)


def planform(spec, thickness):
    """Section of a surface as a function of its span coordinate. The edges are
    straight between the stations; `thickness` is over the chord along the span."""
    vertical = spec["span_axis"] == "wl"
    i = 2 if vertical else 1
    rows = spec["stations"]
    lead, height, chord, twist = ([(r[i], r[k]) for r in rows] for k in (0, 2, 3, 4))

    def at(s, x0=0.0, x1=1.0):
        a = math.radians(g.polyline(twist, s))
        section = g.naca4(.012 if spec["name"] == "wing" else 0, .45, g.polyline(thickness, s))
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


def hinge_line(control):
    """The chord fraction of a trailing-edge part's hinge along the span."""
    return lambda s: 1 - g.lerp(*control["chord_fraction"], (s - control["from"]) / (control["to"] - control["from"]))


def wing(add, airframe, sign, at, *, spoilers, tracks, track_size, more):
    """One wing with its slats, flaps, aileron and spoilers.

    `spoilers` has the flap behind each spoiler and its number of panels,
    `tracks` the places of the fairings of each flap's tracks, and `more`
    meshes that stay with the wing.
    """
    spec = surface_named(airframe, "wing")
    side = "_right" if sign == 1 else "_left"
    reflect = lambda p: (p[0], sign * p[1], p[2])
    tip = spec["stations"][-1][1]
    controls = {c["part"].removesuffix("_right"): c for c in spec["controls"]}

    def moving(name, meshes, ends, sense):
        """`ends` are points of the axis on the right side, from the inner to the outer one."""
        axis = axis_of([reflect(p) for p in ends], sense * sign)
        add(name + side, turned(meshes, sign), reflect(ends[0]), axis)

    ahead = airframe["slats"]
    cut = .15
    flaps = [name for name in controls if name.startswith("flap_")]
    behind = {name: (controls[name]["from"], controls[name]["to"], hinge_line(controls[name])) for name in (*flaps, "aileron")}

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
    for name in flaps:
        lo, hi, h = behind[name]
        gap = .015
        meshes = [strip(at, "grey", lo + gap, hi - gap, lambda s: h(s) + .002, lambda s: 1.0), bull_nose(at, "metal", lo + gap, hi - gap, lambda s: h(s) + .002, .05)]
        for s in tracks[name]:
            front, rear = track_fairing(at(s), h(s), track_size)
            fixed.append(front)
            meshes.append(rear)
        ends = [g.add(inside(at(s), h(s) + .06), g.scale(UP, -.20 * at(s)["chord"])) for s in (lo, hi)]
        moving(name, meshes, ends, 1)

    lo, hi, h = behind["aileron"]
    moving("aileron", [strip(at, "grey", lo + .012, hi - .012, lambda s: h(s) + .004, lambda s: 1.0)], [inside(at(s), h(s)) for s in (lo, hi)], 1)

    # The spoilers lie on the skin ahead of the flaps.
    for name, (flap, panels) in spoilers.items():
        c = controls[name]
        rear = behind[flap][2]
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

    # The glass of the lights at the tip.
    a, b = (on_section(at(tip - d), .03, 0, -.02) for d in (.35, .05))
    add("wing" + side, turned([*fixed, *more, rod("light", a, b, .035, 8)], sign))


def track_fairing(st, h, size):
    """The two halves of a fairing of the flap's tracks. The rear one moves with
    the flap. `size` is its half width, its half height and its length behind the wing."""
    start, joint, end = .48, h, 1.0 + size[2] / st["chord"]

    def ring(x, k):
        low = on_section(st, min(x, .97), 1)
        px = g.add(st["le"], g.scale(st["chord_dir"], x * st["chord"]))[0]
        return [g.add((px, low[1], low[2] - .47 * size[1] * k), p) for p in g.ellipse(RIGHT, UP, size[0] * k, size[1] * k, 10)]
    swell = g.smooth_curve([(start, .10), (start + .10, .72), (joint, 1.0), (g.lerp(joint, end, .5), .85), (end, .08)])
    front = [start + (joint - start) * t for t in (0, .1, .35, .7, 1)]
    rear = [joint + .004 + (end - joint - .004) * t for t in (0, .35, .7, .9, 1)]
    return [paint("grey", g.loft([ring(x, swell(x)) for x in xs])) for xs in (front, rear)]


def blended_winglet(rows, thickness):
    """From the tip of the wing to the tip of the winglet: LE (FS, BL, WL), chord, and the lean of the section, degrees."""
    section = g.naca4(0, .4, thickness)
    stations = [dict(le=le, chord=chord, chord_dir=AFT, up=(0, -math.sin(math.radians(a)), math.cos(math.radians(a))), section=section, x0=0, x1=1)
                for le, chord, a in rows]
    return paint("tail", g.surface(stations, chordwise=10))


ONE, ZERO = (lambda s: 1.0), (lambda s: 0.0)


def stabilizer(add, airframe, at, color, root, pivot):
    """The stabiliser, which turns complete for trim about `pivot`, and its elevators."""
    spec = surface_named(airframe, "stabilizer")
    elevator = next(c for c in spec["controls"] if c["part"] == "elevator_right")
    tip = spec["stations"][-1][1]
    lo, hi, h = elevator["from"], elevator["to"], hinge_line(elevator)
    for sign, side in ((1, "_right"), (-1, "_left")):
        reflect = lambda p, sign=sign: (p[0], sign * p[1], p[2])
        fixed = [strip(at, color, root, lo, ZERO, ONE), strip(at, color, lo, hi, ZERO, h), strip(at, color, hi, tip, ZERO, ONE)]
        add("stabilizer" + side, turned(fixed, sign), pivot, RIGHT)
        ends = [reflect(inside(at(s), h(s))) for s in (lo, hi)]
        add("elevator" + side, turned([strip(at, color, lo + .015, hi - .012, lambda s: h(s) + .006, ONE)], sign), ends[0], axis_of(ends, sign), "stabilizer" + side)


def fin(add, airframe, at, root, dorsal, more=()):
    """The fin and its rudder. `dorsal` is the edge of the dorsal fin in the
    side view (FS, WL), and `more` meshes that stay with the fin."""
    spec = surface_named(airframe, "fin")
    rudder = spec["controls"][0]
    lo, hi, tip, h = rudder["from"], rudder["to"], spec["stations"][-1][2], hinge_line(rudder)
    fixed = [strip(at, "tail", root, lo, ZERO, ONE), strip(at, "tail", lo, hi, ZERO, h), strip(at, "tail", hi, tip, ZERO, ONE)]

    def nose(x, z):
        rear = on_section(at(max(z, spec["stations"][0][2] + .25)), .20, 0)
        right = [(g.lerp(x, rear[0], t), k * abs(rear[1]), z) for t, k in ((0, .05), (.10, .25), (.45, .65), (1, .98))]
        return right + [(px, -y, z) for px, y, z in reversed(right)]
    fixed.append(paint("tail", g.loft([nose(x, z) for x, z in dorsal])))
    add("fin", [*fixed, *more])
    ends = [inside(at(s), h(s)) for s in (lo, hi)]
    add("rudder", [strip(at, "tail", lo + .015, hi - .012, lambda s: h(s) + .006, ONE)], ends[0], axis_of(ends, -1))


# --- engines -----------------------------------------------------------------

def fan(add, side, sign, centre, radius, count):
    """The fan of an engine, on its face at `centre` on the right side."""
    face, y, z = centre
    k0 = radius / .775
    at = lambda r, a, x: (face + x, y + r * math.cos(a), z + r * math.sin(a))
    blades = []
    for k in range(count):
        rows = []
        # The blade twists from the hub to its end, and lies back at mid-span.
        for r, lean, width in ((.23 * k0, 25, .20 * k0), (.45 * k0, 42, .24 * k0), (.768 * k0, 62, .26 * k0)):
            a = math.tau * k / count
            c, s = math.cos(math.radians(lean)), math.sin(math.radians(lean))
            row = []
            for u, t in ((-.5, 0), (0, .006), (.5, 0), (0, -.006)):
                along, thick = u * width, t
                row.append(at(r, a + (along * s + thick * c) / r, along * c - thick * s))
            rows.append(row)
        blades.append(paint("fan", g.loft(rows)))
    spinner = lathe("dark", (face, y, z), AFT, [(x * k0, r * k0) for x, r in ((-.42, 0), (-.36, .05), (-.20, .15), (.0, .235), (.14, .25))], 20)
    mark = lathe("white", (face - .235 * k0, y + .10 * k0, z + .05 * k0), (-.75, .60, .28), [(-.01, .035 * k0), (.012, .035 * k0)], 10)
    # The direction of rotation is the same on both sides: the mirror image is of the place alone.
    meshes = [*blades, spinner, mark]
    if sign == -1:
        meshes = [{**m, "vertices": [(a, b - 2 * y, c) for a, b, c in m["vertices"]]} for m in meshes]
    add("fan" + side, meshes, (face, sign * y, z), FORWARD, "wing" + side)


# --- landing gear --------------------------------------------------------------

def wheel_meshes(axle, radius, width, segments=24):
    """A tyre with a rounded shoulder and a dished hub. Width is half the tyre."""
    tire = [(-.80, .58), (-.97, .68), (-1, .80), (-.86, .92), (-.5, .99), (0, 1), (.5, .99), (.86, .92), (1, .80), (.97, .68), (.80, .58)]
    face = [(.98, 0), (.90, .20), (.62, .30), (.62, .46), (.86, .57), (.78, .60)]
    hub = [(-u, r) for u, r in face] + list(reversed(face))
    return [lathe(color, axle, RIGHT, [(u * width, v * radius) for u, v in profile], segments) for color, profile in (("rubber", tire), ("steel", hub))]


def pair_of_wheels(axle, spacing, diameter, width, segments=24):
    return [m for d in (-spacing / 2, spacing / 2) for m in wheel_meshes((axle[0], axle[1] + d, axle[2]), diameter / 2, width / 2, segments)]


def main_gear(add, gear, side, sign):
    """The leg folds inboard. The wheels lie in the belly without a door. `gear.main_pivot_wl` is the height of the leg's axis."""
    axle = (gear["main_fs"], sign * gear["track"] / 2, gear["main_wheel"] / 2)
    pivot = (axle[0] - .06, axle[1], gear["main_pivot_wl"])
    # The lengths are those of a leg of 1.51 m from the axle to its axis.
    k = (pivot[2] - axle[2]) / 1.51
    at = lambda x, y, z: (axle[0] + x, axle[1] + sign * y, axle[2] + k * z)
    half = gear["main_spacing"] / 2
    leg = [rod("steel", at(0, 0, .385), axle, .075 * k), rod("white", pivot, at(-.02, 0, .355), .115 * k), rod("steel", at(0, -half, 0), at(0, half, 0), .06),
           rod("white", at(-.55, 0, 1.415), at(-.05, 0, .685), .045 * k)]
    # The torque links.
    leg += [rod("steel", at(.09, 0, .455), at(.34, 0, .235), .028 * k, 8), rod("steel", at(.34, 0, .235), at(.07, 0, .035), .028 * k, 8)]
    # The door on the outer side of the leg.
    leg.append(paint("grey", g.loft([[at(x, .16 + d, z) for x, z in ((-.42, 1.415), (.42, 1.415), (.30, .455), (-.30, .455))] for d in (0, .02)])))
    add("main_gear_" + side, leg, pivot, FORWARD if sign == 1 else AFT)
    # The side brace turns up about its inner end, and does not go with the leg.
    inner = at(0, -.95 * k, 1.435)
    add("main_brace_" + side, [rod("white", inner, at(0, 0, .685), .05 * k)], inner, AFT if sign == 1 else FORWARD)
    add("main_wheel_" + side, pair_of_wheels(axle, gear["main_spacing"], gear["main_wheel"], gear["main_tyre"], 28), axle, LEFT, "main_gear_" + side)


def wheel_wells(gear, rows, middle):
    """The dark openings of the main wheels in the belly fairing of `rows` and `middle`."""
    curves = columns(("width", "bottom", "top"), rows)
    pivot = gear["main_pivot_wl"]
    reach, radius = pivot - gear["main_wheel"] / 2, gear["main_wheel"] / 2 + .05

    def below(x, y):
        width, bottom, top = (curves[k](x) for k in ("width", "bottom", "top"))
        centre = min(middle, (top + bottom) / 2)
        return centre - (centre - bottom) * max(0, 1 - (abs(y) / width) ** LOWER) ** (1 / LOWER)

    def ring(r, up):
        turns = [math.tau * i / 28 for i in range(28)]
        places = [(gear["main_fs"] + r * math.cos(a), gear["track"] / 2 - reach + r * math.sin(a)) for a in turns]
        return [(x, y, below(x, y) + up) for x, y in places]
    well = paint("dark", g.loft([ring(r * radius, -.008) for r in (.02, .35, .7, .9, 1)] + [ring(radius, .08)]))
    for sign in (1, -1):
        yield from turned([well], sign)


def nose_gear(add, body, gear):
    """The leg folds forward between two doors. `gear.nose_ground_wl` is the
    height of the ground under it, and `gear.nose_door` the stations of the doors' ends and their width."""
    axle = (gear["nose_fs"], 0, gear["nose_ground_wl"] + gear["nose_wheel"] / 2)
    pivot = (axle[0] + .02, 0, gear["nose_pivot_wl"])
    # The lengths are those of a leg of 1.437 m from the axle to its axis.
    k = (pivot[2] - axle[2]) / 1.437
    at = lambda x, y, z: (axle[0] + x, y, axle[2] + k * z)
    half = gear["nose_spacing"] / 2
    add("nose_gear", [rod("white", pivot, at(.01, 0, .437), .075 * k), rod("white", (pivot[0], -.22, pivot[2]), (pivot[0], .22, pivot[2]), .05)], pivot, RIGHT)
    rear = at(.62 * k, 0, 1.407)
    add("nose_brace", [rod("white", rear, at(.04, 0, .707), .035)], rear, RIGHT)
    lower = [rod("steel", at(0, 0, .507), axle, .048), rod("steel", at(0, -half, 0), at(0, half, 0), .035),
             rod("steel", at(.06, 0, .397), at(.22, 0, .257), .018, 8), rod("steel", at(.22, 0, .257), at(.04, 0, .107), .018, 8),
             lathe("light", at(-.15, 0, .637), FORWARD, [(-.03, .03), (0, .085), (.02, .085)], 16), rod("steel", at(-.13, 0, .637), at(0, 0, .637), .02, 8)]
    add("nose_strut", lower, at(0, 0, .637), DOWN, "nose_gear")
    add("nose_wheel", pair_of_wheels(axle, gear["nose_spacing"], gear["nose_wheel"], gear["nose_tyre"]), axle, LEFT, "nose_strut")
    # The doors turn about their outer edges, and close below the dark well.
    front, rear, wide = gear["nose_door"]
    for sign, side in ((1, "right"), (-1, "left")):
        edge = lambda x: body["bottom"](x) + .035
        door = [[(x, sign * (wide + .012 - d), edge(x) + dz) for d, dz in ((0, 0), (.022, 0), (.022, -wide), (0, -wide))] for x in g.subdivide([front, rear], .5)]
        add("nose_door_" + side, [paint("grey", g.loft(door))], (front, sign * (wide + .012), edge(front)), g.unit((-1 if sign == 1 else 1, 0, 0)))


def nose_well(body, gear):
    front, rear, wide = gear["nose_door"]
    front, rear, wide = front + .02, rear - .02, wide - .03
    rows = [[(x, y, body["bottom"](x) + dz) for y, dz in ((-wide, .035), (0, -.004), (wide, .035), (wide, .12), (-wide, .12))] for x in g.subdivide([front, rear], .4)]
    return paint("dark", g.loft(rows))


# --- the complete aircraft -------------------------------------------------------

def assembled(name, airframe, lamps, fill, ground_pitch=0.0):
    """The description of the aircraft. `fill` adds the parts, and `lamps` has
    each light's kind, place, axis, switch and source."""
    spec = surface_named(airframe, "wing")["stations"]
    area = sum((b[1] - a[1]) * (a[3] + b[3]) for a, b in zip(spec, spec[1:]))
    if abs(area / airframe["overall"]["area"] - 1) > .02:
        raise ValueError(f"The wing's plan of {area:.2f} m² differs from the published area by over 2%")
    parts = []

    def add(name, meshes, pivot=ORIGIN, axis=None, parent=None, outside_only=False):
        joint = {**airframe["parts"][name], "axis": axis} if axis else None
        parts.append(dict(name=name, meshes=list(meshes), pivot=pivot, articulation=joint, parent=parent, outside_only=outside_only))
    fill(add)
    cg, ground = airframe["cg"]["reference"], airframe["checks"]["ground"]
    lights = [dict(fixture=dict(kind=kind, **more), position=[at[1], at[2], at[0]], axis=axis, switch=switch, source=source)
              for kind, more, at, axis, switch, source in lamps]
    metadata = dict(lights=lights, name=airframe["name"], icao_type=airframe["icao_type"], units="metres, radians",
                    axes="x right, y up, z aft", origin="tip of the nose, on the ground", reference_cg=[0, cg["wl"], cg["fs"]],
                    reference_weight_kg=cg["weight"], pilot_eye=airframe["panel"]["attitude"]["eye"],
                    ground_y=ground["wl"] - ground["fs"] * math.tan(ground_pitch), ground_pitch=ground_pitch, controls=airframe["controls"],
                    sources={k: v["title"] for k, v in airframe["sources"].items()})
    return dict(name=name, unit_scale=1, metadata=metadata, materials=airframe["livery"]["materials"], parts=parts)
