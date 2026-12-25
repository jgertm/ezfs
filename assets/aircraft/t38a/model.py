"""T-38A in metres aft, right and up from the tip of the nose probe.

The outlines are in airframe.toml, measured from the NASA three-view. This
file holds the shape between them: cross-sections, glazing, intakes and gear.
Drawing positions in the comments are fuselage stations of the same view.
"""

import math

from ezfs_blender import geometry as g

AFT = (1, 0, 0)
FORWARD = (-1, 0, 0)
RIGHT = (0, 1, 0)
LEFT = (0, -1, 0)
UP = (0, 0, 1)
ORIGIN = (0, 0, 0)


def paint(color, mesh):
    return {"material": color, **mesh}


def lathe(color, at, axis, profile, segments=24):
    return paint(color, g.revolve(profile, at, axis, segments))


def rod(color, a, b, radius, segments=12):
    axis = g.sub(b, a)
    return lathe(color, a, axis, [(0, radius), (g.norm(axis), radius)], segments)


def both(meshes):
    """The meshes of the right side with their mirror images."""
    meshes = list(meshes)
    return meshes + [{**mesh, **g.mirrored(mesh)} for mesh in meshes]


# --- fuselage --------------------------------------------------------------

def columns(names, rows):
    """Smooth functions of the station, one for each column of a table."""
    return {name: g.smooth_curve([(row[0], row[i + 1]) for row in rows]) for i, name in enumerate(names)}


def outline(body, x, angle):
    """Point (BL, WL) of a cross-section, -90 degrees at the keel to 90 at the crown."""
    e = body["upper"](x) if angle >= 0 else body["lower"](x)
    return g.superellipse_point(body["width"](x), body["middle"](x), body["top"](x), body["bottom"](x), e, angle)


def half_width(body, x, z):
    middle = body["middle"](x)
    height, e = (body["top"](x) - middle, body["upper"](x)) if z >= middle else (middle - body["bottom"](x), body["lower"](x))
    return body["width"](x) * max(0, 1 - min(1, abs(z - middle) / height) ** e) ** (1 / e)


def forebody(airframe):
    """Nose, cockpit and the spine behind it. The rear body hides its lower part from FS 6.3."""
    rows = [r for r in airframe["fuselage"]["sections"] if r[0] <= 6.05]
    front = [(x, top, bottom, width, g.lerp(top, bottom, .55 if x < 3 else .62),
              2.1, 2.3) for x, top, bottom, width in rows]
    # Plan view: the edges of the spine converge from FS 6.4 to the fin.
    spine = [(6.53, 1.22, -.10, .505, .34, 2.1, 2.3), (7.0, 1.17, .05, .475, .36, 2.05, 2.3), (8.17, 1.06, .1, .40, .40, 2, 2.3),
             (9.11, .94, .15, .30, .42, 2, 2.3), (10.04, .87, .2, .20, .44, 2, 2.3), (10.8, .85, .2, .115, .45, 2, 2.3),
             (11.5, .84, .2, .05, .46, 2, 2.3)]
    return columns(("top", "bottom", "width", "middle", "upper", "lower"), front + spine)


# The body behind the cockpit without the intake trunks and the spine.
# Photographs of the type show upright sides and a tight lower corner at the tail.
# The three-view puts the root of the tail 0.02 m above that corner at its trailing edge.
# [FS, top, bottom, half width, WL of greatest width, upper and lower exponents]
REAR = columns(("top", "bottom", "width", "middle", "upper", "lower"), [
    (6.05, .66, -.262, .500, .24, 2.6, 2.2), (6.6, .72, -.255, .530, .24, 2.6, 3.0), (7.5, .71, -.215, .570, .24, 2.6, 3.4),
    (8.3, .67, -.190, .620, .24, 2.6, 3.6), (9.11, .62, -.190, .650, .24, 2.6, 3.6), (9.57, .62, -.190, .690, .25, 2.6, 3.6),
    (10.04, .635, -.180, .750, .26, 2.6, 3.8), (10.52, .655, -.180, .760, .26, 2.6, 4.6), (11.21, .670, -.165, .750, .27, 2.6, 7.5),
    (12.15, .660, -.135, .680, .28, 2.7, 11), (13.09, .620, -.080, .590, .29, 2.8, 14), (13.56, .600, -.030, .540, .30, 2.9, 8),
    (14.05, .545, .095, .465, .32, 3.0, 3.0)])

# Lower edge of the glass in the side view.
SILL = g.smooth_curve([(.6, 0), (2.4, .38), (2.86, .505), (3.77, .59), (5.05, .77), (6.22, .84), (6.6, .88), (11.6, .84)])
GLASS = (2.90, 3.68, 5.08, 6.24)
# How far the edges of the panes lean aft for each metre up.
LEAN = g.smooth_curve([(2.9, 0), (3.68, -.38), (4.4, -.15), (5.08, 0), (6.24, .2), (7.2, 0)])


