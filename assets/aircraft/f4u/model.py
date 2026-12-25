"""F4U-1D in metres aft, right and up from the propeller hub.

The outlines are in airframe.toml, measured from the Navy three-view. This
file holds the shape between them: cross-sections, glazing, ribs and joints.
"""

import math

from ezfs_blender import geometry as g

AFT = (1, 0, 0)
RIGHT = (0, 1, 0)
UP = (0, 0, 1)
DOWN = (0, 0, -1)
LEFT = (0, -1, 0)
ORIGIN = (0, 0, 0)


def paint(color, mesh):
    return {"material": color, **mesh}


def lathe(color, at, axis, profile, segments=32):
    return paint(color, g.revolve(profile, at, axis, segments))


def rod(color, a, b, radius):
    axis = g.sub(b, a)
    return lathe(color, a, axis, [(0, radius), (g.norm(axis), radius)], 12)


# --- fuselage --------------------------------------------------------------

def hull(airframe):
    """Functions of the fuselage station for each column of the section table."""
    rows = airframe["fuselage"]["sections"]
    names = ("top", "bottom", "width", "middle", "exponent")
    return {name: g.smooth_curve([(row[0], row[i+1]) for row in rows]) for i, name in enumerate(names)}


def hull_width(body, x, z):
    """Half width of the skin at a station and height."""
    middle = body["middle"](x)
    top = z >= middle
    height = body["top"](x)-middle if top else middle-body["bottom"](x)
    e = body["exponent"](x) if top else 2
    return body["width"](x) * max(0, 1 - min(1, abs(z-middle)/height)**e)**(1/e)


def hull_crown(body, x, y):
    """Height of the skin above the middle at a station and butt line."""
    middle, e = body["middle"](x), body["exponent"](x)
    return middle + (body["top"](x)-middle) * max(0, 1 - min(1, abs(y)/body["width"](x))**e)**(1/e)


# Lower edge of the glazing. The windscreen sweeps down to the bow at 4.13 m.
SILL = g.smooth_curve([(1.2, .30), (3.3, .62), (3.60, .815), (3.70, .765), (3.85, .725), (4.08, .69),
                       (4.18, .67), (4.60, .71), (4.86, .77), (5.1, .74), (6.5, .60), (8, .45), (9.74, .32)])


STATIONS = g.subdivide([1.20, 1.74, 2.49, 3.25, 3.56, 3.60, 3.85, 4.09, 4.16, 4.32, 4.60, 4.83, 4.95,
                        5.27, 5.77, 6.53, 7.35, 8.04, 8.79, 9.30, 9.55, 9.64, 9.69, 9.72, 9.74], .4)


def fuselage_skin(body):
    """One skin from the firewall to the tail cone. The hood follows its crown line."""
    stations = STATIONS
    lower, side, upper = 10, 5, 10
    rings = []
    for x in stations:
        middle, top, bottom = (body[k](x) for k in ("middle", "top", "bottom"))
        e, w = body["exponent"](x), body["width"](x)
        sill = min(max(SILL(x), middle+.1*(top-middle)), middle+.97*(top-middle))
        edge = g.theta_at_height(middle, top, bottom, e, sill)
        angles = ([-90+90*i/lower for i in range(lower)] + [edge*i/side for i in range(side)]
                  + [edge+(90-edge)*i/upper for i in range(upper+1)])
        right = [g.superellipse_point(w, middle, top, bottom, e if a >= 0 else 2, a) for a in angles]
        rings.append([(x, y, z) for y, z in right + [(-y, z) for y, z in reversed(right[1:-1])]])
    mesh = g.loft(rings)
    n, half = len(rings[0]), lower+side+upper
    colors = []
    for a, b in zip(stations, stations[1:]):
        x = (a+b)/2
        glazed = 3.60 < x < 4.09 or 4.16 < x < 4.83
        for i in range(n):
            band = i if i < half else n-1-i
            colors.append("glass" if glazed and band >= lower+side else "navy")
    del mesh["faces"][len(colors):]
    # Close both ends for the outward normals.
    mesh["faces"] += [tuple(reversed(range(n))), tuple(range(len(mesh["vertices"])-n, len(mesh["vertices"])))]
    return {**mesh, "face_materials": colors + ["black", "navy"]}


def frame(body, points, width=.014):
    """A flat strip on the glazing through points of station and butt line."""
    path = [(x, y, hull_crown(body, x, y)+.001) for x, y in points]
    return paint("navy", g.tube(path, lambda i: g.ellipse(RIGHT, UP, width, .006, 8)))


