"""Bf 109 E-3 in metres aft of the leading edge of wing rib 1, right, and up from the thrust line.

The outlines are in airframe.toml, measured from the drawings of R&M 2361. This
file holds the shape between them: cross-sections, glazing, ribs and joints.
"""

import math

from ezfs_blender import geometry as g

AFT, RIGHT, UP = (1, 0, 0), (0, 1, 0), (0, 0, 1)
FORWARD, LEFT, DOWN = (-1, 0, 0), (0, -1, 0), (0, 0, -1)
ORIGIN = (0, 0, 0)
SIDES = (("left", -1), ("right", 1))


def paint(color, mesh):
    return {"material": color, **mesh}


def lathe(color, at, axis, profile, segments=24):
    return paint(color, g.revolve(profile, at, axis, segments))


def rod(color, a, b, radius, segments=10):
    axis = g.sub(b, a)
    return lathe(color, a, axis, [(0, radius), (g.norm(axis), radius)], segments)


def bar(color, a, b, up, width, depth):
    """A straight bar of rectangular section. `up` is about the way its face looks."""
    along = g.unit(g.sub(b, a))
    across = g.unit(g.cross(along, up))
    out = g.cross(across, along)
    corners = [g.add(g.scale(across, u*width/2), g.scale(out, v*depth)) for u, v in ((-1, 0), (1, 0), (1, 1), (-1, 1))]
    return paint(color, g.loft([[g.add(p, c) for c in corners] for p in (a, b)]))


def box(color, x, y, z):
    """A box between two values in each axis."""
    return paint(color, g.loft([[(a, b, c) for b, c in ((y[0], z[0]), (y[1], z[0]), (y[1], z[1]), (y[0], z[1]))] for a in x]))


def slab(color, corners, thickness):
    """A flat plate: its outer corners, and how far it goes behind them."""
    normal = g.unit(g.cross(g.sub(corners[1], corners[0]), g.sub(corners[2], corners[0])))
    return paint(color, g.loft([corners, [g.sub(p, g.scale(normal, thickness)) for p in corners]]))


def symmetric(meshes):
    """Each mesh and its mirror image."""
    out = []
    for mesh in meshes:
        extra = {k: v for k, v in mesh.items() if k not in ("vertices", "faces")}
        out += [mesh, {**extra, **g.mirrored(mesh)}]
    return out


# --- fuselage --------------------------------------------------------------

def hull(airframe):
    """Functions of the fuselage station for each column of the section table, and the canopy's stations."""
    rows = airframe["fuselage"]["sections"]
    names = ("top", "bottom", "width", "middle", "exponent")
    curves = {name: g.fair_curve(tuple((row[0], row[i+1]) for row in rows), .004) for i, name in enumerate(names)}
    return {**curves, "canopy": airframe["canopy"]}


def rounded(body, x, z):
    """Half width at a station and height of the section without the canopy's flat sides."""
    middle = body["middle"](x)
    above = z >= middle
    height = body["top"](x)-middle if above else middle-body["bottom"](x)
    e = body["exponent"](x) if above else 2
    return body["width"](x) * max(0, 1 - min(1, abs(z-middle)/height)**e)**(1/e)


# Half width of the flat roof of the canopy: rae, the front view.
ROOF = .165


def skin_width(body, x, z):
    """Half width of the skin. Behind the canopy its flat sides go over into the round fuselage."""
    c = body["canopy"]
    flat = 1-g.smooth_step(c["rear"], c["rear"]+1.3, x) if x > c["foot"] else 0
    round_ = rounded(body, x, z)
    if flat == 0 or z <= c["sill"]:
        return round_
    top = body["top"](x)
    straight = g.lerp(rounded(body, x, c["sill"]), ROOF, min(1, (z-c["sill"])/(top-c["sill"])))
    return g.lerp(round_, straight, flat)


def deck(body, x):
    """The top of the solid fuselage: the sill along the cockpit, and the slope behind the hood."""
    c = body["canopy"]
    if x < c["foot"]-1e-6 or x > c["rear"]:
        return body["top"](x)
    if x <= c["hood"]:
        return c["sill"]
    return g.lerp(c["sill"], body["top"](c["rear"]), (x-c["hood"])/(c["rear"]-c["hood"]))


def paint_line(body, x):
    """The waterline between the green and the blue."""
    return body["bottom"](x) + g.lerp(.24, .10, g.smooth_step(-1.5, 5.5, x))*(body["top"](x)-body["bottom"](x))


LOWER, SIDE, CROWN = 9, 9, 5


def half_ring(body, x, inset=0, top=None):
    """Points (y, z) of the right half of a section from the keel to the middle of the top."""
    top = deck(body, x) if top is None else top
    bottom, middle, line = body["bottom"](x)+inset, body["middle"](x), paint_line(body, x)
    width = body["width"](x)-inset
    points = []
    # The keel to the paint line, evenly around the section, then up the side.
    low = g.theta_at_height(middle, body["top"](x), bottom, 2, line)
    for i in range(LOWER):
        a = g.lerp(-90, low, i/LOWER)
        points.append(g.superellipse_point(width, middle, body["top"](x), bottom, 2, a))
    full = body["top"](x)
    shoulder = min(top, g.lerp(middle, full, .97))
    # Closer together where the round section turns in.
    for i in range(SIDE+1):
        z = g.lerp(line, shoulder, math.sin(math.pi/2*i/SIDE))
        points.append((max(skin_width(body, x, z)-inset, .004), z))
    edge = points[-1][0]
    for i in range(1, CROWN+1):
        y = edge*(1-i/CROWN)
        z = top if top < full-1e-6 else g.lerp(shoulder, full, math.sqrt(max(0, 1-(y/edge)**2)))
        points.append((y, z))
    return points


def ring(body, x, inset=0, top=None):
    right = half_ring(body, x, inset, top)
    return [(x, y, z) for y, z in right + [(-y, z) for y, z in reversed(right[1:-1])]]


def two_tone(rings, caps=("seam", "seam"), upper="green", lower="blue"):
    """A skin over rings of `half_ring`, with the paint line between its two colours."""
    mesh = g.loft(rings)
    n = len(rings[0])
    half = n//2
    colors = [lower if (i if i < half else n-1-i) < LOWER else upper for i in range(n)]*(len(rings)-1)
    return {**mesh, "face_materials": colors + list(caps)}


COWL_FRONT, SPINNER_BACK = -1.538, -1.553
FIREWALL = .029


