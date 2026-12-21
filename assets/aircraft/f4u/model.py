"""F4U-1D in metres aft, right and up from the propeller hub."""

import math

from ezfs_blender import geometry as g

AFT = (1, 0, 0)
RIGHT = (0, 1, 0)
UP = (0, 0, 1)
LEFT = (0, -1, 0)
ORIGIN = (0, 0, 0)


def paint(color, mesh):
    return {"material": color, **mesh}


def lathe(color, at, axis, profile, segments=32):
    return paint(color, g.revolve(profile, at, axis, segments))


def rod(color, a, b, radius):
    axis = g.sub(b, a)
    return lathe(color, a, axis, [(0, radius), (g.norm(axis), radius)], 12)


def shell(color, sections):
    rings = [[(x, w * math.cos(a), z + h * math.sin(a))
              for a in (i * math.tau / 48 for i in range(48))]
             for x, w, z, h in sections]
    return paint(color, g.loft(rings))


def insignia(project, reverse=False):
    """White star and bars. Subdivide the paint to follow the curved skin."""
    vertices, faces, indices = [], [], {}

    def vertex(p):
        key = tuple(round(x, 6) for x in p)
        if key not in indices:
            indices[key] = len(vertices)
            vertices.append(project(*p[:2]))
        return indices[key]

    def triangle(a, b, c, depth=3):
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


def markings(wing):
    # The aft fuselage tapers between the stations at 5.7, 6.8 and 8.2 m.
    def flank(u, v):
        x, z = 6.71 + .405*u, .11 + .405*v
        t = (x-6.8) / (1.1 if x < 6.8 else 1.4)
        w = .47 - t * (.13 if t < 0 else .15)
        h = .67 - t * (.18 if t < 0 else .21)
        centre = .11 + t * (.02 if t < 0 else .01)
        return x, -w * math.sqrt(1-((z-centre)/h)**2) - .006, z

    left = insignia(flank)
    marks = [left, paint("white", g.mirrored(left))]
    for sign in (-1, 1):
        def panel(u, v):
            y = 4.9 + .49*u
            t = (y-3.85)/2.1
            x, _, z, chord, angle = [g.lerp(a, b, t) for a, b in zip(*wing["stations"][3:5])]
            f = .40 - .49*v/chord
            section = g.naca4(.02, .4, .17-.012*y)
            height = section[0 if sign < 0 else 1](f)
            return x + chord*f, sign*y, z + chord*(height-f*math.sin(math.radians(angle))) - sign*.009

        marks.append(insignia(panel, reverse=True))
    return marks


def windscreen_frame():
    angles = [math.pi * i / 32 for i in range(-2, 35)]
    radial = [(0, math.cos(a), math.sin(a)) for a in angles]
    arc = [(4.2, .44*y, .89+.48*z) for _, y, z in radial]
    return paint("interior", g.tube(arc, lambda i: g.ellipse(AFT, radial[i], .009, .007, 10)))


def cowl_flaps():
    """Individual shutters just behind the radial engine, clear of the windscreen."""
    for i in range(2, 18):
        def ring(x, r):
            angles = [math.tau * (i + .02 + .96*j/4) / 20 for j in range(5)]
            return [(x, d*math.sin(a), d*math.cos(a))
                    for d, arc in ((r, angles), (r-.025, reversed(angles))) for a in arc]

        yield paint("satin", g.loft([ring(1.46, .865), ring(1.72, .913)]))


def inlet(sign):
    """Three dark cells inside the rounded lip on each inner leading edge."""
    def point(t, x, z):
        y = .89 + 1.01*t
        return (2.35 + (y-.72)*.10/1.28 + x + .065, sign*y, -.18 - (y-.72)*.55/1.28 + z)

    def mouth(t, scale):
        return [point(t, x*scale, z*scale) for x, z in
                [(.16, -.137), (-.06, -.123), (-.102, -.099), (-.105, .105),
                 (-.065, .133), (.16, .153)]]

    shroud = g.loft([mouth(t, size) for t, size in
                     [(0, .52), (.04, .89), (.10, 1), (.90, 1), (.96, .89), (1, .52)]])
    yield paint("navy", shroud)
    for start, end in ((.065, .33), (.35, .64), (.66, .935)):
        def section(t):
            return [point(t, x, z) for x, z in
                    [(-.115, -.082), (-.115, .089), (-.09, .089), (-.09, -.082)]]
        yield paint("black", g.loft([section(start), section(end)]))
    for t in (.34, .65):
        yield rod("blue", point(t, -.115, -.095), point(t, -.115, .102), .016)
    for z in (-.099, .105):
        yield rod("blue", point(.06, -.106, z), point(.94, -.106, z), .012)