def glazing_frames(body):
    for sign in (-1, 1):
        # The flat front pane stands between these two posts. They converge at the top.
        yield frame(body, [(x, sign*g.lerp(.23, .09, (x-3.63)/.47))
                           for x in (3.63+.047*i for i in range(11))])
        # Lower rail of the windscreen and the sliding hood.
        rail = [(x, sign*(hull_width(body, x, SILL(x))+.002), SILL(x)) for x in
                [3.62, 3.66, 3.70, 3.78, 3.86, 3.95, 4.05, 4.16, 4.3, 4.45, 4.6, 4.75, 4.88]]
        yield paint("navy", g.tube(rail, lambda i: g.ellipse(RIGHT, UP, .007, .016, 8)))


def bow(body, x):
    """The windscreen bow, just inside the skin. The skin is not visible from the seat."""
    middle, top, bottom, w, e = (body[k](x) for k in ("middle", "top", "bottom", "width", "exponent"))
    edge = g.theta_at_height(middle, top, bottom, e, SILL(x))
    right = [g.superellipse_point(w-.012, middle, top-.012, bottom, e, edge+(90-edge)*i/10) for i in range(11)]
    path = [(x, y, z) for y, z in right + [(-y, z) for y, z in reversed(right[:-1])]]

    def section(i):
        outward = g.unit((0, path[i][1], path[i][2]-middle))
        return g.ellipse(AFT, outward, .03, .008, 8)
    return paint("navy", g.tube(path, section))


def hoop(body, first, last):
    """A lining of the skin above the sill between two stations."""
    def section(x):
        middle, top, bottom, w, e = (body[k](x) for k in ("middle", "top", "bottom", "width", "exponent"))
        edge = g.theta_at_height(middle, top, bottom, e, SILL(x))

        def path(inset):
            right = [g.superellipse_point(w-inset, middle, top-inset, bottom, e, edge+(90-edge)*i/10) for i in range(11)]
            return [(x, y, z) for y, z in right + [(-y, z) for y, z in reversed(right[:-1])]]
        return path(.004) + list(reversed(path(.020)))
    return paint("navy", g.loft([section(x) for x in (first, (first+last)/2, last)]))


# The cockpit from the front bulkhead to the one behind the seat, and its floor above the wing.
TUB = (3.56, 4.94)
FLOOR = -.06
# The lining is this far inside the skin, so that the flat faces of the skin do not cut it.
LINING = .008


def tub(body):
    """The floor and the sides up to the glazing: one closed shell, open at the top."""
    def section(x):
        rows = [FLOOR+(SILL(x)-FLOOR)*i/8 for i in range(9)]

        def path(inset, floor):
            right = [(x, hull_width(body, x, z)-inset, z) for z in [floor] + rows[1:]]
            return list(reversed(right)) + [(x, -y, z) for x, y, z in right]
        return path(LINING, FLOOR-.03) + list(reversed(path(LINING+.03, FLOOR)))
    first, last = TUB
    return g.loft([section(x) for x in g.subdivide([first] + [x for x in STATIONS if first < x < last] + [last], .1)])


def bulkhead(body, x, thickness):
    """A wall across the whole fuselage, just inside the skin."""
    def section(x):
        middle, top, bottom, w, e = (body[k](x) for k in ("middle", "top", "bottom", "width", "exponent"))
        right = [g.superellipse_point(w-LINING, middle, top-LINING, bottom+LINING, e if a >= 0 else 2, a)
                 for a in (-90+7.5*i for i in range(25))]
        return [(x, y, z) for y, z in right + [(-y, z) for y, z in reversed(right[1:-1])]]
    return g.loft([section(x), section(x+thickness)])


def cockpit(body):
    """Surfaces seen from the seat. The outer skin is visible only from outside."""
    def arch(x, base, top, inset):
        rows = [base+(top-base)*math.sin(math.pi/2*i/9) for i in range(10)]
        right = [(x, max(.001, min(hull_width(body, x, z)-inset, .9*hull_width(body, x, base)
                                   * math.sqrt(max(0, 1-((z-base)/(top-base))**2)))), z) for z in rows]
        return right + [(x, -y, z) for x, y, z in reversed(right)]

    # Deck below the windscreen, to the top of the instrument panel.
    yield paint("interior", g.loft([arch(3.50+.53*i/9, .40, g.lerp(.775, .915, i/9), g.lerp(.12, .04, i/9)) for i in range(10)]))
    yield paint("interior", tub(body))
    yield paint("interior", bulkhead(body, TUB[0], .02))
    # The thin windscreen bow, which keeps the view ahead, and the lining behind the hood glazing.
    yield bow(body, 4.125)
    yield hoop(body, 4.82, 4.91)
    # Bulkhead and headrest behind the seat.
    yield paint("interior", bulkhead(body, 4.90, .04))
    yield paint("black", g.loft([[(x, y, z) for y, z in ((-.10, .84), (.10, .84), (.085, 1.01), (-.085, 1.01))]
                                 for x in (4.83, 4.91)]))