def nose(body):
    c = body["canopy"]
    stations = g.subdivide([COWL_FRONT, -1.434, -1.273, -1.043, -.778, -.351, FIREWALL, .501, c["foot"]], .16)
    yield two_tone([ring(body, x, top=body["top"](x)) for x in stations], ("black", "interior"))
    # The joint of the cowling and the firewall.
    joint = [[(x, y*k, z*k) for _, y, z in ring(body, x, top=body["top"](x))] for x, k in
             ((FIREWALL-.006, .99), (FIREWALL-.006, 1.0025), (FIREWALL+.004, 1.0025), (FIREWALL+.004, .99))]
    yield paint("seam", g.loft(joint))


# How far the lining is inside the skin, and the floor over the wing.
LINING, FLOOR = .030, -.19


def tub(body):
    """The skin along the cockpit up to the sill, with its lining: one closed shell, open at the top."""
    c = body["canopy"]
    stations = g.subdivide([c["foot"], c["head"], 1.6, c["hood"]], .13)
    n = LOWER+SIDE+1

    def section(x):
        outer = [p for p in half_ring(body, x)][:n]
        inner = [(max(.01, y-LINING), max(z, FLOOR)) for y, z in outer]
        inner[-1] = (inner[-1][0], outer[-1][1])
        right = [(x, y, z) for y, z in outer]
        left = [(x, -y, z) for y, z in reversed(outer)]
        lining = [(x, -y, z) for y, z in inner] + [(x, y, z) for y, z in reversed(inner)]
        # From the right sill round the keel to the left sill, and back inside.
        return list(reversed(right)) + [p for p in reversed(left)][1:] + list(reversed([(a, b, c2) for a, b, c2 in lining[:n]]))[0:] + lining[:0] + [
            (x, y, z) for y, z in inner[1:]]
    rings = [section(x) for x in stations]
    mesh = g.loft(rings)
    count = len(rings[0])
    outer = 2*n-1

    def color(i):
        if i >= outer-1:
            return "interior"
        k = i if i < n-1 else 2*(n-1)-1-i  # from the sill down to the keel on each side
        return "blue" if n-2-k < LOWER else "green"
    return {**mesh, "face_materials": [color(i) for i in range(count)]*(len(rings)-1) + ["interior", "interior"]}


def tail(body):
    c = body["canopy"]
    stations = g.subdivide([c["hood"], 2.1, 2.25, c["rear"], 2.6, 3.105, 3.796, 4.487, 5.132, 5.57, 5.87, 6.195], .3)
    return two_tone([ring(body, x) for x in stations], ("interior", "green"))


def scoop(body):
    """The oil cooler under the engine: its mouth, and the fairing behind it."""
    def section(x, bottom, width, lift=0):
        top = body["bottom"](x)+.10
        ys = [(-1, 0), (-.97, .7), (-.8, .95), (-.4, 1), (0, 1), (.4, 1), (.8, .95), (.97, .7), (1, 0)]
        return [(x, y*width, g.lerp(top, bottom, t)) for y, t in ys]
    lines = [(-.835, -.520, .200), (-.815, -.575, .235), (-.778, -.603, .250), (-.60, -.606, .262), (-.36, -.585, .262), (-.15, -.545, .255), (.03, -.500, .24)]
    yield paint("blue", g.loft([section(*line) for line in lines]))
    yield paint("black", g.loft([section(x, -.565, .205) for x in (-.842, -.80)]))
    yield bar("blue", (-.846, 0, -.44), (-.846, 0, -.566), FORWARD, .012, .01)


def intake(body):
    """The supercharger's intake on the port side."""
    z = .155
    rows = [(-.19, .075, .085), (-.17, .087, .088), (.05, .087, .088), (.18, .060, .075), (.33, .008, .02)]

    def section(x, out, half):
        y = skin_width(body, x, z)
        return [(x, -y+.03, z-half)] + [(x, -y-out*math.cos(a)**.5 if abs(a) < 1.5 else -y, z+half*math.sin(a)) for a in (math.pi*(i/8-.5) for i in range(9))] + [(x, -y+.03, z+half)]
    yield paint("green", g.loft([section(*row) for row in rows]))
    yield paint("black", g.loft([section(x, .072, .072) for x in (-.194, -.16)]))


def exhausts(body):
    """Six stubs on each side in their slot, with the strip that covers them."""
    meshes = []
    z = -.085
    line = [(x, skin_width(body, x, z), z) for x in g.subdivide([-1.40, -.02], .23)]
    meshes.append(paint("black", g.tube(line, lambda i: g.ellipse(RIGHT, UP, .008, .050, 10))))
    ridge = [(x, y+.012, z+.052) for x, y, _ in line]
    meshes.append(paint("green", g.tube(ridge, lambda i: g.ellipse(RIGHT, UP, .022, .006, 8))))
    for i in range(6):
        x = -1.27+i*.222
        y = skin_width(body, x, z)
        out = g.unit((1, .42, -.08))
        section = lambda k, w=.040, h=.030: g.ellipse(UP, g.unit(g.cross(out, UP)), h*k, w*k, 12)
        base = (x-.03, y-.035, z)
        ends = [(base, 1), (g.add(base, g.scale(out, .125)), .95)]
        meshes.append(paint("exhaust", g.loft([[g.add(p, q) for q in section(k)] for p, k in ends])))
        mouth = g.add(base, g.scale(out, .126))
        meshes.append(paint("black", g.loft([[g.add(g.add(mouth, g.scale(out, d)), q) for q in section(.78)] for d in (-.01, .001)])))
    return symmetric(meshes)


GUNS = (.150, .497, -.74)  # the muzzles of the MG 17 in the cowling: BL, WL, FS


def troughs(body):
    """The slots of the two machine guns in the top of the cowling, the barrels, and the hump behind them."""
    meshes = []
    y, z, muzzle = GUNS

    def crown(x):
        low, high = 0, body["top"](x)
        for _ in range(24):
            mid = (low+high)/2
            low, high = (mid, high) if skin_width(body, x, mid) > y else (low, mid)
        return low
    path = [(x, y, crown(x)+.0015) for x in g.subdivide([-1.17, -.38], .13)]
    widths = [.006] + [.034]*(len(path)-2) + [.028]
    meshes.append(paint("black", g.tube(path, lambda i: g.ellipse(g.unit((0, .85, -.5)), g.unit((0, .5, .85)), widths[i], .003, 8))))
    meshes.append(lathe("metal", (muzzle, y, crown(muzzle)-.002), AFT, [(0, .008), (0, .013), (.12, .013), (.13, .017), (.36, .017)], 12))
    out = symmetric(meshes)
    for x, high, half in ((-.09, .030, .11),):
        rows = [(x+half*math.sin(a), high*math.cos(a)) for a in (math.pi*(i/6-.5) for i in range(7))]
        out.append(paint("green", g.loft([[(s, w*.10, body["top"](s)-.03+(h+.03)*math.sqrt(max(0, 1-w*w*.8))) for w in (-1, -.6, 0, .6, 1)] + [(s, .10, .45), (s, -.10, .45)] for s, h in rows])))
    return out