def fuselage():
    # Circular cowling, tapered rear deck, raised cockpit and turtleback.
    body = [
        shell("navy", [(1.55, .81, 0, .81), (2, .85, -.02, .88), (3, .84, -.03, .92),
                       (4, .76, -.02, .89), (5, .69, 0, .85), (5.7, .60, .09, .85),
                       (6.8, .47, .11, .67), (8.2, .32, .12, .46),
                       (9.3, .18, .13, .24), (9.75, .04, .13, .05)]),
        lathe("navy", ORIGIN, AFT, [(.55, .66), (.42, .67), (.35, .72), (.35, .77),
                                   (.41, .82), (.55, .85), (1.55, .86), (1.76, .88)], 64),
        lathe("black", ORIGIN, AFT, [(.57, .68), (.65, .69)]),
        lathe("steel", ORIGIN, AFT, [(.12, .13), (.38, .24), (.58, .27)]),
        shell("glass", [(3.68, .22, .81, .08), (4.2, .44, .89, .48),
                        (4.55, .46, .91, .53), (5, .44, .91, .50),
                        (5.45, .36, .90, .38), (5.95, .12, .84, .09)]),
        windscreen_frame(),
        shell("interior", [(4.02, .40, .58, .49), (4.12, .41, .58, .49)]),
        rod("navy", (5.65, 0, .62), (5.9, 0, 1.64), .027),
    ]
    body.extend(cowl_flaps())
    for i in range(9):
        direction = (0, math.cos(i * math.tau / 9), math.sin(i * math.tau / 9))
        body.append(lathe("black", (.53, 0, 0), direction,
                          [(.22, .09), (.46, .12), (.57, .14), (.65, .12)], 12))
        for r in (.44, .49, .54, .59):
            body.append(lathe("steel", (.53, 0, 0), direction, [(r, .14), (r+.012, .14)], 12))
    for sign in (-1, 1):
        body.extend(inlet(sign))
        rail = [(3.71, .225, .83), (4.2, .437, .83), (4.55, .46, .83),
                (5, .435, .83), (5.45, .36, .84), (5.88, .145, .88)]
        # Carry the sill down into the fuselage skin. The top flange
        # overlaps the bottom of the bow at station 4.2 on both sides.
        def sill(x, y, z):
            section = [(y-.055, z-.26), (y+.006, z-.26), (y+.006, z),
                       (y-.004, z+.01), (y-.042, z+.01), (y-.055, z)]
            return [(x, sign*w, h) for w, h in section[::sign]]

        body.append(paint("interior", g.loft([sill(*row) for row in rail])))
        # A narrow strip between the front pane and each quarter light.
        # Its depth follows the glass normal, with a small overlap at the bow.
        post = [(3.72, sign*.235, .81), (4.2, sign*.175, 1.33)]
        normal = g.unit((-1, 0, .92))
        body.append(paint("interior", g.tube(post, lambda i: g.ellipse(RIGHT, normal, .008, .005, 8))))
        body.append(rod("black", (1.55, sign*.52, -.54), (2.12, sign*.61, -.62), .095))
    return body


def propeller(spec):
    parts = [lathe("steel", ORIGIN, AFT, [(-.34, 0), (-.31, .1), (-.21, .16), (.15, .17)])]
    radius = spec["diameter"] / 2
    for i in range(spec["blades"]):
        a = i * math.tau / spec["blades"]
        span = (0, math.sin(a), math.cos(a))
        tangent = (0, math.cos(a), -math.sin(a))
        parts.append(rod("steel", ORIGIN, g.scale(span, .38), .086))
        stations = []
        for r, chord in spec["blade"]:
            twist = math.atan2(spec["pitch"], math.tau * r * radius)
            direction = g.rotate(tangent, span, twist)
            stations.append(dict(le=g.sub(g.scale(span, radius*r), g.scale(direction, radius*chord/2)),
                                 chord=radius*chord, chord_dir=direction, up=g.cross(span, direction),
                                 section=g.naca4(.02, .4, .12)))
        parts.append(paint("black", g.surface(stations[:-1])))
        parts.append(paint("yellow", g.surface(stations[-2:])))
    return parts