def on_forebody(body, station, angle):
    """Point of the skin, on a ring that leans like the frames of the canopy."""
    z = outline(body, station, angle)[1]
    x = station + LEAN(station) * max(0, z - SILL(station)) if 2.9 <= station <= 7.2 else station
    return (x, *outline(body, x, angle))


def sill_angle(body, x):
    top, middle, bottom = (body[k](x) for k in ("top", "middle", "bottom"))
    return g.theta_at_height(middle, top, bottom, body["upper"](x), min(max(SILL(x), middle + .1 * (top - middle)), middle + .97 * (top - middle)))


def ring(point, angles):
    right = [point(a) for a in angles]
    return right + [(x, -y, z) for x, y, z in reversed(right[1:-1])]


def closed_loft(rings, color):
    """A skin with a colour for each face, from its station index and its band above the keel."""
    mesh, n = g.loft(rings), len(rings[0])
    half = n // 2
    colors = [color(k, i if i < half else n - 1 - i) for k in range(len(rings) - 1) for i in range(n)]
    return {**mesh, "face_materials": colors + ["black"] * (len(mesh["faces"]) - len(colors))}


def forebody_skin(body):
    lower, side, upper = 9, 4, 10
    marks = [.683, .70, .74, .80, .91, 1.15, 1.61, 2.08, 2.55, *GLASS, 6.53, 7.0, 8.17, 9.11, 10.04, 10.8, 11.5]
    stations = g.subdivide(marks, .28)

    def angles(x):
        edge = sill_angle(body, x)
        return ([-90 + 90 * i / lower for i in range(lower)] + [edge * i / side for i in range(side)]
                + [edge + (90 - edge) * i / upper for i in range(upper + 1)])

    def color(k, band):
        x = (stations[k] + stations[k + 1]) / 2
        if band >= lower + side and GLASS[0] < x < GLASS[-1]:
            return "glass"
        # The panel ahead of the windshield that stops glare, and the radome.
        if x < 1.09 or (band >= lower + side + 2 and x < GLASS[0]):
            return "black"
        return "white"
    return closed_loft([ring(lambda a: on_forebody(body, x, a), angles(x)) for x in stations], color)


def rear_skin():
    stations = g.subdivide([6.05, 6.6, 7.5, 8.3, 9.11, 9.57, 10.04, 10.52, 11.21, 12.15, 13.09, 13.56, 14.05], .32)
    angles = [-90 + 180 * i / 24 for i in range(25)]
    # Bare metal around the afterburners.
    return closed_loft([ring(lambda a: (x, *outline(REAR, x, a)), angles) for x in stations],
                       lambda k, band: "metal" if stations[k] > 13.0 else "white")


# --- intakes -------------------------------------------------------------

# [FS, inner BL, outer BL, bottom WL, top WL]
TRUNK = columns(("inner", "outer", "bottom", "top"), [
    (6.10, .565, .855, -.030, .385), (6.22, .560, .885, -.060, .425), (6.5, .54, .912, -.105, .475), (7.0, .50, .89, -.150, .525),
    (7.7, .45, .80, -.165, .555), (8.3, .42, .725, -.170, .570), (8.9, .40, .665, -.165, .57), (9.3, .38, .62, -.14, .53)])


def intake_ring(x, inset=0.0):
    """A D with its flat side to the fuselage. The lip leans: its top is ahead."""
    inner, outer, bottom, top = (TRUNK[k](x) for k in ("inner", "outer", "bottom", "top"))
    inner, outer, bottom, top = inner + inset, outer - inset, bottom + inset, top - inset
    middle, height = (top + bottom) / 2, (top - bottom) / 2
    shoulder = .3 * (outer - inner)

    def point(a):
        c, s = math.cos(a), math.sin(a)
        y = inner + shoulder + (outer - inner - shoulder) * abs(c) ** .8
        return y, middle + height * math.copysign(abs(s) ** .8, s)
    curve = [point(math.radians(-90 + 180 * i / 16)) for i in range(17)]
    points = [(inner, middle - .8 * height)] + curve + [(inner, middle + .8 * height)]
    lean = .27 * max(0, 1 - (x - 6.10) / 1.2)
    return [(x + lean * (TRUNK["top"](6.10) - z) / .415, y, z) for y, z in points]