def cowl_flaps():
    """Separate shutters behind the engine. The bottom sector holds the exhausts."""
    for i in range(3, 25):
        def ring(x, r):
            angles = [math.tau*(i+.03+.94*j/4)/28 for j in range(5)]
            return [(x, -d*math.sin(a), -d*math.cos(a))
                    for d, arc in ((r, angles), (r-.02, reversed(angles))) for a in arc]

        yield paint("satin", g.loft([ring(1.14, .668), ring(1.336, .678)]))


def engine():
    """Two rows of nine cylinders inside the cowling, behind the gear case."""
    yield lathe("black", ORIGIN, AFT, [(.74, .64), (.80, .65)])
    # Dark gap between the cowling and its flaps, and behind the flaps.
    yield lathe("black", ORIGIN, AFT, [(1.05, .650), (1.25, .655)], 48)
    yield lathe("steel", ORIGIN, AFT, [(.12, .10), (.20, .13), (.27, .22), (.40, .27), (.56, .28)])
    for row, x in enumerate((.42, .62)):
        for i in range(9):
            a = (i+row/2)*math.tau/9
            out, across = (0, math.sin(a), math.cos(a)), (0, math.cos(a), -math.sin(a))
            # Barrel and head with cooling fins in one profile.
            fins = [(r+d, w) for r in ((.31, .37, .43) if row == 0 else ()) for d, w in ((0, .098), (.027, .098), (.028, .080), (.059, .080))]
            yield lathe("metal", (x, 0, 0), out, [(.24, .075)] + fins + [(.52, .10), (.59, .085), (.62, .04)], 10)
            if row == 0:
                for side in (-1, 1):
                    foot = g.add((x-.09, 0, 0), g.add(g.scale(out, .27), g.scale(across, side*.035)))
                    head = g.add((x-.09, 0, 0), g.add(g.scale(out, .55), g.scale(across, side*.07)))
                    yield rod("steel", foot, head, .010)


def fuselage(airframe, body):
    parts = [
        fuselage_skin(body),
        # Nose bowl: a narrow rounded lip about a 0.96 m opening.
        lathe("navy", ORIGIN, AFT, [(.72, .60), (.50, .52), (.34, .485), (.27, .492), (.235, .515), (.224, .545),
                                    (.232, .572), (.262, .603), (.31, .630), (.38, .649), (.47, .660),
                                    (.60, .664), (1.10, .667), (1.12, .664), (1.13, .64)], 56),
        lathe("seam", ORIGIN, AFT, [(.565, .658), (.567, .6644), (.573, .6646), (.575, .658)], 56),
    ]
    parts.extend(engine())
    parts.extend(cowl_flaps())
    parts.extend(glazing_frames(body))
    parts.extend(cockpit(body))
    # Radio mast behind the hood, as on the plan and side views.
    x = 5.68
    z = body["top"](x)
    parts.append(paint("navy", g.loft([[(x+dx*k, dy*k, z+h) for dx, dy in ((-.06, 0), (0, .014), (.06, 0), (0, -.014))]
                                       for h, k in ((-.03, 1), (.55, .5))])))
    for sign in (-1, 1):
        # Exhaust stacks, half sunk in the skin behind the cowling.
        for y, z in ((.20, -.624), (.31, -.577)):
            stub = [(-.18, .040), (.12, .040), (.121, .034), (.02, .032), (.019, 0)]
            parts.append(lathe("exhaust", (1.36, sign*y, z), g.unit((1, 0, -.05)), stub, 14))
    parts.append(lathe("white", (9.725, 0, .31), AFT, [(0, .022), (.012, .017), (.015, 0)], 12))
    return parts