def mast(body):
    x, top = 2.37, 1.405
    rows = [(-.05, .055, .013), (.15, .040, .010), (1, .016, .005)]
    foot = body["top"](x)
    return paint("green", g.loft([[(x-.01+t*.015+dx*a, dy*b, g.lerp(foot, top, t)) for dx, dy in ((-1, 0), (-.4, .8), (.3, 1), (1, 0), (.3, -1), (-.4, -.8))]
                                  for t, a, b in rows]))


# --- canopy ------------------------------------------------------------------

def canopy(body):
    """The panes, all flat, and their frames. Each is a list of meshes: rae, figures 1 and 4."""
    c = body["canopy"]
    sill, head, hood, rear = c["sill"], c["head"], c["hood"], c["rear"]
    top = c["top"]
    side = lambda x: (x, rounded(body, x, sill)+.004, sill)
    roof = lambda x: (x, ROOF, top)
    foot = (.925, .170, .662)
    brow = (1.085, .135, .838)
    corner = side(c["foot"]+.01)
    # The rear pane ends on the slope behind the hood.
    slope = (rear-.055, ROOF+.008, deck(body, rear-.055)+.004)
    centre = lambda p: (p[0], 0, p[2]+.006)
    panes = [
        [foot, brow, (brow[0], 0, brow[2]), (foot[0], 0, foot[2])],
        [brow, roof(head), centre(roof(head)), (brow[0], 0, brow[2])],
        [corner, side(head), foot],
        [foot, side(head), roof(head), brow],
        [side(head), side(hood), roof(hood), roof(head)],
        [roof(head), roof(hood), centre(roof(hood)), centre(roof(head))],
        [side(hood), slope, roof(rear-.03), roof(hood)],
        [roof(hood), roof(rear-.03), centre(roof(rear-.03)), centre(roof(hood))],
    ]

    def outward(corners):
        """The corners so that the face looks away from the middle of the canopy."""
        normal = g.cross(g.sub(corners[1], corners[0]), g.sub(corners[2], corners[0]))
        away = g.sub(corners[0], (1.55, 0, .55))
        return corners if g.dot(normal, away) > 0 else list(reversed(corners))
    glass = symmetric([slab("glass", outward(p), .006) for p in panes])

    def edge(a, b, width=.022, depth=.012):
        middle = g.lerp3(a, b, .5)
        return bar("green", a, b, g.sub(middle, (middle[0], 0, .62)), width, depth)
    frames = [
        edge(foot, brow, .030), edge(brow, roof(head), .026), edge(corner, foot, .026), edge(foot, side(head), .024),
        edge(corner, side(head), .024),
        edge(side(head), roof(head), .034, .016), edge(side(head), side(hood), .030), edge(roof(head), roof(hood), .026),
        edge(side(hood), roof(hood), .034, .016), edge(side(hood), slope, .030), edge(roof(hood), roof(rear-.03), .026),
        # The joints of the sliding window in the hood.
        edge(g.lerp3(side(head), side(hood), .50), g.lerp3(roof(head), roof(hood), .50), .012, .010),
    ]
    across = lambda p, w: bar("green", (p[0], -p[1], p[2]), p, UP, w, .010)
    return glass + symmetric(frames) + [across(foot, .026), across(brow, .026), across(roof(head), .034), across(roof(hood), .034), across(roof(rear-.03), .030)]


# --- cockpit -----------------------------------------------------------------

PANEL = 1.035


def cockpit(body):
    """What the pilot sees below the sill."""
    c = body["canopy"]

    def arch(x, base, inset):
        rows = [g.lerp(base, body["top"](.88)-inset, math.sin(math.pi/2*i/8)) for i in range(9)]
        right = [(x, max(.002, rounded(body, .88, min(z+inset*.5, body["top"](.88)-1e-4))-inset), z) for z in rows[:-1]] + [(x, .05, rows[-1])]
        return right + [(x, -y, z) for x, y, z in reversed(right)]
    # The deck between the windscreen and the panel.
    yield paint("black", g.loft([arch(x, .40, inset) for x, inset in ((.86, .012), (.95, .016), (PANEL, .030))]))
    # The board that the panel is on, and its feet.
    wide = lambda z: rounded(body, 1.0, z)-LINING-.004
    rows = [.05, .15, .25, .35, .42]
    face = lambda x: [(x, wide(z), z) for z in rows] + [(x, -wide(z), z) for z in reversed(rows)]
    yield paint("black", g.loft([face(PANEL), face(PANEL+.012)]))
    bulkhead = lambda x: [(x, y, z) for y, z in [(wide(z), z) for z in (FLOOR, 0, .15, .30, .44)] + [(-wide(z), z) for z in (.44, .30, .15, 0, FLOOR)]]
    yield paint("interior", g.loft([bulkhead(.90), bulkhead(.915)]))
    # The bucket seat and the armour of the head.
    back = [(1.80, -.05), (1.92, .40)]
    for (x, z), (x1, z1) in zip(back, back[1:]):
        yield paint("interior", g.loft([[(x+dx, s*.21, z) for dx, s in ((0, -1), (0, 1), (.02, 1), (.02, -1))],
                                        [(x1+dx, s*.17, z1) for dx, s in ((0, -1), (0, 1), (.02, 1), (.02, -1))]]))
    yield box("interior", (1.40, 1.81), (-.21, .21), (-.075, -.055))
    yield box("leather", (1.43, 1.79), (-.18, .18), (-.056, -.020))
    for s in (-1, 1):
        yield paint("interior", g.loft([[(x, s*.215+dy, z) for dy, z in ((-.006, -.07), (.006, -.07), (.006, top), (-.006, top))]
                                        for x, top in ((1.40, .0), (1.60, .06), (1.82, .12))]))
        # Pedals and their hanging arms.
        yield box("metal", (1.02, 1.035), (s*.15-.05, s*.15+.05), (-.10, .02))
        yield rod("metal", (1.02, s*.15, .0), (1.0, s*.15, .30), .009, 8)
    # The stick, bent to the left at the top.
    yield rod("metal", (1.38, 0, FLOOR), (1.36, 0, .10), .014)
    yield lathe("black", (1.36, 0, .10), (-.05, -.12, 1), [(0, .017), (.03, .021), (.07, .018), (.12, .022), (.14, .016), (.145, 0)], 12)
    # On the left: the throttle, and the two handwheels side by side, for the tailplane and the flaps.
    yield box("interior", (1.12, 1.42), (-.345, -.30), (.22, .30))
    yield rod("steel", (1.22, -.30, .27), (1.18, -.285, .39), .006, 8)
    yield lathe("black", (1.18, -.300, .395), RIGHT, [(0, 0), (.002, .016), (.03, .016), (.032, 0)], 10)
    for y in (-.335, -.300):
        rim = [(1.62+.13*math.cos(a), y, .03+.13*math.sin(a)) for a in (math.tau*i/20 for i in range(20))]
        inner = [g.lerp3(p, (1.62, y, .03), .13) for p in rim]
        shell = [[(x, y+d, z) for x, y, z in path] for path, d in ((rim, -.009), (inner, -.009), (inner, .009), (rim, .009), (rim, -.009))]
        yield paint("black", g.loft(shell, cap_start=False, cap_end=False))
        for i in range(3):
            a = math.tau*i/3
            yield rod("metal", (1.62, y, .03), (1.62+.115*math.cos(a), y, .03+.115*math.sin(a)), .006, 6)