def intake():
    stations = g.subdivide([6.10, 6.13, 6.22, 6.5, 7.0, 7.7, 8.3, 8.9, 9.3], .3)
    yield paint("white", g.loft([intake_ring(x) for x in stations], cap_start=False))
    # The lip turns in, and the duct behind it is dark. Both are closed bodies,
    # because the build turns each face of an open one outward.
    lip = [intake_ring(x, inset) for x, inset in ((6.10, 0), (6.115, .018), (6.13, .018), (6.13, .001), (6.10, 0))]
    yield paint("white", g.loft(lip, cap_start=False, cap_end=False))
    duct = [[(x + aft, y, z) for x, y, z in intake_ring(6.115, inset)]
            for aft, inset in ((.5, .045), (0, .0175), (0, .018), (.49, .05))]
    yield paint("black", g.loft(duct))
    # The splitter plate ahead of the gap to the fuselage.
    plate = [(6.02, .04), (6.06, .345), (6.7, .43), (6.7, -.08), (6.26, -.02)]
    yield paint("white", g.loft([[(x, y, z) for x, z in plate] for y in (.548, .566)]))


def nozzles(airframe):
    aft, right, up = airframe["aero"]["jet"][0]["nozzle"]
    for sign in (-1, 1):
        at = (aft, sign * right, up)
        yield lathe("exhaust", at, AFT, [(-.45, .222), (-.10, .222), (0, .200), (0, .188), (-.12, .180), (-.40, .200), (-.41, 0)], 28)
        # The flame holder in the dark of the pipe.
        yield lathe("black", at, AFT, [(-.38, .185), (-.375, .185)], 20)
        yield lathe("steel", at, AFT, [(-.372, .125), (-.36, .125), (-.36, .105), (-.372, .105)], 20)


# --- cockpit ---------------------------------------------------------------

def canopy(body):
    for station, width in ((GLASS[1], .026), (GLASS[2], .040), (GLASS[3], .020)):
        edge = sill_angle(body, station)
        angles = [edge + (180 - 2 * edge) * i / 28 for i in range(29)]

        def point(b, a, station=station):
            x, y, z = on_forebody(b, station, min(a, 180 - a))
            return x, y if a <= 90 else -y, z
        for inside in (False, True):
            path = [point(body, a) for a in angles]
            centre = body["middle"](station)

            def section(i, path=path, inside=inside, width=width, centre=centre):
                along = g.unit(g.sub(path[min(28, i + 1)], path[max(0, i - 1)]))
                out = g.unit((0, path[i][1], path[i][2] - centre))
                out = g.unit(g.sub(out, g.scale(along, g.dot(out, along))))
                shift = g.scale(out, -.018 if inside else .001)
                return [g.add(shift, p) for p in g.ellipse(g.cross(along, out), out, width, .008, 8)]
            yield paint("interior" if inside else "white", g.tube(path, section))
    for sign in (-1, 1):
        rail = [(x, sign * (half_width(body, x, SILL(x)) + .001), SILL(x)) for x in g.subdivide([2.92, 3.3, 3.77, 5.08, 6.22], .2)]
        yield paint("white", g.tube(rail, lambda i: g.ellipse(RIGHT, UP, .007, .016, 8)))


# The front end of the cockpit, below the windshield.
FRONT = 2.98


def cockpit(body):
    """Surfaces seen from the seats. The outer skin is visible only from outside."""
    def inside(x):
        # The skin narrows fast beside the windshield, and its flat faces cut its smooth curve there.
        return g.lerp(.07, .022, min(1, (x - FRONT) / .3))

    def arch(x, base, top, inset):
        rows = [base + (top - base) * math.sin(math.pi / 2 * i / 9) for i in range(10)]
        inset = max(inset, inside(x))
        wide = half_width(body, x, base) - inset
        right = [(x, max(.001, wide * math.sqrt(max(0, 1 - ((z - base) / (top - base)) ** 4))), z) for z in rows]
        right = [(x, min(y, max(.001, half_width(body, x, z) - inset)), z) for x, y, z in right]
        return right + [(x, -y, z) for x, y, z in reversed(right)]

    # Cover over the instruments of the front seat, from the windshield aft.
    yield paint("black", g.loft([arch(g.lerp(FRONT, 3.72, i / 8), .30, min(body["top"](g.lerp(FRONT, 3.72, i / 8)) - .04, g.lerp(.53, .80, i / 8)), .025)
                                 for i in range(9)]))
    for sign in (-1, 1):
        def wall(x):
            rows = [.0 + SILL(x) * i / 7 for i in range(8)]
            edge = [(x, sign * (half_width(body, x, z) - inside(x)), z) for z in rows]
            return edge + [(x, y - sign * .03, z) for x, y, z in reversed(edge)]
        yield paint("interior", g.loft([wall(g.lerp(FRONT, 6.22, i / 24)) for i in range(25)]))
        # Side consoles.
        yield paint("black", g.loft([[(x, sign * y, z) for y, z in ((.24, .10), (.45, .10), (.45, .47), (.24, .47))] for x in (3.72, 4.75)]))

    # The floor, and the bulkhead ahead of the pedals.
    def across(x, low, high):
        return [(x, side * (half_width(body, x, z) - inside(x) + .007), z) for side, z in ((-1, low), (-1, high), (1, high), (1, low))]
    yield paint("interior", g.loft([across(g.lerp(FRONT, 6.24, i / 24), -.02, .01) for i in range(25)]))
    yield paint("interior", g.loft([across(x, -.02, .34) for x in (FRONT, FRONT + .02)]))

    def slab(x, top_inset, base, wide=1.0):
        points = [on_forebody(body, x, a) for a in (-40 + 6.5 * i for i in range(21))]
        points = [(x, wide * max(0, y - .03), min(z, body["top"](x) - top_inset)) for _, y, z in points if z >= base]
        return points + [(px, -y, z) for px, y, z in reversed(points)]
    # The cover of the rear instruments, and the bulkhead behind the rear seat.
    yield paint("black", g.loft([slab(x, .26, .1) for x in (4.98, 5.30)]))
    yield paint("interior", g.loft([slab(x, .05, .1) for x in (6.20, 6.24)]))
    for x, up in ((4.62, 0), (5.92, .10)):
        # Ejection seats: back, headrest and cushion.
        def block(x0, x1, lean, wide, z0, z1):
            return g.loft([[(x0 + lean, y, z), (x1 + lean, y, z)] + [(x1 + lean, -y, z), (x0 + lean, -y, z)]
                           for y, z, lean in ((wide, z0 + up, 0), (wide, z1 + up, lean))])
        yield paint("seat", block(x, x + .14, .10, .22, .05, .72))
        yield paint("black", block(x + .08, x + .20, .02, .13, .72, 1.0))
        yield paint("seat", block(x - .42, x + .02, .0, .21, .02, .17))