def insignia(project, reverse=False, detail=2):
    """White star and bars. Subdivide the paint to follow the curved skin."""
    vertices, faces, indices = [], [], {}

    def vertex(p):
        key = tuple(round(x, 6) for x in p)
        if key not in indices:
            indices[key] = len(vertices)
            vertices.append(project(*p[:2]))
        return indices[key]

    def triangle(a, b, c, depth=detail):
        if depth:
            ab, bc, ca = (g.scale(g.add(p, q), .5) for p, q in ((a, b), (b, c), (c, a)))
            for corners in ((a, ab, ca), (ab, b, bc), (ca, bc, c), (ab, bc, ca)):
                triangle(*corners, depth-1)
        else:
            faces.append(tuple(map(vertex, (a, c, b) if reverse else (a, b, c))))

    star = [(r * math.sin(i*math.pi/5), r * math.cos(i*math.pi/5), 0)
            for i, r in enumerate([1, .382]*5)]
    for a, b in zip(star, star[1:] + star[:1]):
        triangle(ORIGIN, b, a)
    for x in (-1.98, 1.03):
        a, b, c, d = [(x+dx, y, 0) for dx, y in ((0,-.24), (.95,-.24), (.95,.24), (0,.24))]
        triangle(a, b, c)
        triangle(a, c, d)
    # Close the thin paint layer so Blender can orient each island.
    n = len(vertices)
    edges = {(a, b) for face in faces for a, b in zip(face, face[1:] + face[:1])}
    vertices += [(x, y+.012, z) if not reverse else (x, y, z-math.copysign(.018, -y))
                 for x, y, z in vertices]
    faces += [tuple(i+n for i in reversed(face)) for face in faces]
    faces += [(b, a, a+n, b+n) for a, b in sorted(edges) if (b, a) not in edges]
    return paint("white", dict(vertices=vertices, faces=faces))


# --- propeller ---------------------------------------------------------------

def propeller(spec):
    parts = [lathe("steel", ORIGIN, AFT, [(-.43, 0), (-.425, .045), (-.40, .080), (-.35, .100), (-.16, .105), (-.14, .125),
                                             (.08, .125), (.13, .10), (.16, .10)])]
    radius = spec["diameter"] / 2
    for i in range(spec["blades"]):
        a = i * math.tau / spec["blades"]
        span = (0, math.sin(a), math.cos(a))
        tangent = (0, math.cos(a), -math.sin(a))
        parts.append(rod("steel", ORIGIN, g.scale(span, .32), .070))
        stations = []
        # Interpolate the measured chords. Round off the last of the blade.
        chords = g.smooth_curve(spec["blade"])
        ribs = [.15, .22, .3, .42, .55, .7, .82, .925, .95, .97, .985, .995, 1]
        for r in ribs:
            chord = chords(min(r, .95)) * math.sqrt(max(.02, 1-(max(0, r-.93)/.0705)**2))
            twist = math.atan2(spec["pitch"], math.tau * r * radius)
            direction = g.rotate(tangent, span, twist)
            stations.append(dict(le=g.sub(g.scale(span, radius*r), g.scale(direction, radius*chord/2)),
                                 chord=radius*chord, chord_dir=direction, up=g.cross(span, direction),
                                 section=g.naca4(.02, .4, .12)))
        parts.append(paint("black", g.surface(stations[:-5], chordwise=8)))
        parts.append(paint("yellow", g.surface(stations[-6:], chordwise=8)))
    return parts


# --- lifting surfaces --------------------------------------------------------

def naca230(thickness):
    """NACA 230-series section: mean line of NACA Report 610, m = 0.2025, k1 = 15.957."""
    m, k = .2025, 15.957/6
    upper, _ = g.naca4(0, .4, thickness)

    def camber(x):
        return k*(x**3-3*m*x*x+m*m*(3-m)*x) if x < m else k*m**3*(1-x)

    return lambda x: camber(x)+upper(x), lambda x: camber(x)-upper(x)


# Leading edges and chords of the wing fold and the round tips.
# They replace the last aerodynamic station.
# Each row gives the span coordinate, leading edge and chord, from the same drawing.
RIBS = {
    "wing": [(5.40, 1.988, 1.964), (5.50, 1.995, 1.904), (5.60, 2.003, 1.838), (5.75, 2.029, 1.705), (5.90, 2.085, 1.492),
             (6.00, 2.150, 1.298), (6.05, 2.201, 1.164), (6.12, 2.291, .946), (6.18, 2.395, .680), (6.22, 2.485, .45), (6.2484, 2.60, .20)],
    "horizontal_tail": [(2.20, 8.445, .802), (2.30, 8.498, .714), (2.40, 8.580, .558),
                        (2.45, 8.659, .407), (2.495, 8.735, .245), (2.5146, 8.79, .13)],
    "fin": [(1.80, 7.732, 1.068), (1.95, 7.800, .945), (2.05, 7.845, .815), (2.12, 7.90, .675),
            (2.18, 7.965, .490), (2.21, 8.005, .390), (2.23, 8.06, .27)],
}