SIGHT = (1.13, 0, .72)
GLASS = (.066, .082)  # width, and height along the pane


def gunsight():
    """The Revi C/12: its body and lens on the panel's edge, and the rim of the glass. No reticle here."""
    x, _, z = SIGHT
    yield box("black", (x-.055, x+.045), (-.034, .034), (z-.115, z-.068))
    yield lathe("black", (x-.005, 0, z-.070), UP, [(0, .031), (.014, .031), (.016, .027), (.010, .024)], 18)
    yield rod("black", (x-.02, 0, z-.115), (PANEL-.01, 0, .56), .014)
    yield lathe("black", (x-.055, 0, z-.090), FORWARD, [(0, .024), (.045, .020), (.05, 0)], 14)
    across, up = RIGHT, g.unit((1, 0, 1))
    w, h = GLASS[0]/2, GLASS[1]/2
    corners = [g.add(SIGHT, g.add(g.scale(across, u*w), g.scale(up, v*h))) for u, v in ((-1, -1), (1, -1), (1, 1), (-1, 1))]
    # Only the foot of the pane has a holder. Its other edges are cut glass.
    yield bar("black", corners[0], corners[1], g.unit((-1, 0, 1)), .010, .008)
    for s in (-1, 1):
        foot = g.add(SIGHT, g.add((0, s*(w+.003), 0), g.scale(up, -h)))
        yield bar("black", foot, g.add(foot, g.scale(up, .030)), g.unit((-1, 0, 1)), .005, .008)


def gunsight_glass():
    """The pane, for a view from outside. The renderer draws it for the pilot."""
    up = g.unit((1, 0, 1))
    w, h = GLASS[0]/2, GLASS[1]/2
    yield slab("glass", [g.add(SIGHT, g.add((0, u*w, 0), g.scale(up, v*h))) for u, v in ((-1, -1), (-1, 1), (1, 1), (1, -1))], .003)


# --- propeller ---------------------------------------------------------------

def propeller(spec):
    hub = spec["hub"]
    x = lambda fs: fs-hub[0]
    parts = [lathe("green", hub, AFT, [(x(-1.918), 0), (x(-1.915), .045), (x(-1.905), .078), (x(-1.88), .108), (x(-1.82), .163),
                                       (x(-1.75), .214), (x(-1.68), .255), (x(-1.61), .288), (x(SPINNER_BACK), .310), (x(SPINNER_BACK), .20)], 32)]
    radius = spec["diameter"]/2
    chords = g.smooth_curve(spec["blade"])
    for i in range(spec["blades"]):
        a = i*math.tau/spec["blades"]
        span, tangent = (0, math.sin(a), math.cos(a)), (0, math.cos(a), -math.sin(a))
        parts.append(lathe("steel", hub, span, [(.17, .068), (.235, .068), (.245, .060), (.30, .056)], 14))
        stations = []
        for r in [.17, .22, .28, .36, .47, .6, .72, .83, .91, .95, .975, .99, 1]:
            tip = math.sqrt(max(.03, 1-(max(0, r-.93)/.0702)**2))
            chord = chords(min(r, .95))*tip
            turn = math.atan2(spec["pitch"], math.tau*r*radius)+math.radians(spec["turn"])
            direction = g.rotate(tangent, span, turn)
            thick = g.polyline([(.17, .42), (.28, .22), (.5, .11), (.75, .08), (1, .06)], r)
            stations.append(dict(le=g.add(hub, g.sub(g.scale(span, radius*r), g.scale(direction, radius*chord*.45))),
                                 chord=radius*chord, chord_dir=direction, up=g.cross(span, direction), section=g.naca4(.02, .4, thick)))
        parts.append(paint("blade", g.surface(stations, chordwise=8)))
    return parts


# --- lifting surfaces --------------------------------------------------------

# rae, the plan and the side view: span coordinate, leading edge and trailing edge.
OUTLINE = {
    "wing": [(4.72, .286, 1.359), (4.80, .300, 1.336), (4.86, .335, 1.300), (4.90, .385, 1.245), (4.925, .455, 1.165), (4.935, .56, 1.05)],
    "stabilizer": [(1.28, 5.714, 6.344), (1.36, 5.742, 6.322), (1.43, 5.790, 6.275), (1.475, 5.855, 6.205), (1.50, 5.96, 6.10)],
    "fin": [(.315, 5.55, 6.30), (.36, 5.50, 6.50), (.415, 5.42, 6.71), (.50, 5.30, 6.80), (.576, 5.20, 6.861), (.66, 5.215, 6.850),
            (.80, 5.330, 6.822), (1.00, 5.500, 6.767), (1.12, 5.600, 6.712), (1.22, 5.678, 6.645), (1.31, 5.750, 6.548), (1.40, 5.806, 6.415),
            (1.46, 5.836, 6.295), (1.49, 5.872, 6.190), (1.50, 5.95, 6.08)],
}
CHORDWISE = 12


