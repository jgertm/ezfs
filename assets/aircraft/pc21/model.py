"""The Pilatus PC-21 as a model description.

`build(airframe)` is a pure function from the parsed airframe.toml to the
plain-data description documented in tools/blender/flightsim_blender/
description.py. Everything is in the station frame, in the airframe file's
units (millimetres): x is the fuselage station (aft), y the butt line
(right), z the waterline (up).

Every dimension comes from airframe.toml, which records its source. What
is left in this file is shape: how many points, how round a tip is.
"""

import math

from flightsim_blender import geometry as g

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
    return [{**p, **g.mirrored(p)} for p in pieces]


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


def with_faces(mesh, materials):
    return {**mesh, "face_materials": materials}


# --- fuselage ------------------------------------------------------------

def fuselage_curves(airframe):
    """Functions of fuselage station for the outline of the fuselage."""
    sections = airframe["fuselage"]["profile"]["sections"]
    column = lambda i: g.smooth_curve([(s[0], s[i]) for s in sections])
    return {"top": column(1), "bottom": column(2), "half_width": column(3), "z_mid": column(4), "exponent": column(5)}


def section_at(curves, fs):
    return tuple(curves[k](fs) for k in ("half_width", "z_mid", "top", "bottom", "exponent"))


def skin_normals(curves, fs, ring, bounds):
    """Normals of the measured loft, independent of how paint and glass split the rings."""
    hw, zm, top, bottom, n = section_at(curves, fs)
    a, b = max(bounds[0], fs - 1.0), min(bounds[1], fs + 1.0)
    before, after = section_at(curves, a), section_at(curves, b)
    normals = []
    for _, y, z in ring:
        # The cross-section normal is the gradient of the superellipse.
        # Sample its longitudinal tangent at the same angle on both sections.
        height = top - zm if z >= zm else zm - bottom
        ny = math.copysign((abs(y) / hw) ** (n - 1) / hw, y)
        nz = math.copysign((abs(z - zm) / height) ** (n - 1) / height, z - zm)
        theta = g.theta_at_height(zm, top, bottom, n, z)
        ya, za = g.superellipse_point(*before, theta)
        yb, zb = g.superellipse_point(*after, theta)
        nx = -(abs(ny) * (yb - ya) + nz * (zb - za)) / (b - a)
        normals.append(g.unit((nx, ny, nz)))
    return normals


def skin_loft(curves, rings, bounds, closure_edges=()):
    """Give the exterior the loft's normals and keep automatic smoothing on closures."""
    mesh = g.loft(rings)
    normals = [normal for ring in rings for normal in skin_normals(curves, ring[0][0], ring, bounds)]
    per_ring = len(rings[0])
    mesh["corner_normals"] = [
        None if i % per_ring in closure_edges else [normals[j] for j in face]
        for i, face in enumerate(mesh["faces"][:-2])
    ] + [None, None]
    return mesh


def side_points(curves, fs, z0, z1, count):
    """`count + 1` points up the right side of the section at `fs`, from height `z0` to `z1`.

    None for `z0` is the keel, None for `z1` the crown.
    """
    hw, zm, top, bottom, n = section_at(curves, fs)
    theta = lambda z, default: default if z is None else g.theta_at_height(zm, top, bottom, n, min(max(z, bottom), top))
    a, b = theta(z0, -90.0), theta(z1, 90.0)
    out = []
    for k in range(count + 1):
        y, z = g.superellipse_point(hw, zm, top, bottom, n, g.lerp(a, b, k / count))
        out.append((fs, y, z))
    return out


def ring_from_right(right, across=0):
    """A closed ring from points up the right side, mirrored down the left.

    Ends of `right` on the centreline are shared with the left. Where an
    end is off the centreline, `across` points on a straight line join it
    to its mirror image: a flat deck or base.
    """
    on_centre = lambda p: abs(p[1]) < 1e-3
    left = [mirror_point(p) for p in reversed(right)]
    if on_centre(right[0]):
        left = left[:-1]
    if on_centre(right[-1]):
        left = left[1:]
    bridge = lambda a, b: [g.lerp3(a, b, k / (across + 1)) for k in range(1, across + 1)]
    if not on_centre(right[-1]):
        return right + bridge(right[-1], left[0]) + left
    if not on_centre(right[0]):
        return right + left + bridge(left[-1], right[0])
    return right + left


# Bands up one side of the fuselage, keel to crown: belly, accent stripe,
# side, and above the sill line (windscreen or canopy where there is one).
BANDS = [7, 2, 7, 10]


def band_heights(airframe, curves, fs, upper):
    """The stripe's edges and `upper`, kept inside the section and in order."""
    hw, zm, top, bottom, n = section_at(curves, fs)
    span = top - bottom
    out, floor = [], bottom + 0.08 * span
    for z in airframe["fuselage"]["stripe"]["wl"] + [upper]:
        floor = min(max(z, floor), top - 0.04 * span)
        out.append(floor)
        floor += 0.03 * span
    return out