# Front view of the same drawing: butt line and leading-edge height, and thickness.
# The aerodynamic strips are straight between their stations.
GULL = [(0, -0.242), (0.66, -0.472), (0.92, -0.58), (1.18, -0.692), (1.47, -0.74), (1.76, -0.772),
         (2.05, -0.763), (2.35, -0.698), (2.64, -0.659), (2.92, -0.616), (3.2, -0.577), (3.52, -0.53),
         (4.1, -0.459), (4.4, -0.416), (4.95, -0.336), (5.25, -0.292), (5.8, -0.195), (6.2484, -0.095)]
THICKNESS = [(0, .18), (.90, .18), (1.25, .157), (1.60, .138), (2.50, .138), (3.52, .129), (4.25, .1225), (5.00, .109), (6.2484, .09)]


def polyline(points):
    """Straight lines through points in order of the first coordinate."""
    def at(x):
        for (x0, y0), (x1, y1) in zip(points, points[1:]):
            if x <= x1:
                return g.lerp(y0, y1, (x-x0)/(x1-x0))
        return points[-1][1]
    return at


def planform(spec):
    """Section of a surface as a function of its span coordinate."""
    vertical, wing = spec["span_axis"] == "wl", spec["name"] == "wing"
    i = 2 if vertical else 1
    rows = spec["stations"]
    edges = sorted([(r[i], r[0], r[3]) for r in rows[:-1]] + RIBS[spec["name"]])
    # The panels are straight. The ribs are close together where the tip curves.
    lead, chord = (polyline([(r[0], r[k]) for r in edges]) for k in (1, 2))
    height = g.smooth_curve(GULL if wing else [(r[i], r[2]) for r in rows])
    thickness = g.smooth_curve(THICKNESS)
    twist = g.smooth_curve([(r[i], r[4]) for r in rows])

    def at(s, x0=0, x1=1):
        # The published sections are 23018 at the root and 23009 at the tip.
        section = naca230(thickness(s)) if wing else g.naca4(0, .4, .10)
        # The fin turns about the rudder post, which stays on the centreline.
        turn = math.radians(twist(s))
        left = -.43*chord(s)*math.sin(turn)
        return dict(le=(lead(s), left, s) if vertical else (lead(s), s, height(s)), chord=chord(s),
                    chord_dir=g.rotate(AFT, UP if vertical else RIGHT, turn),
                    up=LEFT if vertical else UP, section=section, x0=x0, x1=x1)
    return at


def on_section(st, x, side, off=0):
    """Point on a section at a chord fraction. Side 0 is the upper skin and 1 the lower."""
    z = st["section"][side](x)*st["chord"] + (off if side == 0 else -off)
    return g.add(st["le"], g.add(g.scale(st["chord_dir"], x*st["chord"]), g.scale(st["up"], z)))


def inlet(at, lo, hi, cut):
    """Rounded lips, a dark duct and turning vanes in the leading edge of the wing root."""
    spans = [g.lerp(lo, hi, i/6) for i in range(7)]

    def lip(s, side):
        fractions = [cut+.004, .6*cut, .3*cut, .11*cut]
        outer = [on_section(at(s), f, side, .002) for f in fractions]
        inner = [on_section(at(s), f, side, -.022) for f in reversed(fractions)]
        return outer + inner

    for side in (0, 1):
        yield "navy", g.loft([lip(s, side) for s in spans])
    # Dark back wall in front of the cut face.
    def wall(s):
        a, b = (on_section(at(s), cut-.002, side, -.004) for side in (0, 1))
        return [a, b, g.add(b, (.02, 0, 0)), g.add(a, (.02, 0, 0))]
    yield "black", g.loft([wall(s) for s in spans])
    for i in range(1, 9):
        s = g.lerp(lo, hi, i/9)
        def vane(y):
            corners = [on_section(at(s), f, side, -.012) for f, side in ((cut, 0), (.22*cut, 0), (.22*cut, 1), (cut, 1))]
            return [(x, y, z) for x, _, z in corners]
        yield "blue", g.loft([vane(s-.004), vane(s+.004)])
    for s in (lo, hi):
        def plug(y):
            return [on_section(at(y), f, side) for f, side in
                    ((cut+.003, 0), (.5*cut, 0), (.15*cut, 0), (0, 0), (.15*cut, 1), (.5*cut, 1), (cut+.003, 1))]
        yield "navy", g.loft([plug(s-.02), plug(s+.02)])