def surface_shape(spec):
    """The section of a surface at a span coordinate."""
    vertical = spec["span_axis"] == "wl"
    axis = 2 if vertical else 1
    rows = spec["stations"]
    outline = OUTLINE[spec["name"]]
    if vertical:
        edges = outline
    else:
        edges = [(r[axis], r[0], r[0]+r[3]) for r in rows if r[axis] < outline[0][0]] + outline
    lead, trail = (lambda s, k=k: g.polyline([(e[0], e[k]) for e in edges], s) for k in (1, 2))
    height = lambda s: g.polyline([(r[axis], r[2]) for r in rows], s)
    setting = math.radians(rows[0][4])
    wing = spec["name"] == "wing"

    def at(s, x0=0, x1=1):
        chord = trail(s)-lead(s)
        if wing:
            section = g.naca4(.02, .3, g.lerp(.148, .105, min(1, s/4.935)))
        else:
            section = g.naca4(0, .4, .095) if not vertical else g.naca4(.012, .4, .09)
        left = -.45*chord*math.sin(setting) if vertical else 0
        return dict(le=(lead(s), left, s) if vertical else (lead(s), s, height(s)), chord=chord,
                    chord_dir=g.rotate(AFT, UP if vertical else RIGHT, setting),
                    up=LEFT if vertical else UP, section=section, x0=x0, x1=x1)
    return at, [e[0] for e in edges]


def on_section(st, x, side, off=0):
    """Point on a section at a chord fraction. Side 0 is the upper skin and 1 the lower."""
    z = st["section"][side](x)*st["chord"] + (off if side == 0 else -off)
    return g.add(st["le"], g.add(g.scale(st["chord_dir"], x*st["chord"]), g.scale(st["up"], z)))


def middle_of(st, x):
    return g.lerp3(on_section(st, x, 0), on_section(st, x, 1), .5)


# The national mark on each side of each wing: a red field across the chord with the white cross.
FIELD = (3.32, 4.42)


class Skin:
    """Parts of one half of a surface, cut by span coordinates and chord fractions."""

    def __init__(self, spec, sign):
        self.at, self.marks = surface_shape(spec)
        self.sign = sign
        self.step = .45 if spec["name"] == "wing" else .4
        self.field = FIELD if spec["name"] == "wing" else None
        self.colors = ("red", "red") if spec["name"] == "fin" else ("green", "blue")

    def __call__(self, lo, hi, x0, x1, color=None, chordwise=CHORDWISE, inset=0):
        cuts = [lo] + [m for m in (self.field or ()) if lo+1e-6 < m < hi-1e-6 and color is None] + [hi]
        out = []
        for a, b in zip(cuts, cuts[1:]):
            red = self.field and self.field[0]-1e-6 <= a and b <= self.field[1]+1e-6
            upper, lower = (color, color) if color else ("red", "red") if red else self.colors
            inside = [a] + [m for m in self.marks if a+1e-6 < m < b-1e-6] + [b]
            stations = [self.at(s, x0(s), x1(s)) for s in g.subdivide(inside, self.step)]
            if inset:
                for st in stations:
                    top, bottom = st["section"]
                    k = inset/st["chord"]
                    st["section"] = (lambda x, f=top, k=k: f(x)-k, lambda x, f=bottom, k=k: f(x)+k)
            mesh = g.surface(stations, chordwise=chordwise)
            n = len(mesh["vertices"])//len(stations)
            band = [upper if i < chordwise else lower for i in range(n)]*(len(stations)-1)
            mesh = mesh if self.sign == 1 else g.mirrored(mesh)
            out.append({**mesh, "face_materials": band + ["seam", "seam"]})
        return out

    def hinge(self, a, b):
        """The pivot and the axis from the root to the tip of a line between two points."""
        a, b = ((x, self.sign*y, z) for x, y, z in (a, b))
        return a, g.unit(g.scale(g.sub(b, a), self.sign))


GAP, EDGE = .008, .006
ZERO, ONE = (lambda s: 0), (lambda s: 1)
SLAT, SLAT_CHORD = (2.53, 4.78), .12


def wing(add, spec, sign, side):
    skin = Skin(spec, sign)
    at = skin.at
    flap, aileron = (next(c for c in spec["controls"] if c["part"] == p) for p in ("flap_right", "aileron_right"))
    root, tip = .34, spec["stations"][-1][1]
    fixed = []

    def nose(lo, hi, x1):
        """The fixed part ahead of x1, with the bed of the slat where there is one."""
        for a, b in ((lo, min(hi, SLAT[0])), (max(lo, SLAT[0]), min(hi, SLAT[1])), (max(lo, SLAT[1]), hi)):
            if b <= a+1e-6:
                continue
            if SLAT[0]-1e-6 <= a and b <= SLAT[1]+1e-6:
                fixed.extend(skin(a, b, lambda s: .035, lambda s: SLAT_CHORD+.01, "metal", 4, inset=.007))
                fixed.extend(skin(a, b, lambda s: SLAT_CHORD+.003, x1))
            else:
                fixed.extend(skin(a, b, ZERO, x1))
    done = root
    for control in (flap, aileron):
        lo, hi = control["from"], control["to"]
        f = 1-control["chord_fraction"][0]
        nose(done, lo, ONE) if lo > done+1e-6 else None
        done = hi
        gap = lambda s, f=f: f-GAP/at(s)["chord"]
        nose(lo, hi, gap)
        fixed += skin(lo, hi, gap, lambda s, f=f: f+.03, "seam", 1, inset=.022)
        first, last = lo+EDGE, hi-EDGE
        moving = skin(first, last, lambda s, f=f: f, ONE)
        # The hinge is below the skin: both open a slot.
        a, b = (on_section(at(s), f+.01, 1) for s in (lo, hi))
        pivot, axis = skin.hinge(a, b)
        if control is flap:
            add("flap_"+side, moving, pivot, axis)
        else:
            add("aileron_droop_"+side, [rod("metal", pivot, g.add(pivot, g.scale(axis, .02)), .004, 6)], pivot, axis)
            add("aileron_"+side, moving, pivot, axis, parent="aileron_droop_"+side)
    nose(done, tip, ONE)
    for a, b in ((SLAT[0]+.004, SLAT[1]-.004),):
        add("slat_"+side, skin(a, b, ZERO, lambda s: SLAT_CHORD, chordwise=8), at(SLAT[0])["le"][:1]+(sign*SLAT[0],)+at(SLAT[0])["le"][2:], g.unit((-1, 0, -.36)))
    fixed += radiator(add, skin, side) + wells(at, sign) + field_cross(at, sign)
    if sign == -1:
        x, y, z = on_section(at(4.30), .02, 1)
        fixed.append(rod("metal", (x-.33, -y, z-.02), (x+.05, -y, z-.02), .010, 8))
        fixed.append(rod("metal", (x+.02, -y, z-.02), (x+.02, -y, z+.02), .010, 8))
    return fixed