def surfaces(add, spec, sign):
    vertical = spec["span_axis"] == "wl"
    wing = spec["name"] == "wing"
    side = "right" if sign == 1 else "left"
    fixed = []
    up = LEFT if vertical else UP

    def station(row):
        x, y, z, chord, incidence = row
        return dict(le=(x, y, z), chord=chord, chord_dir=g.rotate(AFT, RIGHT, math.radians(incidence)),
                    up=up, section=g.naca4(.02 if wing else 0, .4, .17-.012*y if wing else .10))

    def skin(pair, lo, hi, color="navy"):
        mesh = g.surface(pair, lo, hi, chordwise=18)
        return paint(color, mesh if sign == 1 else g.mirrored(mesh))

    def hinge(pair, fraction):
        def point(st):
            x, y, z = g.add(st["le"], g.scale(st["chord_dir"], fraction * st["chord"]))
            return x, sign*y, z
        a, b = map(point, pair)
        return a, g.unit(g.scale(g.sub(b, a), -1 if vertical else sign))

    rows = spec["stations"]
    tip = len(rows) - 2
    if wing:
        # Round the tip visually. Keep a single aerodynamic strip here.
        rows = rows[:-1] + [(3.53, 6.09, -.067, 1.15, 0), (3.68, 6.19, -.05, .84, 0),
                           (3.83, 6.235, -.042, .53, 0), rows[-1]]
    elif vertical:
        rows = rows[:-1] + [(8.70, 0, 1.92, 1.32, 0), (8.82, 0, 1.99, 1.14, 0),
                           (8.98, 0, 2.03, .87, 0), rows[-1]]
    else:
        rows = rows[:-1] + [(8.53, 2.45, .38, .91, 0), (8.64, 2.52, .38, .71, 0),
                           (8.76, 2.55, .38, .49, 0), rows[-1]]
    # Loft the tip as one skin so adjacent ribs share smooth normals.
    fixed.append(skin([station(row) for row in rows[tip:]], 0, 1, "satin"))
    rows = rows[:tip+1]
    for a, b in zip(rows, rows[1:]):
        pair = [station(a), station(b)]
        i = 2 if vertical else 1
        control = next((c for c in spec["controls"] if c["from"] == a[i] and c["to"] == b[i]), None)
        if control is None:
            fixed.append(skin(pair, 0, 1))
            continue
        split = 1 - control["chord_fraction"][0]
        # A narrow dark strip along the hinge keeps the neutral controls legible.
        def rib(t):
            return station([g.lerp(x, y, t) for x, y in zip(a, b)])

        start = pair[0]
        if wing and a[1] == 2.0:
            start = rib(.010)
            fixed.append(skin([pair[0], start], 0, split-.008, "seam"))
        fixed.extend([skin([start, pair[1]], 0, split-.008), skin(pair, split-.008, split, "seam")])
        name = control["part" if sign == 1 else "mirror_part"]
        pivot, axis = hinge(pair, split)
        trim = name == "elevator_right"
        end = .85 if trim else 1
        if wing:
            inner, outer = rib(.009), rib(.991)
            pieces = [skin([pair[0], inner], split, end, "seam"),
                      skin([inner, outer], split, end),
                      skin([outer, pair[1]], split, end, "seam")]
        else:
            pieces = [skin(pair, split, end)]
        add(name, pieces, pivot, axis)
        if trim:
            add("elevator_trim", [skin(pair, .85, 1)], *hinge(pair, .85), parent=name)
    add(spec["name"] if vertical else spec["name"]+"_"+side, fixed)