def cannon_barrel(y, z, muzzle, front, lead):
    """A 20 mm barrel with its flash hider, recoil spring and leading-edge fairing."""
    yield lathe("navy", (front, y, z), AFT, [(0, .036), (.02, .046), (.12, .056), (lead-front+.22, .066)], 18)
    yield lathe("metal", (muzzle, y, z), AFT,
                [(.05, .012), (0, .014), (0, .024), (.06, .024), (.07, .018), (front-muzzle+.02, .021)], 14)
    # The bore, and the coils of the recoil spring in front of the fairing.
    yield lathe("black", (muzzle+.004, y, z), AFT, [(0, .0135), (.01, .0135)], 14)
    for i in range(5):
        yield lathe("metal", (front-.022*(i+1), y, z), AFT, [(0, .027), (.011, .027)], 14)


def gun_port(y, z, muzzle):
    """The hole in the leading edge that a machine gun fires through, and its rim."""
    yield lathe("metal", (muzzle-.012, y, z), AFT, [(.03, .015), (0, .017), (0, .024), (.05, .026)], 14)
    yield lathe("black", (muzzle-.008, y, z), AFT, [(0, .0165), (.01, .0165)], 14)


def armament(add, airframe, wing):
    """Each armament in a part of its own, of which the one carried is drawn."""
    at = planform(wing)
    for spec in airframe["armament"]:
        meshes = []
        for (y, z, muzzle), front in zip(spec["muzzles"], spec.get("fairings", [None]*len(spec["muzzles"]))):
            for side in (-1, 1):
                meshes.extend(gun_port(side*y, z, muzzle) if front is None else
                              cannon_barrel(side*y, z, muzzle, front, at(y)["le"][0]))
        # The part is a point there when it is not carried: inside the fuselage.
        add("armament_"+spec["id"], meshes, (2.5, 0, 0), armament=spec["id"])


def surfaces(add, spec, sign):
    vertical = spec["span_axis"] == "wl"
    wing = spec["name"] == "wing"
    side = "right" if sign == 1 else "left"
    at = planform(spec)
    axis = 2 if vertical else 1
    root, tip = spec["stations"][0][axis], spec["stations"][-1][axis]
    marks = sorted({r[axis] for r in spec["stations"]} | {r[0] for r in RIBS[spec["name"]]})
    fixed, moving, hinges = [], {}, {}

    def emit(color, mesh):
        return paint(color, mesh if sign == 1 else g.mirrored(mesh))

    def skin(lo, hi, x0, x1, color="navy", chordwise=12):
        """Part of the surface between span coordinates and chord fractions, x0(s) to x1(s)."""
        inside = [lo] + [m for m in marks if lo+1e-6 < m < hi-1e-6] + [hi]
        spans = g.subdivide(inside, .45 if wing else .5)
        return emit(color, g.surface([at(s, x0(s), x1(s)) for s in spans], chordwise=chordwise))

    zero, one = lambda s: 0, lambda s: 1
    trim = next((c for c in spec["controls"] if c["part"] == "elevator_trim"), None) if sign == 1 else None
    done = root
    for control in (c for c in spec["controls"] if c["part"] != "elevator_trim"):
        lo, hi = control["from"], control["to"]
        a, b = control["chord_fraction"]
        if "hinge" in control:
            # A straight hinge line, as fuselage stations at the two ends.
            line = control["hinge"]
            hinge = lambda s, lo=lo, hi=hi, line=line: (g.lerp(*line, (s-lo)/(hi-lo))-at(s)["le"][0])/at(s)["chord"]
        else:
            hinge = lambda s, lo=lo, hi=hi, a=a, b=b: 1-g.lerp(a, b, (s-lo)/(hi-lo))
        name = control["part" if sign == 1 else "mirror_part"]
        if lo > done+1e-6:
            fixed.append(skin(done, lo, zero, one))
        done = hi
        if name not in hinges:
            ends = []
            for s in (lo, hi):
                st = at(s)
                f = hinge(s)
                middle = sum(h(f) for h in st["section"])/2
                x, y, z = g.add(st["le"], g.add(g.scale(st["chord_dir"], f*st["chord"]), g.scale(st["up"], middle*st["chord"])))
                ends.append((x, sign*y, z))
            hinges[name] = ends[0], g.unit(g.scale(g.sub(ends[1], ends[0]), -1 if vertical else sign))
        split = (lambda s, h=control["horn"]: h) if "horn" in control else hinge
        if split(lo) > 0:
            gap = lambda s, f=split: f(s)-.010/at(s)["chord"]
            start = lo
            if wing and lo <= .66:
                # The oil cooler and supercharger inlet in the root.
                cut = .045
                for y0, y1, x0 in ((lo, .74, 0), (.74, 1.26, cut)):
                    fixed.append(skin(y0, y1, lambda s, x0=x0: x0, gap))
                fixed += [emit(color, mesh) for color, mesh in inlet(at, .74, 1.26, cut)]
                start = 1.26
            if wing and lo == 2.20:
                # Dark joint where the outer panel folds.
                fixed.append(skin(lo, lo+.010, zero, gap, "seam"))
                start = lo+.010
            fixed += [skin(start, hi, zero, gap), skin(lo, hi, gap, split, "seam", 1)]
        # Dark edges make the ends of the neutral controls visible.
        edge = .007
        end = (lambda s: .85) if trim and name == "elevator_right" and hi <= trim["to"] else one
        first, last = lo+(edge if lo > root or wing else 0), hi-(edge if hi < tip else 0)
        pieces = moving.setdefault(name, [])
        if first > lo:
            pieces.append(skin(lo, first, split, end, "seam", 6))
        pieces.append(skin(first, last, split, end))
        if last < hi:
            pieces.append(skin(last, hi, split, end, "seam", 6))
    if done < tip:
        fixed.append(skin(done, tip, zero, one))
    for name, pieces in moving.items():
        add(name, pieces, *hinges[name])
    if trim:
        def tab(s):
            x, y, z = on_section(at(s), .85, 0)
            return x, y, (z+on_section(at(s), .85, 1)[2])/2
        a, b = tab(trim["from"]), tab(trim["to"])
        add("elevator_trim", [skin(trim["from"], trim["to"], lambda s: .85, one)], a, g.unit(g.sub(b, a)),
            parent="elevator_right")
    if wing:
        # The pitot boom, to port.
        if sign == -1:
            x, y, z = on_section(at(5.77), .02, 1)
            fixed.append(rod("navy", (x-.60, -y, z+.02), (x+.05, -y, z+.02), .013))
    add(spec["name"] if vertical else spec["name"]+"_"+side, fixed)