def body_ring(airframe, curves, fs, upper):
    """A full section split at the stripe and at `upper`, the start of the top band."""
    lo, hi, upper = band_heights(airframe, curves, fs, upper)
    heights = [None, lo, hi, upper, None]
    right = []
    for (z0, z1), n in zip(zip(heights, heights[1:]), BANDS):
        right += side_points(curves, fs, z0, z1, n)[:-1]
    right += side_points(curves, fs, upper, None, 1)[-1:]
    return ring_from_right(right)


def upper_band(airframe, curves, fs):
    """Where the top band starts: the sill under glass, otherwise high on the side."""
    canopy = airframe["fuselage"]["canopy"]
    hw, zm, top, bottom, n = section_at(curves, fs)
    start, end = canopy["windscreen"][0], canopy["canopy"][1]
    sill = g.polyline(canopy["sill"], min(max(fs, start), end))
    # Outside the glazing, ease the sampling row back to the shoulder.
    # Its height there only controls tessellation; it carries no paint edge.
    t = min(1.0, max(start - fs, fs - end, 0.0) / 450.0)
    return g.lerp(min(sill, top - 0.03 * (top - bottom)), zm + 0.6 * (top - zm), t * t * (3 - 2 * t))


def body_materials(airframe, stations, bands, glazed):
    """Face materials of a loft of `body_ring`s: per band, with glass on the top band where `glazed(fs)`."""
    stripe = airframe["fuselage"]["stripe"]
    per_side = sum(bands)
    out = []
    for a, b in zip(stations, stations[1:]):
        mid = (a + b) / 2
        for i in range(2 * per_side):
            band, _ = g.band_of_face(i, bands)
            if band == 3 and glazed(mid):
                out.append("glass")
            elif band == 1 and stripe["fs"][0] <= mid <= stripe["fs"][1]:
                out.append("paint_accent")
            else:
                out.append("paint_base")
    return out + ["paint_base", "paint_base"]


def fuselage_stations(airframe, first, last, step=120.0):
    fus = airframe["fuselage"]
    canopy = fus["canopy"]
    marks = sorted({s[0] for s in fus["profile"]["sections"]} | set(canopy["windscreen"])
                   | set(canopy["canopy"]) | set(fus["stripe"]["fs"]))
    return g.subdivide([fs for fs in marks if first <= fs <= last], step)


def fuselage(airframe):
    """Fuselage skin in three closed pieces: ahead of the canopy, under it (open to a dark
    cockpit deck at the sill), and behind it; with the dorsal and ventral fins and the tail light."""
    fus = airframe["fuselage"]
    canopy, profile = fus["canopy"], fus["profile"]
    curves = fuselage_curves(airframe)
    first, last = profile["sections"][0][0], profile["sections"][-1][0]
    c0, c1 = canopy["canopy"]
    in_windscreen = lambda fs: canopy["windscreen"][0] <= fs <= canopy["windscreen"][1]

    def full(a, b):
        sts = fuselage_stations(airframe, a, b, step=60.0)
        rings = [body_ring(airframe, curves, fs, upper_band(airframe, curves, fs)) for fs in sts]
        mesh = skin_loft(curves, rings, (first, last))
        return with_faces(mesh, body_materials(airframe, sts, BANDS, in_windscreen))

    # Under the canopy: the three lower bands, then a flat deck across at the sill.
    lower = BANDS[:3]
    deck = 6

    def cockpit_ring(fs):
        lo, hi, sill = band_heights(airframe, curves, fs, upper_band(airframe, curves, fs))
        heights = [None, lo, hi, sill]
        right = []
        for (z0, z1), n in zip(zip(heights, heights[1:]), lower):
            right += side_points(curves, fs, z0, z1, n)[:-1]
        right += side_points(curves, fs, hi, sill, 1)[-1:]
        return ring_from_right(right, across=deck)

    sts = fuselage_stations(airframe, c0, c1)
    rings = [cockpit_ring(fs) for fs in sts]
    per_ring = len(rings[0])
    side = sum(lower)
    deck_edges = range(side, side + deck + 1)
    cockpit = skin_loft(curves, rings, (first, last), deck_edges)
    cockpit_faces = []
    for a, b in zip(sts, sts[1:]):
        mid = (a + b) / 2
        for i in range(per_ring):
            # Right side keel to sill, the deck, then the left side sill to keel.
            if i in deck_edges:
                cockpit_faces.append("cockpit_dark")
                continue
            band, _ = g.band_of_face(i if i < side else per_ring - 1 - i, lower)
            accent = band == 1 and fus["stripe"]["fs"][0] <= mid <= fus["stripe"]["fs"][1]
            cockpit_faces.append("paint_accent" if accent else "paint_base")
    cockpit_faces += ["paint_base", "paint_base"]

    # Dorsal and ventral fins: plates between the fuselage and their outlines.
    def plate(outline, thickness):
        return g.loft([[(fs, side * thickness / 2, wl) for fs, wl in outline] for side in (-1, 1)])

    top, bottom = curves["top"], curves["bottom"]
    dorsal = fus["dorsal"]["outline"]
    fin_le = line([(wl, fs) for wl, fs in airframe["fin"]["leading_edge"]])
    root_fs = fin_le(airframe["fin"]["root_wl"])
    for _ in range(8):  # where the fin's leading edge meets the spine
        root_fs = fin_le(top(root_fs))
    dorsal_outline = (
        [(dorsal[0][0], top(dorsal[0][0]) - 15.0)] + [tuple(p) for p in dorsal[1:]]
        + [(root_fs, top(root_fs) - 25.0), (g.lerp(dorsal[0][0], root_fs, 0.5), top(g.lerp(dorsal[0][0], root_fs, 0.5)) - 25.0)]
    )
    ventral = fus["ventral"]["outline"]
    v_first, v_last = ventral[0][0], ventral[-1][0]
    ventral_outline = (
        [(ventral[0][0], bottom(ventral[0][0]) + 15.0)] + [tuple(p) for p in ventral[1:]]
        + [(fs, bottom(fs) + 25.0) for fs in (g.lerp(v_first, v_last, 0.7), g.lerp(v_first, v_last, 0.35))]
    )
    end = (last, 0.0, fus["profile"]["sections"][-1][4])
    light = g.revolve([(0.0, profile["sections"][-1][3] * 0.9), (fus["profile"]["tail_light_fs"] - last - 15.0, 18.0),
                       (fus["profile"]["tail_light_fs"] - last, 0.0)],
                      (last, 0.0, profile["tail_light_wl"]), AFT, 12)
    return [
        full(first, c0),
        with_faces(cockpit, cockpit_faces),
        full(c1, last),
        piece("paint_base", plate(dorsal_outline, fus["dorsal"]["thickness"])),
        piece("paint_base", plate(ventral_outline, fus["ventral"]["thickness"])),
        piece("light_clear", light),
    ]