# --- markings --------------------------------------------------------------

def decal(color, project, polygon, off, depth=2):
    """A painted polygon, convex, that follows a curved skin. `project(u, v, off)` gives its points."""
    vertices, faces, seen = [], [], {}

    def vertex(p):
        key = tuple(round(c, 6) for c in p)
        if key not in seen:
            seen[key] = len(vertices)
            vertices.append(project(*p, off))
        return seen[key]

    def triangle(a, b, c, depth):
        if not depth:
            faces.append((vertex(a), vertex(b), vertex(c)))
            return
        ab, bc, ca = (((p[0] + q[0]) / 2, (p[1] + q[1]) / 2) for p, q in ((a, b), (b, c), (c, a)))
        for corners in ((a, ab, ca), (ab, b, bc), (ca, bc, c), (ab, bc, ca)):
            triangle(*corners, depth - 1)
    for a, b in zip(polygon[1:], polygon[2:]):
        triangle(polygon[0], a, b, depth)
    # Close the thin layer, so that the builder can find its outside.
    n = len(vertices)
    edges = {(a, b) for f in faces for a, b in zip(f, f[1:] + f[:1])}
    vertices += [project(*p, -.012) for p in seen]
    faces += [tuple(i + n for i in reversed(f)) for f in faces]
    faces += [(b, a, a + n, b + n) for a, b in sorted(edges) if (b, a) not in edges]
    return paint(color, dict(vertices=vertices, faces=faces))


def insignia(project):
    """The star and bars of 1947 (MIL-I-6140), in radii of the disc."""
    def box(x0, x1, z0, z1):
        return [(x0, z0), (x1, z0), (x1, z1), (x0, z1)]
    yield decal("blue", project, box(-2.125, 2.125, -.375, .625), .003, 4)
    yield decal("blue", project, [(1.125 * math.cos(a), 1.125 * math.sin(a)) for a in (math.tau * i / 28 for i in range(28))], .003)
    for sign in (-1, 1):
        for color, z0, z1 in (("white", -.25, .5), ("red", 1 / 24, 5 / 24)):
            x = (.92, 2) if color == "white" else (.98, 2)
            yield decal(color, project, box(*sorted((sign * x[0], sign * x[1])), z0, z1), .006 if color == "white" else .009, 2)
    yield decal("blue", project, [(math.cos(a), math.sin(a)) for a in (math.tau * i / 28 for i in range(28))], .009)
    star = [(r * math.sin(i * math.pi / 5), r * math.cos(i * math.pi / 5)) for i, r in enumerate([1, .382] * 5)]
    for i in range(0, 10, 2):
        yield decal("white", project, [(0, 0), star[i - 1], star[i], star[i + 1]], .012)


# Block capitals on a grid of 4 by 6: strokes as boxes [x0, x1, z0, z1].
LETTERS = {
    "U": [(0, 1, 0, 6), (3, 4, 0, 6), (1, 3, 0, 1)],
    "S": [(0, 4, 0, 1), (3, 4, 1, 2.5), (0, 4, 2.5, 3.5), (0, 1, 3.5, 5), (0, 4, 5, 6)],
    "A": [(0, 1, 0, 6), (3, 4, 0, 6), (1, 3, 5, 6), (1, 3, 2.5, 3.5)],
    "F": [(0, 1, 0, 6), (1, 4, 5, 6), (1, 3.2, 2.5, 3.5)],
}