def markings(airframe, body):
    def flank(u, v):
        x, z = 6.02+.40*u, .26+.40*v
        return x, -hull_width(body, x, z)-.006, z

    left = insignia(flank)
    return [left, paint("white", g.mirrored(left))]


def wing_marking(sign, at):
    """On the upper surface of the port wing and the lower surface of the starboard wing: of the wing's own part, which can break off."""
    def panel(u, v):
        y = 4.52+.52*u
        st = at(y)
        x, _, z = on_section(st, .40-.52*v/st["chord"], 0 if sign < 0 else 1, .009)
        return x, sign*y, z

    return insignia(panel, reverse=True)


# --- landing gear ------------------------------------------------------------

def wheel_meshes(axle, radius, width):
    """A tire with a rounded shoulder and a dished hub. Width is half the tire."""
    tire = [(-.80, .60), (-.97, .70), (-1, .80), (-.88, .91), (-.55, .985), (-.2, 1),
            (.2, 1), (.55, .985), (.88, .91), (1, .80), (.97, .70), (.80, .60)]
    face = [(.98, 0), (.98, .12), (.86, .16), (.72, .20), (.62, .42), (.70, .50), (.84, .59), (.78, .61)]
    hub = [(-u, r) for u, r in face] + list(reversed(face))
    return [lathe(color, axle, RIGHT, [(u*width, v*radius) for u, v in profile], 22)
            for color, profile in (("black", tire), ("steel", hub))]


def main_gear(add, side, sign):
    """The leg swings aft and turns the wheel through 90 degrees to lie above it."""
    pivot, axle = (1.975, sign*1.7215, -.815), (1.915, sign*1.8415, -1.865)
    foot = (1.915, sign*1.7215, -1.865)
    leg = [rod("blue", g.lerp3(pivot, foot, .05), g.lerp3(pivot, foot, .56), .046),
           rod("steel", g.lerp3(pivot, foot, .54), g.lerp3(pivot, foot, .88), .033),
           # Torque links behind the oleo.
           rod("blue", g.add(g.lerp3(pivot, foot, .52), (.05, 0, 0)), g.add(g.lerp3(pivot, foot, .68), (.115, 0, 0)), .014),
           rod("blue", g.add(g.lerp3(pivot, foot, .68), (.115, 0, 0)), g.add(g.lerp3(pivot, foot, .85), (.03, 0, 0)), .014),
           rod("steel", g.add(pivot, (.13, 0, -.01)), g.lerp3(pivot, foot, .50), .022)]

    def fairing(t, width):
        x, y, z = g.lerp3(pivot, foot, t)
        arc = [(-1, .035), (-.6, .008), (0, 0), (.6, .008), (1, .035)]
        front = [(x-.053+dx, y+u*width, z) for u, dx in arc]
        return front + [(x+.010, y, z) for x, y, z in reversed(front)]

    leg.append(paint("navy", g.loft([fairing(t, w) for t, w in ((.19, .13), (.25, .17), (.46, .17), (.53, .13))])))
    add("main_gear_"+side, leg, pivot, LEFT)
    fork = [lathe("steel", g.lerp3(pivot, foot, .86), g.unit(g.sub(foot, pivot)), [(0, .044), (.12, .044), (.17, .033)], 14),
            rod("steel", (1.915, sign*1.7215, -1.865), axle, .036)]
    add("fork_"+side, fork, foot, DOWN if sign == 1 else UP, "main_gear_"+side)
    add("main_wheel_"+side, wheel_meshes(axle, .4064, .092), axle, LEFT, "fork_"+side)