def canopy_part(airframe):
    """The canopy above the sill, closed underneath by a dark base, hinged along the right sill."""
    fus = airframe["fuselage"]
    canopy = fus["canopy"]
    curves = fuselage_curves(airframe)
    c0, c1 = canopy["canopy"]
    sts = fuselage_stations(airframe, c0, c1)
    across = 6
    around = BANDS[-1]

    def sill_at(fs):
        return band_heights(airframe, curves, fs, upper_band(airframe, curves, fs))[-1]

    def ring(fs):
        sill = sill_at(fs)
        return ring_from_right(side_points(curves, fs, sill, None, around), across=across)

    rings = [ring(fs) for fs in sts]
    per_ring = len(rings[0])
    base_edges = range(2 * around, per_ring)
    sections = fus["profile"]["sections"]
    mesh = skin_loft(curves, rings, (sections[0][0], sections[-1][0]), base_edges)
    arch = canopy["frame_fs"]
    faces = []
    for a, b in zip(sts, sts[1:]):
        mid = (a + b) / 2
        framed = arch[0] - 60.0 <= mid <= arch[1] + 60.0
        for i in range(per_ring):
            if i in base_edges:
                faces.append("cockpit_dark")
            else:
                faces.append("paint_frame" if framed else "glass")
    faces += ["paint_frame", "paint_frame"]

    def hinge_point(fs):
        sill = sill_at(fs)
        return side_points(curves, fs, sill, sill + 1.0, 1)[0]

    front, rear = (hinge_point(fs) for fs in canopy["hinge_fs"])
    axis = g.unit(g.sub(front, rear))
    return part("canopy", g.lerp3(front, rear, 0.5), [with_faces(mesh, faces)],
                articulation=articulation(airframe, "canopy", axis))


def exhausts(airframe):
    ex = airframe["fuselage"]["exhaust"]
    path = [tuple(p) for p in ex["path"]]
    radius = ex["radius"]

    def section(i):
        a, b = path[max(i - 1, 0)], path[min(i + 1, len(path) - 1)]
        u, v = g.perpendicular(g.unit(g.sub(b, a)))
        return g.ellipse(u, v, radius, radius * 0.8, 12)

    stub = g.tube(path, section)
    pieces = [piece("exhaust_metal", stub)]
    return part("exhaust", path[0], pieces + mirror_pieces(pieces))


# --- wing ----------------------------------------------------------------

def wing_frame(airframe):
    """Functions of butt line for the right-hand wing."""
    wing = airframe["wing"]
    plan, sec, dih = wing["planform"], wing["section"], wing["dihedral"]
    le, te = line(plan["leading_edge"]), line(plan["trailing_edge"])
    thickness = lambda bl: g.polyline(sec["thickness"], bl)
    incidence = lambda bl: g.polyline(sec["incidence"], bl)
    le_wl = lambda bl: dih["root_leading_edge_wl"] + (bl - dih["root_bl"]) * tan(dih["angle"])
    return le, te, thickness, incidence, le_wl