def markings(body):
    def flank(sign, x0, z0, size, skin):
        # Text and stars read from the left to the right on both sides.
        def project(u, v, off):
            x, z = x0 + sign * -size * u, z0 + size * v
            return x, sign * (skin(x, z) + off), z
        return project

    def rear(x, z):
        return half_width(REAR, x, z)
    for sign in (-1, 1):
        yield from insignia(flank(sign, 10.75, .25, .19, rear))
        for k, letter in enumerate("USAF"):
            for x0, x1, z0, z1 in LETTERS[letter]:
                box = [(u + 5.4 * k - 10, v) for u, v in ((x0, z0), (x1, z0), (x1, z1), (x0, z1))]
                yield decal("black", flank(sign, 5.35, .22, .043, lambda x, z: half_width(body, x, z)), box, .004, 1)


def wing_marking(sign, at_wing):
    """On the upper surface of the left wing and the lower one of the right: of the wing's own part, which can break off."""
    def project(u, v, off):
        y = 2.55 + sign * .38 * u
        st = at_wing(y)
        x, _, z = on_section(st, .42 - .38 * v / st["chord"], 0 if sign < 0 else 1, off)
        return x, sign * y, z
    return insignia(project)


# --- lifting surfaces --------------------------------------------------------

def planform(spec):
    """Section of a surface as a function of its span coordinate. The edges are straight."""
    vertical = spec["span_axis"] == "wl"
    i = 2 if vertical else 1
    rows = spec["stations"]
    lead, chord = ([(r[i], r[k]) for r in rows] for k in (0, 3))
    height = [(r[i], r[2]) for r in rows]
    # Manual p. 1-1 and NASA CR-96008: 4.8% for the wing and 4% for the tail.
    section = g.naca4(0, .4, .048 if spec["name"] == "wing" else .04)

    def at(s, x0=0.0, x1=1.0):
        x, z = g.polyline(lead, s), g.polyline(height, s)
        return dict(le=(x, 0, s) if vertical else (x, s, z), chord=g.polyline(chord, s), chord_dir=AFT,
                    up=LEFT if vertical else UP, section=section, x0=x0, x1=x1)
    return at


def on_section(st, x, side, off=0.0):
    """Point on a section at a chord fraction. Side 0 is the upper skin and 1 the lower."""
    z = st["section"][side](x) * st["chord"] + (off if side == 0 else -off)
    return g.add(st["le"], g.add(g.scale(st["chord_dir"], x * st["chord"]), g.scale(st["up"], z)))


def all_moving(at, root, tip, sign, travel):
    """Half of the tail, its pivot and its axis. The root follows the side of the fuselage.

    Each point of the root clears the fuselage at each angle of the travel.
    """
    st = at(root)
    # The complete tail turns about a pivot at 45% of its root chord.
    hinge = on_section(st, .45, 0)[0], st["le"][2]

    def clear(point):
        x, z = point[0] - hinge[0], point[2] - hinge[1]
        angles = [math.radians(g.lerp(*travel, i / 25)) for i in range(26)]
        return .010 + max(half_width(REAR, hinge[0] + x * math.cos(a) + z * math.sin(a), hinge[1] + z * math.cos(a) - x * math.sin(a))
                          for a in angles)

    def inner(x, side):
        y = root
        for _ in range(8):
            y = clear(on_section(at(y), x, side))
        return y
    xs = g.chord_fractions(0, 1, 20)
    section = [(x, 0) for x in xs] + [(x, 1) for x in reversed(xs[1:])]
    # The two skins have one root line, so that the end of the root is upright.
    start = {x: max(inner(x, 0), inner(x, 1)) for x in xs}
    for x in xs:
        px, _, pz = on_section(at(start[x]), x, 0)
        if x < .9 and start[x] - half_width(REAR, px, pz) > .03:
            raise ValueError(f"The root of the tail is more than 0.03 m from the fuselage at {x:.2f} of its chord")
    rings = [[on_section(at(g.lerp(start[x], tip, t)), x, side) for x, side in section] for t in g.subdivide([0, 1], .3)]
    skin = paint("white", g.loft(rings))
    y = g.polyline(sorted(start.items()), .45)
    pivot = (hinge[0], sign * y, hinge[1])
    shaft = rod("steel", (hinge[0], sign * (y - .12), hinge[1]), (hinge[0], sign * (y + .005), hinge[1]), .022)
    return [skin if sign == 1 else {**skin, **g.mirrored(skin)}, shaft], pivot, RIGHT