def radiator(add, skin, side):
    """The radiator's duct under the wing. Its exit flap is drawn shut, which leaves a quarter open."""
    at, sign = skin.at, skin.sign
    inside, outside = .60, 1.17

    def section(x, depth, shrink=0):
        points = []
        for y in (inside+shrink, inside+.02+shrink, outside-.02-shrink, outside-shrink):
            st = at(y)
            z = on_section(st, (x-st["le"][0])/st["chord"], 1)[2]
            edge = y in (inside+shrink, outside-shrink)
            points.append((x, sign*y, z-(depth-.02 if edge and depth > .03 else depth)))
        a, b = points[0], points[-1]
        return [(x, a[1], a[2]+depth+.03)] + points + [(x, b[1], b[2]+depth+.03)]
    rows = [(1.00, .045), (1.015, .085), (1.06, .118), (1.20, .135), (1.42, .135), (1.52, .125)]
    out = [paint("blue", g.loft([section(*row) for row in rows]))]
    out.append(paint("black", g.loft([section(x, .078, .025) for x in (.994, 1.05)])))
    out.append(paint("black", g.loft([section(x, .110, .03) for x in (1.50, 1.527)])))
    for y in (.74, .885, 1.03):
        st = at(y)
        z = on_section(st, (1.0-st["le"][0])/st["chord"], 1)[2]
        out.append(box("metal", (.990, 1.02), tuple(sorted((sign*(y-.004), sign*(y+.004)))), (z-.080, z)))
    flap = [(1.52, sign*y, on_section(at(y), (1.52-at(y)["le"][0])/at(y)["chord"], 1)[2]-.118) for y in (inside+.01, outside-.01)]
    end = [(x+.20, y, z-.045) for x, y, z in flap]
    corners = [flap[0], flap[1], end[1], end[0]]
    leaf = slab("blue", corners if sign == 1 else list(reversed(corners)), .010)
    add("radiator_flap_"+side, [leaf], *skin.hinge(*((x, sign*y, z) for x, y, z in flap)))
    return out


def wells(at, sign):
    """The open wells of the wheels: dark, on the lower skin."""
    pivot, axle, axis, angle = gear_motion(sign)
    x, y, _ = g.rotate_about(axle, pivot, axis, angle)
    y = abs(y)
    out = []

    def patch(points):
        vertices = []
        for d in (.0015, -.012):
            for px, py in points:
                st = at(py)
                q = on_section(st, (px-st["le"][0])/st["chord"], 1, d)
                vertices.append((q[0], sign*q[1], q[2]))
        n = len(points)
        faces = [tuple(range(n)), tuple(reversed(range(n, 2*n)))] + [(i, i+n, (i+1) % n+n, (i+1) % n) for i in range(n)]
        return paint("black", dict(vertices=vertices, faces=faces))
    out.append(patch([(x+.35*math.cos(a), y+.35*math.sin(a)) for a in (math.tau*i/24 for i in range(24))]))
    root = (pivot[0], abs(pivot[1])+.02)
    u = g.unit((x-root[0], y-root[1], 0))
    w = (-u[1]*.075, u[0]*.075)
    mid = (x-u[0]*.30, y-u[1]*.30)
    out.append(patch([(root[0]+w[0], root[1]+w[1]), (mid[0]+w[0], mid[1]+w[1]), (mid[0]-w[0], mid[1]-w[1]), (root[0]-w[0], root[1]-w[1])]))
    return out


def cross_shape(arm):
    """The five squares of the Swiss cross: each arm is a sixth longer than it is wide."""
    w = arm*6/20*1.0
    return [((-w, w), (-w, w)), ((w, arm), (-w, w)), ((-arm, -w), (-w, w)), ((-w, w), (w, arm)), ((-w, w), (-arm, -w))]


def field_cross(at, sign):
    """The white crosses on the red fields, above and below, just off the skin."""
    middle, out = sum(FIELD)/2, []
    for face in (0, 1):
        for us, vs in cross_shape(.40):
            n = 4
            rows = []
            for i in range(n+1):
                y = middle+g.lerp(*us, i/n)
                st = at(y)
                line = [on_section(st, .47+g.lerp(*vs, j/n)/st["chord"], face, .0015) for j in range(n+1)]
                under = [on_section(st, .47+g.lerp(*vs, j/n)/st["chord"], face, -.004) for j in range(n+1)]
                rows.append([(x, sign*b, z) for x, b, z in line+list(reversed(under))])
            out.append(paint("white", g.loft(rows)))
    # The ailerons turn under the rear ends of the crosses: they stop at the hinge.
    return out


def fin(add, spec):
    skin = Skin(spec, 1)
    at = skin.at
    # The hinge line, and the edge of the balance horn above it.
    split = lambda s: g.polyline([(1.20, 6.215), (1.42, 5.900), (1.45, 5.70)], s)
    fraction = lambda s: min(1, max(0, (split(s)-at(s)["le"][0])/at(s)["chord"]))
    root, tip = .315, 1.50
    top = 1.42
    fixed = skin(root, top, ZERO, lambda s: fraction(s)-GAP/at(s)["chord"])
    fixed += skin(root, 1.20, lambda s: fraction(s)-GAP/at(s)["chord"], lambda s: fraction(s)+.02, "seam", 1, inset=.012)
    moving = skin(root+.004, top, fraction, ONE) + skin(top, tip, ZERO, ONE)
    a, b = (middle_of(at(s), fraction(s)) for s in (root, 1.20))
    moving += rudder_cross(at)
    add("rudder", moving, a, g.unit(g.scale(g.sub(b, a), -1)))
    return fixed


def rudder_cross(at):
    out = []
    cx, cz = 6.47, .86
    for face in (0, 1):
        for us, vs in cross_shape(.185):
            rows = []
            for i in range(4):
                z = cz+g.lerp(*vs, i/3)
                st = at(z)
                place = lambda j, off: on_section(st, (cx+g.lerp(*us, j/3)-st["le"][0])/st["chord"], face, off)
                rows.append([place(j, .0025) for j in range(4)] + [place(j, -.003) for j in reversed(range(4))])
            out.append(paint("white", g.loft(rows)))
    return out