def gear(add, side, y, x, z, radius, pivot):
    name = "tail_gear" if not y else "main_gear_"+side
    axle = (x, y, z)
    leg = [rod("steel", pivot, axle, radius*.16),
           rod("blue", pivot, g.lerp3(pivot, axle, .58), radius*.22)]
    if y:
        # The trailing brace folds aft with the leg. Keep it inside the well when up.
        leg.append(rod("steel", g.add(pivot, (.073, 0, 0)), g.lerp3(pivot, axle, .78), .032))
        leg.append(rod("steel", g.lerp3(pivot, axle, .51), g.lerp3(pivot, axle, .58), .106))
        # Fairing along the outer face of each oleo.
        out = math.copysign(.115, y)
        def door(z, width):
            return [(x+dx, y+out+dy, z) for dx, dy in
                    [(-width, 0), (width, 0), (width, .015), (-width, .015)]]
        leg.append(paint("navy", g.loft([door(-.77, .09), door(-1.05, .112), door(-1.20, .075)])))
    add(name, leg, pivot, LEFT if y else RIGHT)
    if y:
        # The Corsair rotates each fork a quarter turn as the leg swings aft.
        fork = "fork_" + side
        add(fork, [rod("steel", axle, g.add(axle, (0, .098, 0)), .06)], axle, UP, name)
        name = fork
    tire = [(-.31,.76), (-.26,.92), (-.13,1), (.13,1), (.26,.92), (.31,.76)]
    face = [(.37,0), (.37,.13), (.34,.18), (.30,.20), (.28,.38), (.34,.43), (.34,.53), (.31,.58)]
    hub = [(-u, r) for u, r in face] + list(reversed(face))
    wheel = [lathe(color, axle, RIGHT, [(u*radius*.69,v*radius) for u,v in profile])
             for color, profile in (("black", tire), ("steel", hub))]
    if y:
        for i in range(8):
            angle = math.tau*i/8
            centre = g.add(axle, (.13*math.cos(angle), 0, .13*math.sin(angle)))
            wheel.append(lathe("seam", centre, RIGHT, [(-.096, .024), (.096, .024)], 10))
    add("tail_wheel" if not y else "main_wheel_"+side, wheel, axle, LEFT, name)


def build(airframe):
    wing = airframe["aero"]["surface"][0]["stations"]
    # Both halves of the projected trapezoids, including the centre section.
    area = sum((b[1] - a[1]) * (a[3] + b[3]) for a, b in zip(wing, wing[1:]))
    if abs(area / airframe["overall"]["area"] - 1) > .02:
        raise ValueError(f"Wing planform {area:.2f} m² differs from the Navy area by over 2%")

    parts = []

    def add(name, meshes, pivot=ORIGIN, axis=None, parent=None):
        joint = {**airframe["parts"][name], "axis": axis} if axis else None
        parts.append(dict(name=name, meshes=meshes, pivot=pivot, articulation=joint, parent=parent))

    add("fuselage", fuselage() + markings(airframe["aero"]["surface"][0]))
    add("propeller", propeller(airframe["aero"]["propeller"]), ORIGIN, (-1,0,0))
    for surface in airframe["aero"]["surface"]:
        surfaces(add, surface, 1)
        if surface.get("mirror"):
            surfaces(add, surface, -1)
    for side, y in (("left", -2.07), ("right", 2.07)):
        gear(add, side, y, 2.65, -1.57, .43, (2.65,y,-.696))
    gear(add, "tail", 0, 8.8, -.52, .18, (8.8,0,.09))

    ground = airframe["checks"]["ground"]
    pitch = math.radians(ground["pitch"])
    cg = airframe["cg"]["reference"]
    lights = [
        dict(fixture=dict(kind="position", side=side), position=at, axis=[0, 0, -1],
             switch="exterior", source="estimated wing tips and rudder")
        for side, at in (("left", [-6.25, -.04, 4.05]), ("right", [6.25, -.04, 4.05]),
                         ("aft", [0, .25, 10.08]))
    ]
    lights.append(dict(fixture=dict(kind="beam", peak=150000, half=5),
                       position=[-3.4, -.68, 2.95], axis=[0, -.052336, -.99863],
                       switch="landing", source="estimated under the port wing"))
    metadata = dict(lights=lights, name=airframe["name"], icao_type=airframe["icao_type"],
                    units="metres, radians", axes="x right, y up, z aft",
                    origin="propeller hub", reference_cg=[0,cg["wl"],cg["fs"]],
                    reference_weight_kg=cg["weight"], pilot_eye=[0,1.18,4.72],
                    ground_y=ground["wl"]-ground["fs"]*math.tan(pitch), ground_pitch=pitch,
                    controls=airframe["controls"], sources={k:v["title"] for k,v in airframe["sources"].items()})
    return dict(name="f4u", unit_scale=1, metadata=metadata,
                materials=airframe["livery"]["materials"], parts=parts)