def surface_parts(add, spec, sign, travel):
    """The fixed part of a surface and its controls, on one side."""
    vertical = spec["span_axis"] == "wl"
    axis = 2 if vertical else 1
    root, tip = spec["stations"][0][axis], spec["stations"][-1][axis]
    at = planform(spec)
    fixed, done = [], root

    def skin(lo, hi, x0, x1, color="white", chordwise=12):
        mesh = g.surface([at(s, x0(s), x1(s)) for s in g.subdivide([lo, hi], .4)], chordwise=chordwise)
        return paint(color, mesh if sign == 1 else g.mirrored(mesh))
    zero, one = lambda s: 0.0, lambda s: 1.0
    for control in spec["controls"]:
        lo, hi = control["from"], control["to"]
        a, b = control["chord_fraction"]
        name = control["part" if sign == 1 else "mirror_part"]
        if a >= 1:
            add(name, *all_moving(at, lo, hi, sign, travel[name]))
            return
        hinge = lambda s, lo=lo, hi=hi, a=a, b=b: 1 - g.lerp(a, b, (s - lo) / (hi - lo))
        if lo > done + 1e-6:
            fixed.append(skin(done, lo, zero, one))
        gap = .006
        fixed += [skin(lo, hi, zero, lambda s: hinge(s) - gap / at(s)["chord"]),
                  skin(lo, hi, lambda s: hinge(s) - gap / at(s)["chord"], hinge, "seam", 1)]
        ends = [g.scale(g.add(on_section(at(s), hinge(s), 0), on_section(at(s), hinge(s), 1)), .5) for s in (lo, hi)]
        ends = [(x, sign * y, z) for x, y, z in ends]
        direction = g.unit(g.scale(g.sub(ends[1], ends[0]), -1 if vertical else sign))
        add(name, [skin(lo + gap, hi - gap, hinge, one)], ends[0], direction)
        done = hi
    if done < tip:
        fixed.append(skin(done, tip, zero, one))
    if vertical:
        fixed += fin_details(at, tip)
        add(spec["name"], fixed)
    else:
        if spec["name"] == "wing":
            x, y, z = at(tip)["le"]
            fixed.append(rod("green" if sign == 1 else "red", (x + .30, sign * (y - .012), z), (x + .40, sign * (y - .012), z), .011))
        add(spec["name"] + ("_right" if sign == 1 else "_left"), fixed)


def fin_details(at, tip):
    # The leading edge curves forward into the spine. Side view: [FS, WL].
    edge = [(10.30, .845), (10.49, .864), (10.70, .913), (10.90, 1.018), (11.12, 1.206), (11.42, 1.631), (11.82, 2.195), (12.187, tip)]

    def nose(x, z):
        skin = on_section(at(z), .14, 1)
        right = [(g.lerp(x, skin[0], t), k * skin[1], z) for t, k in ((0, .06), (.12, .32), (.45, .72), (1, 1))]
        return right + [(px, -y, z) for px, y, z in reversed(right)]
    yield paint("white", g.loft([nose(x, z) for x, z in edge]))
    # The flat cap, and the fairing above the rudder.
    lead = at(tip)["le"][0]
    yield paint("white", g.loft([[(x, y, z) for y, z in ((-w, tip - .008), (w, tip - .008), (w, tip + .014), (-w, tip + .014))]
                                 for x, w in ((lead - .01, .02), (lead + .12, .075), (lead + .68, .075), (lead + .80, .03))]))
    yield lathe("white", (12.78, 0, 1.70), AFT, [(0, 0), (.06, .026), (.35, .026), (.42, 0)], 12)


# --- landing gear and speed brake --------------------------------------------

def wheel_meshes(axle, radius, width):
    """A tyre with a rounded shoulder and a dished hub. Width is half the tyre."""
    tire = [(-.80, .60), (-.97, .70), (-1, .80), (-.88, .91), (-.55, .985), (-.2, 1),
            (.2, 1), (.55, .985), (.88, .91), (1, .80), (.97, .70), (.80, .60)]
    face = [(.98, 0), (.98, .12), (.80, .18), (.62, .42), (.84, .59), (.78, .61)]
    hub = [(-u, r) for u, r in face] + list(reversed(face))
    return [lathe(color, axle, RIGHT, [(u * width, v * radius) for u, v in profile], 24)
            for color, profile in (("rubber", tire), ("white", hub))]


def door(points, thickness):
    """A flat door from its corner points, thick along BL."""
    return paint("white", g.loft([[(x, y + d, z) for x, y, z in points] for d in (0, thickness)]))