def tail_gear(add):
    pivot, axle = (8.0, 0, 0), (8.165, 0, -.857)
    leg = [rod("steel", pivot, g.lerp3(pivot, axle, .72), .034)]
    for y in (-.066, .066):
        leg.append(rod("steel", g.add(g.lerp3(pivot, axle, .70), (0, y*.3, 0)), g.add(axle, (0, y, 0)), .014))
    leg.append(rod("steel", g.add(axle, (0, -.075, 0)), g.add(axle, (0, .075, 0)), .012))
    add("tail_gear", leg, pivot, RIGHT)
    add("tail_wheel", wheel_meshes(axle, .15875, .048), axle, LEFT, "tail_gear")


def build(airframe):
    wing = airframe["aero"]["surface"][0]["stations"]
    # Both halves of the projected trapezoids, including the centre section.
    area = sum((b[1] - a[1]) * (a[3] + b[3]) for a, b in zip(wing, wing[1:]))
    if abs(area / airframe["overall"]["area"] - 1) > .02:
        raise ValueError(f"Wing planform {area:.2f} m² differs from the Navy area by over 2%")

    parts = []

    def add(name, meshes, pivot=ORIGIN, axis=None, parent=None, armament=None):
        joint = {**airframe["parts"][name], "axis": axis} if axis else None
        parts.append(dict(name=name, meshes=meshes, pivot=pivot, articulation=joint, parent=parent, armament=armament))

    body = hull(airframe)
    add("fuselage", fuselage(airframe, body) + markings(airframe, body))
    add("propeller", propeller(airframe["aero"]["propeller"]), ORIGIN, (-1,0,0))
    for surface in airframe["aero"]["surface"]:
        surfaces(add, surface, 1)
        if surface.get("mirror"):
            surfaces(add, surface, -1)
        if surface["name"] == "wing":
            armament(add, airframe, surface)
            for name, sign in (("wing_left", -1), ("wing_right", 1)):
                next(p for p in parts if p["name"] == name)["meshes"].append(wing_marking(sign, planform(surface)))
    for side, sign in (("left", -1), ("right", 1)):
        main_gear(add, side, sign)
    tail_gear(add)

    ground = airframe["checks"]["ground"]
    pitch = math.radians(ground["pitch"])
    cg = airframe["cg"]["reference"]
    lights = [
        dict(fixture=dict(kind="position", side=side), position=at, axis=[0, 0, -1],
             switch="exterior", source="estimated wing tips and tail cone")
        for side, at in (("left", [-6.23, -.075, 2.68]), ("right", [6.23, -.075, 2.68]),
                         ("aft", [0, .31, 9.75]))
    ]
    lights.append(dict(fixture=dict(kind="beam", peak=150000, half=5),
                       position=[-3.4, -.72, 2.30], axis=[0, -.052336, -.99863],
                       switch="landing", source="estimated under the port wing"))
    metadata = dict(armament=airframe["armament"][0]["id"], lights=lights, name=airframe["name"], icao_type=airframe["icao_type"],
                    units="metres, radians", axes="x right, y up, z aft",
                    origin="propeller hub", reference_cg=[0,cg["wl"],cg["fs"]],
                    reference_weight_kg=cg["weight"], pilot_eye=[0,1.06,4.66],
                    ground_y=ground["wl"]-ground["fs"]*math.tan(pitch), ground_pitch=pitch,
                    controls=airframe["controls"], sources={k:v["title"] for k,v in airframe["sources"].items()})
    return dict(name="f4u", unit_scale=1, metadata=metadata,
                materials=airframe["livery"]["materials"], parts=parts)