def wing_station(airframe, bl, chord_scale=1.0, lift=0.0):
    """The wing section at butt line `bl`, right-hand wing. `chord_scale` shrinks it towards
    the trailing edge, `lift` raises it (the tip fairing)."""
    sec = airframe["wing"]["section"]
    le, te, thickness, incidence, le_wl = wing_frame(airframe)
    inc = math.radians(incidence(bl))
    chord = (te(bl) - le(bl)) / math.cos(inc)
    lead = (le(bl), bl, le_wl(bl) + lift)
    chord_dir = (math.cos(inc), 0.0, -math.sin(inc))
    trailing = g.add(lead, g.scale(chord_dir, chord))
    c = chord * chord_scale
    return {
        "le": g.sub(trailing, g.scale(chord_dir, c)),
        "chord": c,
        "chord_dir": chord_dir,
        "up": (math.sin(inc), 0.0, math.cos(inc)),
        "section": g.naca4(sec["camber"], sec["camber_position"], thickness(bl)),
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
    front = line(aileron["front"])
    aileron_x = lambda bl: fraction_at_fs(station(bl), front(bl))
    flap_span = g.subdivide([flap["inboard_bl"], flap["outboard_bl"]], 400.0)
    aileron_span = g.subdivide([aileron["inboard_bl"], aileron["outboard_bl"]], 350.0)
    spoiler_span = g.subdivide([spoiler["inboard_bl"], spoiler["outboard_bl"]], 300.0)

    # The tip fairing: chords shrinking from the leading edge along a quarter
    # ellipse, the trailing edge straight, the end turned up.
    tip_len = plan["tip_end_bl"] - plan["tip_bl"]

    def tip(f):
        k = max(0.1, math.sqrt(max(0.0, 1.0 - f ** 2)))
        return wing_station(airframe, plan["tip_bl"] + f * tip_len, chord_scale=k,
                            lift=plan["tip_upturn"] * f ** 2)

    tip_mesh = g.surface([tip(f) for f in (0.0, 0.3, 0.55, 0.75, 0.88, 0.96, 1.0)], chordwise=14)
    end = tip(1.0)
    light_at = chord_point(end, 0.5)
    light = g.revolve([(-40.0, 30.0), (0.0, 34.0), (wing["nav_light"]["protrusion"] - 6.0, 22.0),
                       (wing["nav_light"]["protrusion"], 0.0)], light_at, RIGHT, 10)

    fixed = [
        piece("paint_base", g.surface([station(plan["root_bl"]), station(flap["inboard_bl"])], chordwise=16)),
        piece("paint_base", g.surface([station(bl) for bl in flap_span], x1=flap["nose_fraction"], chordwise=16)),
        piece("paint_base", g.surface([station(bl, x1=aileron_x(bl)) for bl in aileron_span], chordwise=16)),
        piece("paint_base", tip_mesh),
        piece("nav_green" if side > 0 else "nav_red", light),
    ]
    flap_pieces = [piece("paint_base", g.surface([station(bl) for bl in flap_span], x0=flap["nose_fraction"], chordwise=8))]

    # Flap hinge brackets: a fixed fairing under the wing down to the pivot,
    # and an arm from the pivot up into the flap.
    brackets = flap["brackets"]

    def under(st, x):
        _, lower = st["section"]
        return chord_point(st, x, lower(x) * st["chord"])

    def plate(points, bl):
        t = brackets["thickness"] / 2
        return g.loft([[(p[0], bl + d, p[2]) for p in points] for d in (-t, t)])

    for bl in brackets["bl"]:
        st = station(bl)
        pivot = chord_point(st, flap["pivot_fraction"], -flap["pivot_below"])
        fixed.append(piece("paint_base", plate(
            [under(st, brackets["fairing_from"]), under(st, flap["nose_fraction"]),
             g.add(pivot, (40.0, 0.0, 30.0)), g.add(pivot, (-40.0, 0.0, -25.0))], bl)))
        flap_pieces.append(piece("paint_base", plate(
            [g.add(pivot, (-30.0, 0.0, 0.0)), under(st, flap["nose_fraction"] + 0.03),
             under(st, flap["nose_fraction"] + 0.12), g.add(pivot, (30.0, 0.0, -20.0))], bl + brackets["thickness"])))
    aileron_pieces = [piece("paint_base", g.surface([station(bl, x0=aileron_x(bl)) for bl in aileron_span], chordwise=8))]

    # The spoiler: a thin plate lying on the upper surface.
    def spoiler_station(bl):
        st = station(bl)
        upper, _ = st["section"]
        t = spoiler["thickness"] / st["chord"]
        return {**st, "section": (lambda x: upper(x) + t, upper),
                "x0": fraction_at_fs(st, spoiler["front_fs"]), "x1": fraction_at_fs(st, spoiler["rear_fs"])}

    spoiler_pieces = [piece("paint_base", g.surface([spoiler_station(bl) for bl in spoiler_span], chordwise=4))]

    # Hinge lines, inboard end to outboard end on the right-hand wing.
    def on_surface(st, x):
        upper, _ = st["section"]
        return chord_point(st, x, upper(x) * st["chord"])

    flap_line = [chord_point(station(bl), flap["pivot_fraction"], -flap["pivot_below"]) for bl in (flap_span[0], flap_span[-1])]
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

def tail_station(airframe, bl):
    """The horizontal tail section at butt line `bl`, stabilizer and elevator as one aerofoil."""
    stab, elev = airframe["stabilizer"], airframe["elevator"]
    le, te = line(stab["leading_edge"]), line(elev["trailing_edge"])
    tip_start = stab["leading_edge"][-1][0]
    if bl <= tip_start:
        lead = le(bl)
    else:
        # Rounded tip: the leading edge runs back along a quarter ellipse.
        f = (bl - tip_start) / (stab["tip_bl"] - tip_start)
        lead = le(tip_start) + (stab["tip_leading_edge_fs"] - le(tip_start)) * (1.0 - math.sqrt(max(0.0, 1.0 - f ** 2)))
    chord = te(bl) - lead
    thickness = g.lerp(stab["thickness_ratio"], stab["tip_thickness_ratio"], min(1.0, bl / stab["tip_bl"]))
    horn = bl >= elev["horn_bl"]
    split = elev["horn_front_fs"] if horn else stab["hinge_fs"]
    # Set at its incidence about the hinge line.
    inc = math.radians(stab.get("incidence", 0.0))
    return {
        "le": (lead, bl, stab["wl"] + (stab["hinge_fs"] - lead) * math.tan(inc)),
        "chord": chord / math.cos(inc),
        "chord_dir": (math.cos(inc), 0.0, -math.sin(inc)),
        "up": (math.sin(inc), 0.0, math.cos(inc)),
        "section": g.naca4(0.0, 0.4, thickness * min(1.0, 900.0 / chord) ** 0.3),
        "split": min(max((split - lead) / chord, 0.01), 0.97),
    }


def tail_parts(airframe):
    stab, elev, tab = airframe["stabilizer"], airframe["elevator"], airframe["elevator_tab"]
    station = lambda bl: tail_station(airframe, bl)
    tip_start = stab["leading_edge"][-1][0]
    inner_end = elev["horn_bl"] - 0.5   # just inboard of the horn, where the split is still the hinge
    stab_levels = g.subdivide([0.0, elev["root_bl"], tab["inboard_bl"], tab["outboard_bl"], inner_end], 400.0)
    horn_levels = [elev["horn_bl"], tip_start] + [g.lerp(tip_start, stab["tip_bl"], f) for f in (0.4, 0.7, 0.9, 1.0)]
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
        piece("paint_base", g.surface([cut(bl, 0.0, station(bl)["split"]) for bl in [elev["horn_bl"], tip_start]], chordwise=14)),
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
                 stab["wl"] + (stab["hinge_fs"] - tab["front_fs"]) * math.tan(math.radians(stab.get("incidence", 0.0))))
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
    le = line([(w, fs) for w, fs in fin["leading_edge"]])
    te = line([(w, fs) for fs, w in r["trailing_edge"]])
    hinge = line([(w, fs) for fs, w in r["hinge"]])
    top_wl = fin["leading_edge"][-1][0]
    (front_fs, front_wl), (rear_fs, rear_wl) = fin["top_front"], fin["top_rear"]
    if wl <= top_wl:
        lead = le(wl)
    elif wl <= front_wl:
        # Round the leading edge into the top.
        f = (wl - top_wl) / (front_wl - top_wl)
        lead = le(top_wl) + (front_fs - le(top_wl)) * (1.0 - math.sqrt(max(0.0, 1.0 - f ** 2)))
    else:
        lead = front_fs + (rear_fs - front_fs) * (wl - front_wl) / (rear_wl - front_wl)
    trail = te(max(wl, r["bottom_wl"]))
    chord = max(trail - lead, 30.0)
    thickness = g.lerp(fin["thickness_ratio"], fin["tip_thickness_ratio"], (wl - fin["root_wl"]) / (rear_wl - fin["root_wl"]))
    return {
        "le": (trail - chord, 0.0, wl),
        "chord": chord,
        "chord_dir": AFT,
        "up": RIGHT,
        "section": g.naca4(0.0, 0.4, thickness * min(1.0, 1100.0 / chord) ** 0.3),
        "hinge": min(max((hinge(wl) - (trail - chord)) / chord, 0.01), 0.97),
    }