def main_gear(add, side, sign, ground):
    """The leg folds inboard and puts the wheel into the fuselage."""
    axle = (8.86, sign * ground["track"] / 2, ground["wl"] + ground["main"])
    pivot = (8.78, sign * 1.55, -.02)
    foot = (8.86, sign * 1.55, axle[2])
    leg = [rod("steel", g.lerp3(pivot, foot, .5), foot, .026), rod("white", pivot, g.lerp3(pivot, foot, .62), .034),
           rod("steel", foot, axle, .028)]
    # The torque links.
    for a, b in (((.05, .55), (.13, .70)), ((.13, .70), (.04, .88))):
        leg.append(rod("steel", *(g.add(g.lerp3(pivot, foot, t), (dx, 0, 0)) for dx, t in (a, b)), .012, 8))
    out = sign * 1.60
    leg.append(door([(8.70, out, -.056), (9.05, out, -.050), (9.02, out + sign * .03, -.45), (8.93, out + sign * .05, -.80), (8.62, out + sign * .05, -.80), (8.52, out + sign * .03, -.62)], sign * .012))
    add("main_gear_" + side, leg, pivot, FORWARD if sign == 1 else AFT)
    add("main_wheel_" + side, wheel_meshes(axle, ground["main"], .056), axle, LEFT, "main_gear_" + side)


def wheel_wells():
    """The closed doors below the wheels: white boxes that go into the wing and the fuselage."""
    def section(x, drop):
        return [(x, .36, -.05), (x, .36, -.12 - drop), (x, .88, -.12 - drop), (x, 1.02, -.05)]
    yield paint("white", g.loft([section(x, drop) for x, drop in ((8.36, -.06), (8.60, .012), (9.12, .012), (9.36, -.06))]))


def nose_leg(ground):
    """The leg's pivot, its axle, and the middle of the landing light's glass."""
    pivot, axle = (2.96, 0, -.24), (2.94, 0, ground["wl"] + ground["nose"])
    return pivot, axle, g.add(g.lerp3(pivot, axle, .40), (-.10, 0, 0))


def nose_gear(add, ground):
    """The leg folds forward."""
    pivot, axle, lamp = nose_leg(ground)
    top = g.lerp3(pivot, axle, .60)
    leg = [rod("white", pivot, g.lerp3(pivot, axle, .55), .040), rod("steel", g.lerp3(pivot, axle, .5), top, .028),
           rod("white", g.lerp3(pivot, axle, .35), (2.72, 0, -.27), .016)]
    # One arm beside the wheel.
    knee = (2.94, -.075, axle[2] + .22)
    leg += [rod("steel", top, g.add(top, (0, -.075, -.03)), .022), rod("steel", g.add(top, (0, -.075, -.02)), g.add(knee, (0, 0, -.22)), .020),
            rod("steel", (2.94, -.08, axle[2]), axle, .018),
            paint("light", g.revolve([(0, .06), (.05, .07), (.055, 0)], lamp, AFT, 16))]
    leg.append(paint("white", g.loft([[(x, y, z) for y in (-.11, .11)] + [(x + .012, y, z) for y in (.11, -.11)] for x, z in ((3.03, -.34), (3.12, -.62))])))
    add("nose_gear", leg, pivot, RIGHT)
    add("nose_wheel", wheel_meshes(axle, ground["nose"], .052), axle, LEFT, "nose_gear")


def speed_brake(add):
    """Two doors below the fuselage ahead of the wheel wells. An estimate from photographs of the type."""
    x0, x1 = 7.02, 7.72
    for side, sign in (("left", -1), ("right", 1)):
        def strip(x, off):
            def under(y):
                angle = next(a for a in (-90 + .5 * i for i in range(181)) if outline(REAR, x, a)[0] >= y)
                return outline(REAR, x, angle)[1]
            return [(x, sign * y, under(y) - off) for y in (.03, .12, .21, .30, .38)]
        top, bottom = ([strip(x, off) for x in g.subdivide([x0, x1], .18)] for off in (.001, .009))
        door_ = g.loft([a + b[::-1] for a, b in zip(top, bottom)])
        add("airbrake_" + side, [paint("white", door_)], (x0, 0, outline(REAR, x0, -90)[1]), RIGHT)


def gun_pod(spec, body):
    """A gun pod on its pylon: a cylinder with a blunt nose, in which the barrels end, and a tapered tail."""
    front, length, diameter = spec["pod"]
    y, z = spec["muzzles"][0][:2]
    r = diameter / 2
    at = lambda x: (front + x, y, z)
    yield lathe("white", at(0), AFT, [(.02, .085), (0, .100), (.03, .118), (.14, .142), (.30, r), (1.72, r), (1.98, .118), (length, .060), (length, 0)], 32)
    # The tube round the barrels, and the plate they come through.
    yield lathe("black", at(.02), AFT, [(0, .085), (.16, .085), (.16, 0)], 24)
    for i in range(6):
        a = math.tau * i / 6
        yield rod("steel", g.add(at(.03), (0, .048 * math.cos(a), .048 * math.sin(a))), g.add(at(.20), (0, .048 * math.cos(a), .048 * math.sin(a))), .011, 8)
    # The joints of its three sections.
    for x in (.62, 1.50):
        yield lathe("steel", at(x), AFT, [(0, r), (0, r + .004), (.02, r + .004), (.02, r)], 32)
    # The pylon, into the fuselage above and the pod below.
    def section(x, half):
        top = body["bottom"](x) + .05
        return [(x, -half, z + r - .03), (x, half, z + r - .03), (x, half, top), (x, -half, top)]
    yield paint("white", g.loft([section(front + x, half) for x, half in ((.42, .004), (.52, .030), (.70, .042), (1.30, .042), (1.62, .004))]))