def tailplane(add, spec, sign, side):
    skin = Skin(spec, sign)
    at = skin.at
    split = lambda s: g.polyline([(1.22, 6.09), (1.47, 5.87)], s)
    fraction = lambda s: min(1, max(0, (split(s)-at(s)["le"][0])/at(s)["chord"]))
    # Cut away beside the rudder.
    end = lambda s: g.lerp(min(1, fraction(s)+.05), 1, min(1, max(0, (s-.075)/.215)))
    root, tip, top = .035, 1.50, 1.47
    before = lambda s: fraction(s)-GAP/at(s)["chord"]
    fixed = skin(root, top, ZERO, before)
    moving = skin(.075, .29, fraction, end) + skin(.29, top, fraction, ONE) + skin(top, tip, ZERO, ONE)
    a, b = (middle_of(at(s), fraction(s)) for s in (root, 1.22))
    pivot, axis = skin.hinge((6.02, 0, a[2]), (6.02, 1, a[2]))
    add("stabilizer_"+side, fixed, pivot, axis)
    add("elevator_"+side, moving, *skin.hinge(a, b), parent="stabilizer_"+side)


def braces(body):
    """The strut under each half of the tailplane."""
    foot = (5.55, skin_width(body, 5.55, .24)-.01, .24)
    head = (5.76, .67, .775)

    def section(p):
        return [g.add(p, d) for d in ((-.035, 0, 0), (-.012, .006, .006), (.035, 0, 0), (-.012, -.006, -.006))]
    return symmetric([paint("green", g.loft([section(foot), section(head)]))])


# --- lettering ---------------------------------------------------------------

# Strokes of the characters on a grid of 3 by 5, from the bottom left.
GLYPHS = {
    "J": [(0, 1), (.4, 0), (1.6, 0), (2, 1), (2, 5), (.8, 5)],
    "-": [(.1, 2.5), (1.4, 2.5)],
    "3": [(0, 5), (2, 5), (.9, 3), (1.6, 3), (2, 2.2), (2, .8), (1.5, 0), (.5, 0), (0, .7)],
    "4": [(1.5, 0), (1.5, 5), (0, 1.5), (2.2, 1.5)],
    "7": [(0, 5), (2, 5), (.7, 0)],
}


def lettering(body, text, start, base, height):
    """White characters on both sides of the fuselage, which read from the front on the port side and to it on the other."""
    size = height/5
    advance = [(2.95 if ch != "-" else 2.2) for ch in text]
    total = sum(advance)*size
    out = []
    for sign in (-1, 1):
        u = 0
        for ch, step in zip(text, advance):
            for (a, b), (c, d) in zip(GLYPHS[ch], GLYPHS[ch][1:]):
                length = math.hypot(c-a, d-b)
                du, dv = (c-a)/length, (d-b)/length
                n = max(2, round(length))
                rows = []
                for i in range(n+1):
                    k = g.lerp(-.38, length+.38, i/n)
                    rim = []
                    for off in (.0025, -.004):
                        line = []
                        for w in (-.42, .42):
                            pu, pv = a+du*k-dv*w, b+dv*k+du*w
                            along = (u+pu)*size
                            x = start+along if sign == -1 else start+total-along
                            z = base+pv*size
                            line.append((x, sign*(skin_width(body, x, z)+off), z))
                        rim += line if off > 0 else list(reversed(line))
                    rows.append(rim)
                out.append(paint("white", g.loft(rows)))
            u += step
    return out


# --- landing gear ------------------------------------------------------------

AXLE = (.069, .9875, -1.336)
PIVOT = (.225, .455, -.455)
WHEEL, TYRE = .325, .075


def gear_motion(sign):
    """The pivot and the axle of a main leg, the axis it folds about, and by how much: outward, and flat into the wing."""
    pivot, axle = PIVOT, AXLE
    down = g.unit(g.sub(axle, pivot))
    # The leg lies along the wing, a little aft, and the wheel in the plane of the wing.
    up = g.unit((.30, 1, .1145))
    flat = g.unit(g.cross(up, g.cross((.02, .1145, -1), up)))
    spin = g.unit(g.sub(LEFT, g.scale(down, g.dot(LEFT, down))))
    a = [down, spin, g.cross(down, spin)]
    b = [up, flat, g.cross(up, flat)]
    turn = [[sum(b[k][i]*a[k][j] for k in range(3)) for j in range(3)] for i in range(3)]
    angle = math.acos(max(-1, min(1, (turn[0][0]+turn[1][1]+turn[2][2]-1)/2)))
    axis = g.unit((turn[2][1]-turn[1][2], turn[0][2]-turn[2][0], turn[1][0]-turn[0][1]))
    if sign == 1:
        return pivot, axle, axis, angle
    flip = lambda p: (p[0], -p[1], p[2])
    # A mirrored turn goes the other way about the mirrored axis.
    return flip(pivot), flip(axle), g.scale(flip(axis), -1), angle


def wheel_meshes(axle, axis, radius, width):
    """A tyre with a round shoulder and a spoked hub. Width is half the tyre."""
    tyre = [(-.80, .60), (-.97, .70), (-1, .80), (-.88, .91), (-.55, .985), (-.2, 1),
            (.2, 1), (.55, .985), (.88, .91), (1, .80), (.97, .70), (.80, .60)]
    face = [(.98, 0), (.98, .10), (.80, .14), (.50, .20), (.42, .48), (.62, .54), (.84, .59), (.78, .61)]
    hub = [(-u, r) for u, r in face] + list(reversed(face))
    out = [lathe(color, axle, axis, [(u*width, v*radius) for u, v in profile], segments)
           for color, profile, segments in (("black", tyre, 28), ("metal", hub, 20))]
    u, v = g.perpendicular(g.unit(axis))
    for side in (-1, 1):
        for i in range(6):
            a = math.tau*i/6
            out_ = g.add(g.scale(u, math.cos(a)), g.scale(v, math.sin(a)))
            foot = g.add(axle, g.scale(g.unit(axis), side*.62*width))
            out.append(rod("metal", g.add(foot, g.scale(out_, .10*radius)), g.add(foot, g.scale(out_, .56*radius)), .011, 6))
    return out