def fin_parts(airframe):
    fin, r, tab = airframe["fin"], airframe["rudder"], airframe["rudder_tab"]
    station = lambda wl: fin_station(airframe, wl)
    top = fin["top_rear"][1]
    below = [fin["root_wl"], r["bottom_wl"]]
    fin_levels = g.subdivide([r["bottom_wl"], r["horn_wl"]], 300.0)
    horn_levels = [r["horn_wl"]] + [g.lerp(r["horn_wl"], top, f) for f in (0.25, 0.5, 0.75, 0.92, 1.0)]
    rudder_levels = g.subdivide([r["bottom_wl"], tab["bottom_wl"], tab["top_wl"], r["horn_wl"]], 300.0)
    tab_x = lambda wl: (tab["front_fs"] - station(wl)["le"][0]) / station(wl)["chord"]
    cut = lambda wl, x0, x1: {**station(wl), "x0": x0, "x1": x1}

    fixed = [
        piece("paint_base", g.surface([cut(wl, 0.0, 1.0) for wl in below], chordwise=14)),
        piece("paint_base", g.surface([cut(wl, 0.0, station(wl)["hinge"]) for wl in fin_levels], chordwise=14)),
    ]
    below_tab = [wl for wl in rudder_levels if wl <= tab["bottom_wl"]]
    above_tab = [wl for wl in rudder_levels if wl >= tab["top_wl"]]
    beside_tab = [wl for wl in rudder_levels if tab["bottom_wl"] <= wl <= tab["top_wl"]]
    rudder = [
        piece("paint_base", g.surface([cut(wl, station(wl)["hinge"], 1.0) for wl in below_tab], chordwise=6)),
        piece("paint_base", g.surface([cut(wl, station(wl)["hinge"], tab_x(wl)) for wl in beside_tab], chordwise=6)),
        piece("paint_base", g.surface([cut(wl, station(wl)["hinge"], 1.0) for wl in above_tab], chordwise=6)),
        # The mass balance horn: the whole top of the tail.
        piece("paint_accent", g.surface([cut(wl, 0.0, 1.0) for wl in horn_levels], chordwise=12)),
    ]
    tab_mesh = [piece("paint_base", g.surface([cut(wl, tab_x(wl), 1.0) for wl in (tab["bottom_wl"], tab["top_wl"])], chordwise=3))]
    (h0, w0), (h1, w1) = r["hinge"]
    hinge_axis = g.unit((h0 - h1, 0.0, w0 - w1))   # downwards along the hinge: positive turns the trailing edge left
    hinge_at = lambda wl: (h0 + (h1 - h0) * (wl - w0) / (w1 - w0), 0.0, wl)
    tab_mid = (tab["bottom_wl"] + tab["top_wl"]) / 2
    return [
        part("fin", (station(fin["root_wl"])["le"][0], 0.0, fin["root_wl"]), fixed),
        part("rudder", hinge_at((r["bottom_wl"] + top) / 2), rudder, parent="fin",
             articulation=articulation(airframe, "rudder", hinge_axis)),
        part("rudder_tab", (tab["front_fs"], 0.0, tab_mid), tab_mesh, parent="rudder",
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
    hub = (t["hub_fs"], 0.0, t["hub_wl"])
    # Distances along the axis to the spinner tip and base, from their stations.
    ahead = (t["hub_fs"] - t["spinner_tip_fs"]) / -axis[0]
    behind = (t["spinner_base_fs"] - t["hub_fs"]) / -axis[0]
    radius = t["spinner_radius"]
    spinner = g.revolve(
        [(-behind - 10.0, radius * 0.97), (-behind, radius)]
        + [(ahead * f, radius * math.sqrt(max(0.0, 1.0 - f ** 1.9))) for f in (0.0, 0.2, 0.4, 0.6, 0.75, 0.87, 0.95, 1.0)],
        hub, axis, 28,
    )

    tip_radius = prop["diameter"] / 2
    # Pitch (advance per turn) that gives the published minimum blade angle at its station.
    pitch = 2 * math.pi * blade["pitch_station"] * tan(prop["pitch_min"])
    up = g.unit(g.cross(g.cross(axis, UP), axis))      # the first blade points up, square to the shaft

    def blade_station(r, radial, along):
        f = r / tip_radius
        chord = blade["max_chord"] * max(0.15, math.sin(math.pi * min(1.0, 0.25 + 0.85 * f)) ** 0.7) * (0.75 if f < 0.3 else 1.0)
        # Scimitar sweep: the blade curves back against its rotation towards the tip.
        sweep = blade["tip_sweep"] * max(0.0, (f - 0.45) / 0.55) ** 2
        turn = -sweep / r
        rad = g.rotate(radial, axis, turn)
        motion = g.cross(axis, rad)
        beta = math.atan2(pitch, 2 * math.pi * r)
        chord_dir = g.add(g.scale(motion, -math.cos(beta)), g.scale(axis, -math.sin(beta)))
        centre = g.add(hub, g.add(g.scale(rad, r), g.scale(axis, along)))
        return {
            "le": g.sub(centre, g.scale(chord_dir, 0.4 * chord)),
            "chord": chord,
            "chord_dir": chord_dir,
            "up": g.add(g.scale(axis, math.cos(beta)), g.scale(motion, -math.sin(beta))),
            "section": g.naca4(0.03, 0.4, g.lerp(0.20, 0.06, f)),
        }

    radii = [radius * 0.7] + [tip_radius * f for f in (0.3, 0.42, 0.55, 0.67, 0.78, 0.87, 0.93, 0.97, 0.99, 1.0)]
    blades = []
    for k in range(prop["blades"]):
        radial = g.rotate(up, axis, 2 * math.pi * k / prop["blades"])
        blades.append(piece("propeller_black", g.surface([blade_station(r, radial, -40.0) for r in radii], chordwise=6)))
    return part("propeller", hub, [piece("spinner", spinner)] + blades,
                articulation=articulation(airframe, "propeller", axis))


# --- landing gear --------------------------------------------------------

def wheel(centre, diameter, width):
    """Tyre and hub, turning about the butt line through `centre`."""
    r, w = diameter / 2, width / 2
    rim = r * 0.5
    tyre = g.revolve(
        [(-w * 0.8, rim), (-w, rim * 1.2), (-w * 0.95, r * 0.85), (-w * 0.6, r * 0.98), (0.0, r),
         (w * 0.6, r * 0.98), (w * 0.95, r * 0.85), (w, rim * 1.2), (w * 0.8, rim)],
        centre, RIGHT, 24,
    )
    hub = g.revolve([(-w * 0.86, 0.0), (-w * 0.84, rim), (w * 0.84, rim), (w * 0.86, 0.0)], centre, RIGHT, 16)
    return [piece("rubber", tyre), piece("gear_white", hub)]


def cylinder(a, b, radius, segments=12):
    return g.revolve([(0.0, radius), (g.norm(g.sub(b, a)), radius)], a, g.sub(b, a), segments)


def box(centre, half):
    """An axis-aligned box."""
    (x, y, z), (a, b, c) = centre, half
    corners = [(x + i * a, y + j * b, z + k * c) for i in (-1, 1) for j in (-1, 1) for k in (-1, 1)]
    faces = [(0, 1, 3, 2), (4, 6, 7, 5), (0, 4, 5, 1), (2, 3, 7, 6), (0, 2, 6, 4), (1, 5, 7, 3)]
    return {"vertices": corners, "faces": faces}


def gear_parts(airframe):
    gear, tires, legs, doors = airframe["gear"], airframe["gear"]["tires"], airframe["gear"]["legs"], airframe["gear"]["doors"]
    curves = fuselage_curves(airframe)

    # Nose gear: a leg folding aft about the trunnion, a strut sliding in it, the wheel.
    top, axle = tuple(gear["nose_trunnion"]), tuple(gear["nose_axle"])
    nr, nw = tires["nose_diameter"] / 2, tires["nose_width"]
    fork_top = g.add(axle, (0.0, 0.0, nr + 40.0))
    leg_dir = g.unit(g.sub(fork_top, top))
    along = lambda t: g.lerp3(top, fork_top, t)
    fork = [
        mesh
        for side in (-1.0, 1.0)
        for mesh in (
            cylinder(g.add(fork_top, (0.0, side * 15.0, 0.0)), g.add(fork_top, (0.0, side * (nw / 2 + 25.0), -10.0)), 16.0, 8),
            cylinder(g.add(fork_top, (0.0, side * (nw / 2 + 25.0), -10.0)), g.add(axle, (0.0, side * (nw / 2 + 25.0), 0.0)), 14.0, 8),
        )
    ]
    nose = [
        part("nose_gear", top, [piece("gear_white", cylinder(along(-0.02), along(0.55), legs["nose_leg_radius"] * 1.3))],
             articulation=articulation(airframe, "nose_gear", LEFT)),
        part("nose_strut", fork_top,
             [piece("gear_white", cylinder(along(0.3), along(1.0), legs["nose_leg_radius"]))] + [piece("gear_white", m) for m in fork],
             parent="nose_gear", articulation=articulation(airframe, "nose_strut", g.scale(leg_dir, -1.0))),
        part("nose_wheel", axle, wheel(axle, tires["nose_diameter"], nw),
             parent="nose_strut", articulation=articulation(airframe, "nose_wheel", LEFT)),
    ]

    # Nose bay doors, hinged along the bay's edges, hanging open.
    f0, f1 = doors["nose_bay_fs"]
    hw = doors["nose_bay_half_width"]
    belly = min(curves["bottom"](f0), curves["bottom"](f1))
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

    # Main gear: a leg folding inwards about a fore-and-aft trunnion, a strut
    # sliding in it, the wheel outboard; a fairing on the leg's outer side.
    def main(side):
        name = "right" if side > 0 else "left"
        flip = (lambda p: p) if side > 0 else mirror_point
        sided = (lambda pieces: pieces) if side > 0 else mirror_pieces
        trunnion, axle = tuple(gear["main_trunnion"]), tuple(gear["main_axle"])
        mr, mw = tires["main_diameter"] / 2, tires["main_width"]
        foot = g.add(axle, (0.0, -mw / 2 - legs["main_leg_radius"] - 10.0, 0.0))
        leg_dir = g.unit(g.sub(foot, trunnion))
        along = lambda t: g.lerp3(trunnion, foot, t)
        width, thick = legs["main_fairing"]
        fairing_top, fairing_bottom = along(0.08), g.sub(axle, (0.0, 0.0, -mr - 30.0))
        fairing = box(((fairing_top[0]), foot[1] + legs["main_leg_radius"] + thick, (fairing_top[2] + fairing_bottom[2]) / 2),
                      (width / 2, thick / 2, (fairing_top[2] - fairing_bottom[2]) / 2))
        upper = [piece("gear_white", cylinder(along(-0.03), along(0.6), legs["main_leg_radius"] * 1.25)),
                 piece("paint_base", fairing)]
        lower = [piece("gear_white", cylinder(along(0.4), foot, legs["main_leg_radius"])),
                 piece("gear_white", cylinder(foot, g.add(axle, (0.0, mw / 2, 0.0)), 22.0, 8))]
        return [
            part("main_gear_" + name, flip(trunnion), sided(upper),
                 articulation=articulation(airframe, "main_gear_" + name, FORWARD if side > 0 else AFT)),
            part("main_strut_" + name, flip(foot), sided(lower), parent="main_gear_" + name,
                 articulation=articulation(airframe, "main_strut_" + name, flip(g.scale(leg_dir, -1.0)))),
            part("main_wheel_" + name, flip(axle), sided(wheel(axle, tires["main_diameter"], mw)),
                 parent="main_strut_" + name, articulation=articulation(airframe, "main_wheel_" + name, LEFT)),
        ]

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

    return nose + [door(-1), door(1), well_door(1), well_door(-1)] + main(1) + main(-1)


def airbrake_part(airframe):
    ab = airframe["airbrake"]
    bottom = fuselage_curves(airframe)["bottom"]
    f0, f1 = ab["hinge_fs"], ab["hinge_fs"] + ab["length"]
    stations = g.subdivide([f0, f1], 160.0)
    rings = [[(fs, y, bottom(fs) - dz) for y, dz in
              ((-ab["half_width"], 2.0), (ab["half_width"], 2.0), (ab["half_width"], 2.0 + ab["thickness"]), (-ab["half_width"], 2.0 + ab["thickness"]))]
             for fs in stations]
    hinge = (f0, 0.0, bottom(f0) - 2.0 - ab["thickness"] / 2)
    return part("airbrake", hinge, [piece("paint_base", g.loft(rings))],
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
    position light in the tail cone, and landing and taxi lights under
    the wing roots. Model frame; the fixtures' photometry is the
    `lights` crate's. The strobes' rate and the landing lights' places
    and beams are rules: no figure for them was read."""
    plan, wing = airframe["wing"]["planform"], airframe["wing"]
    tip_len = plan["tip_end_bl"] - plan["tip_bl"]
    end = wing_station(airframe, plan["tip_bl"] + tip_len, chord_scale=0.1, lift=plan["tip_upturn"])
    light_at = chord_point(end, 0.5)
    profile = airframe["fuselage"]["profile"]
    forward = [0.0, 0.0, -1.0]

    def down(degrees):
        return [0.0, -math.sin(math.radians(degrees)), -math.cos(math.radians(degrees))]

    out = []
    for side, sign in (("left", -1.0), ("right", 1.0)):
        at = to_model(light_at[0], sign * (light_at[1] + wing["nav_light"]["protrusion"]), light_at[2])
        out.append({"fixture": {"kind": "position", "side": side}, "position": at, "axis": forward, "switch": "exterior", "source": "the wingtip's light fairing, [wing.nav_light]"})
        out.append({"fixture": {"kind": "anticollision", "white": True, "rate": 50.0}, "position": at, "axis": forward, "switch": "exterior", "source": "in the wingtip's light fairing: rule"})
    out.append({"fixture": {"kind": "position", "side": "aft"}, "position": to_model(profile["tail_light_fs"], 0.0, profile["tail_light_wl"]),
                "axis": forward, "switch": "exterior", "source": "[fuselage.profile] tail_light_fs and tail_light_wl"})
    root = wing_station(airframe, plan["root_bl"] + 600.0)
    le = chord_point(root, 0.15)
    for name, bl, degrees, peak, half in (("landing", -1.0, 3.0, 150000.0, 5.0), ("taxi", 1.0, 7.0, 40000.0, 12.0)):
        out.append({"fixture": {"kind": "beam", "peak": peak, "half": half}, "position": to_model(le[0], bl * le[1], le[2] - 60.0), "axis": down(degrees),
                    "switch": "landing", "source": "the {} light under the wing root: place and beam are rules".format(name)})
    return out


def build(airframe):
    """The whole airplane as a model description."""
    parts = (
        [part("fuselage", (airframe["datum"]["firewall_fs"], 0.0, 0.0), fuselage(airframe)),
         canopy_part(airframe),
         exhausts(airframe)]
        + wing_parts(airframe, 1)
        + wing_parts(airframe, -1)
        + tail_parts(airframe)
        + fin_parts(airframe)
        + [propeller_part(airframe), airbrake_part(airframe)]
        + gear_parts(airframe)
    )
    return {
        "name": "pc21",
        "unit_scale": airframe["units"]["length_m"],
        "metadata": metadata(airframe),
        "materials": airframe["livery"]["materials"],
        "parts": parts,
    }