def lamps(airframe, ground):
    """Where each light is, on the shape that carries it: its kind, place, axis, switch and source."""
    wing, _, fin = (planform(s) for s in airframe["aero"]["surface"])
    span = airframe["aero"]["surface"][0]["stations"][-1][1]
    drawn = "NASA three-view, wing tips and fin"
    for side, sign in (("left", -1), ("right", 1)):
        x, _, z = g.scale(g.add(on_section(wing(span), .4, 0), on_section(wing(span), .4, 1)), .5)
        yield "position", dict(side=side), (x, sign * (span + .01), z), [0, 0, -1], "exterior", drawn
    # Above the rudder, at the trailing edge.
    edge = fin(1.70)
    yield "position", dict(side="aft"), (edge["le"][0] + edge["chord"] + .01, 0, 1.70), [0, 0, -1], "exterior", drawn
    # Three degrees down.
    yield ("beam", dict(peak=150000, half=5), g.add(nose_leg(ground)[2], (-.01, 0, 0)), [0, -.052336, -.99863],
           "landing", "estimated on the nose leg")


def build(airframe):
    wing = airframe["aero"]["surface"][0]
    rows = wing["stations"]
    area = sum((b[1] - a[1]) * (a[3] + b[3]) for a, b in zip(rows, rows[1:]))
    if abs(area / airframe["overall"]["area"] - 1) > .02:
        raise ValueError(f"The wing's plan of {area:.2f} m² differs from the published area by over 2%")
    parts = []

    def add(name, meshes, pivot=ORIGIN, axis=None, parent=None, armament=None):
        joint = {**airframe["parts"][name], "axis": axis} if axis else None
        parts.append(dict(name=name, meshes=list(meshes), pivot=pivot, articulation=joint, parent=parent, armament=armament))

    body = forebody(airframe)
    probe = lathe("steel", (0, 0, .10), AFT, [(0, .010), (.25, .012), (.26, .020), (1.0, .024), (1.05, 0)], 12)
    add("fuselage", [forebody_skin(body), rear_skin(), probe] + both(intake()) + list(nozzles(airframe))
        + list(canopy(body)) + list(cockpit(body)) + list(markings(body)) + both(wheel_wells()))
    travel = {name: part["travel"] for name, part in airframe["parts"].items() if "travel" in part}
    for spec in airframe["aero"]["surface"]:
        for sign in (1, -1) if spec.get("mirror") else (1,):
            surface_parts(add, spec, sign, travel)
    for name, sign in (("wing_left", -1), ("wing_right", 1)):
        next(p for p in parts if p["name"] == name)["meshes"].extend(wing_marking(sign, planform(wing)))
    ground = airframe["checks"]["ground"]
    gear = airframe["gear"]
    sizes = dict(wl=ground["wl"], track=gear["track"], main=gear["main_wheel"] / 2, nose=gear["nose_wheel"] / 2)
    for side, sign in (("left", -1), ("right", 1)):
        main_gear(add, side, sign, sizes)
    nose_gear(add, sizes)
    speed_brake(add)
    for spec in airframe["armament"]:
        if "pod" in spec:
            # The part is a point there when it is not carried: inside the fuselage.
            add("armament_" + spec["id"], gun_pod(spec, body), (5.7, 0, .3), armament=spec["id"])
    cg = airframe["cg"]["reference"]
    lights = [dict(fixture=dict(kind=kind, **more), position=[at[1], at[2], at[0]], axis=axis, switch=switch, source=source)
              for kind, more, at, axis, switch, source in lamps(airframe, sizes)]
    metadata = dict(armament=airframe["armament"][0]["id"], lights=lights, name=airframe["name"], icao_type=airframe["icao_type"], units="metres, radians",
                    axes="x right, y up, z aft", origin="tip of the nose probe", reference_cg=[0, cg["wl"], cg["fs"]],
                    reference_weight_kg=cg["weight"], pilot_eye=airframe["panel"]["attitude"]["eye"],
                    ground_y=ground["wl"], ground_pitch=0.0, controls=airframe["controls"],
                    sources={k: v["title"] for k, v in airframe["sources"].items()})
    return dict(name="t38a", unit_scale=1, metadata=metadata, materials=airframe["livery"]["materials"], parts=parts)