def main_gear(add, side, sign):
    pivot, axle, axis, _ = gear_motion(sign)
    down = g.unit(g.sub(axle, pivot))
    # The leg stands beside the wheel, on the inside.
    foot = g.add(axle, (0, -sign*.115, 0))
    along = lambda t: g.lerp3(pivot, foot, t)
    leg = [rod("green", along(-.02), along(.60), .040, 14), rod("steel", along(.58), along(.93), .030, 14),
           rod("steel", along(.90), along(1.0), .036, 12), rod("steel", foot, axle, .024, 10),
           rod("metal", g.add(along(.12), (.10, 0, 0)), along(.34), .014, 8)]
    # The torque links behind the leg, and the brake pipe's side is left out.
    knee = g.add(along(.76), (.105, 0, 0))
    leg += [rod("green", g.add(along(.60), (.03, 0, 0)), knee, .011, 8), rod("green", knee, g.add(along(.90), (.03, 0, 0)), .011, 8)]
    # The cover on the outside of the leg.
    out = g.unit(g.sub((0, sign, 0), g.scale(down, g.dot((0, sign, 0), down))))
    back = g.cross(down, out) if g.cross(down, out)[0] > 0 else g.cross(out, down)
    rows = []
    for t, front, rear in ((.05, -.060, .085), (.30, -.075, .115), (.62, -.075, .135), (.80, -.062, .120)):
        face = [g.add(g.add(along(t), g.scale(out, .046+.012*bend)), g.scale(back, w)) for w, bend in ((front, 0), (0, 1), (rear, .3))]
        rows.append(face + [g.sub(p, g.scale(out, .006)) for p in reversed(face)])
    leg.append(paint("blue", g.loft(rows)))
    add("main_gear_"+side, leg, pivot, axis)
    add("main_wheel_"+side, wheel_meshes(axle, RIGHT, WHEEL, TYRE), axle, LEFT, parent="main_gear_"+side)


TAIL_AXLE = (5.904, 0, .005)


def tail_leg():
    top = (5.735, 0, .20)
    elbow = (5.775, 0, .055)
    yield rod("green", top, elbow, .024)
    for y in (-.062, .062):
        yield rod("green", (elbow[0]-.01, y*.4, elbow[2]+.03), (TAIL_AXLE[0], y, TAIL_AXLE[2]), .012, 8)
    yield rod("steel", (TAIL_AXLE[0], -.066, TAIL_AXLE[2]), (TAIL_AXLE[0], .066, TAIL_AXLE[2]), .012, 8)


# --- the aircraft ------------------------------------------------------------

def wing_guns(shape):
    """The barrels of the two MG FF in the leading edge."""
    at, _ = shape
    out = []
    for sign in (-1, 1):
        y, z, muzzle = CANNON
        x = at(y)["le"][0]
        out.append(lathe("metal", (muzzle, sign*y, z), AFT, [(.03, .011), (0, .012), (0, .019), (.10, .019), (.11, .024), (x-muzzle+.06, .024)], 14))
        out.append(lathe("green", (x-.05, sign*y, z), AFT, [(0, .026), (.02, .036), (.12, .050)], 16))
        out.append(lathe("black", (muzzle+.004, sign*y, z), AFT, [(0, .0118), (.01, .0118)], 12))
        # The blister of the drum under the wing.
        low = on_section(at(y), .50, 1)
        rows = [(-.27, .01), (-.22, .035), (-.12, .058), (0, .062), (.12, .050), (.24, .025), (.30, .005)]
        out.append(paint("blue", g.loft([[(low[0]+dx, sign*y+w*.13*math.sqrt(d/.062), low[2]+.02-(d+.02)*(1-w*w)**.5) for w in (-1, -.8, -.4, 0, .4, .8, 1)] for dx, d in rows])))
    return out


CANNON = (2.27, -.215, -.21)  # the muzzles of the MG FF: BL, WL, FS


def build(airframe):
    parts = []

    def add(name, meshes, pivot=ORIGIN, axis=None, parent=None, **more):
        joint = {**airframe["parts"][name], "axis": axis} if axis else None
        parts.append(dict(name=name, meshes=list(meshes), pivot=pivot, articulation=joint, parent=parent, **more))

    body = hull(airframe)
    surfaces = {s["name"]: s for s in airframe["aero"]["surface"]}
    fixed = [*nose(body), tub(body), tail(body), *scoop(body), *intake(body), *exhausts(body), *troughs(body), mast(body),
             *braces(body), *tail_leg(), *cockpit(body), *lettering(body, "J-347", 3.02, .07, .42)]
    add("fuselage", fixed)
    add("cabin_top", canopy(body), parent="fuselage", outside_only=True)
    add("gunsight", gunsight(), parent="fuselage")
    add("gunsight_glass", gunsight_glass(), parent="gunsight", outside_only=True)
    add("propeller", propeller(airframe["aero"]["propeller"]), tuple(airframe["aero"]["propeller"]["hub"]), FORWARD)
    for side, sign in SIDES:
        add("wing_"+side, wing(add, surfaces["wing"], sign, side))
        tailplane(add, surfaces["stabilizer"], sign, side)
        main_gear(add, side, sign)
    add("fin", fin(add, surfaces["fin"]))
    add("tail_wheel", wheel_meshes(TAIL_AXLE, RIGHT, .145, .050), TAIL_AXLE, LEFT)
    add("armament_guns", wing_guns(surface_shape(surfaces["wing"])), (1.0, 0, 0), armament="guns")

    ground = airframe["checks"]["ground"]
    pitch = math.radians(ground["pitch"])
    cg, eye = airframe["cg"]["reference"], airframe["cabin"]["pilot_eye"]
    lights = [dict(fixture=dict(kind="position", side=side), position=at, axis=[0, 0, -1], switch="exterior", source="estimated wing tips and tail")
              for side, at in (("left", [-4.93, .13, .70]), ("right", [4.93, .13, .70]), ("aft", [0, .58, 6.855]))]
    metadata = dict(armament="guns", lights=lights, name=airframe["name"], icao_type=airframe["icao_type"],
                    units="metres, radians", axes="x right, y up, z aft",
                    origin="leading edge of wing rib 1, on the thrust line", reference_cg=[0, cg["wl"], cg["fs"]],
                    reference_weight_kg=cg["weight"], pilot_eye=[eye["bl"], eye["wl"], eye["fs"]],
                    ground_y=ground["wl"]-ground["fs"]*math.tan(pitch), ground_pitch=pitch,
                    controls=airframe["controls"], sources={k: v["title"] for k, v in airframe["sources"].items()})
    return dict(name="bf109", unit_scale=1, metadata=metadata, materials=airframe["livery"]["materials"], parts=parts)
