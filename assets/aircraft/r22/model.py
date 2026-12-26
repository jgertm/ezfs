"""The Robinson R22 Beta II as a model description.

`build(airframe)` is a pure function from the parsed airframe.toml to the
plain-data description documented in tools/blender/ezfs_blender/
description.py. Everything is in the station frame, in the airframe file's
units (inches): x is the fuselage station (aft), y the butt line (right),
z the waterline (up).

Every dimension of the outline comes from airframe.toml, which records its
source. What is left in this file is shape: how many points, how round an
end is, and the small parts that no drawing gives a dimension for.

The main rotor hangs from two hinges at the teeter bolt, which tilt the
plane it turns in against the mast: `main_rotor_tilt_aft` and
`main_rotor_tilt_right`.
"""

import math

from ezfs_blender import geometry as g
from ezfs_blender.light_aircraft import (
    AFT, FORWARD, LEFT, RIGHT, UP, articulation, cabin_lining, cylinder, fuselage_curves, fuselage_section, fuselage_theta,
    mirror_pieces, on_skin, part, piece, seam, window, with_skin_normals,
)

# How the cabin is made: light_aircraft.py.
CABIN = {"panes": {"windshield": 14, "door_window": 6, "lower_window": 4}, "lining_end": 94.6, "deck_end": 121.0, "floor": 19.5}

# The segments of one side of a ring of the skin: up to the sill and above it.
AROUND = [13, 12]

# The cockpit view leaves out what is higher than this between the cabin and the engine: just below the eye.
OPEN_WL = 54.0


def box(low, high):
    """An upright box between two corners."""
    (x0, y0, z0), (x1, y1, z1) = low, high
    ring = lambda x: [(x, y0, z0), (x, y1, z0), (x, y1, z1), (x, y0, z1)]
    return g.loft([ring(x0), ring(x1)])


def prism(outline, bl0, bl1):
    """A solid with one outline of [FS, WL] from butt line to butt line."""
    return g.loft([[(x, y, z) for x, z in outline] for y in (bl0, bl1)])


def rounded(outline, size, points=4):
    """An outline of [a, b] with its corners cut round, `size` along each edge."""
    out = []
    for before, at, after in zip(outline[-1:] + outline[:-1], outline, outline[1:] + outline[:1]):
        towards = lambda p: tuple(a + (b - a) * min(0.5, size / math.dist(at, p)) for a, b in zip(at, p))
        start, end = towards(before), towards(after)
        for k in range(points + 1):
            t = k / points
            out.append(tuple((1 - t) ** 2 * a + 2 * t * (1 - t) * b + t * t * c for a, b, c in zip(start, at, end)))
    return out


def bent_tube(path, radius, segments=10):
    """A round tube along a path in one plane or nearly."""
    def section(i):
        a, b = path[max(i - 1, 0)], path[min(i + 1, len(path) - 1)]
        along = g.unit(g.sub(b, a))
        u = g.unit(g.cross(along, RIGHT if abs(along[1]) < 0.9 else UP))
        return g.ellipse(u, g.unit(g.cross(along, u)), radius, radius, segments)

    return g.tube(path, section)


# --- cabin ---------------------------------------------------------------

def skin_stations(airframe):
    profile = airframe["fuselage"]["profile"]["sections"]
    first, last = profile[0][0], profile[-1][0]
    marks = {s[0] for s in profile} | {airframe["fuselage"]["cowling"]["firewall_fs"], 38.9, 39.6, 40.4, 41.2, 42.4}
    return g.subdivide(sorted(m for m in marks if first <= m <= last), 2.5)


def clipped(outline, wl, side):
    """What of a convex outline at one station is above a waterline, for `side` 1, or below it, for -1."""
    out = []
    for a, b in zip(outline, outline[1:] + outline[:1]):
        da, db = side * (a[2] - wl), side * (b[2] - wl)
        out += [a] if da >= 0 else []
        out += [tuple(g.lerp(p, q, da / (da - db)) for p, q in zip(a, b))] if (da >= 0) != (db >= 0) else []
    return out


def skin(airframe):
    """The painted skin: the cabin whole to the firewall, what is above the cowling's edge aft of it, and the panel below that.

    The second value is the top of the firewall.
    """
    curves, stations = fuselage_curves(airframe), skin_stations(airframe)
    cowling, sill = airframe["fuselage"]["cowling"], airframe["fuselage"]["glazing"]["sill"]
    wall = cowling["firewall_fs"]
    section = lambda fs: fuselage_section(curves, fs)
    theta = lambda fs, wl: fuselage_theta(curves, fs, wl)

    def ring(fs):
        return g.banded_ring(fs, section(fs), lambda wl: theta(fs, wl), [g.polyline(sill, fs)], AROUND)

    ahead = [fs for fs in stations if fs <= wall]
    cabin = g.loft([ring(fs) for fs in ahead])
    outside = lambda mesh, materials, caps: with_skin_normals(curves, {**mesh, "face_materials": materials}, len(mesh["faces"]) - caps)
    middle = lambda face: [sum(cabin["vertices"][i][k] for i in face) / len(face) for k in (0, 2)]
    # The windshield begins at the very front, where there is no side for a pane.
    foremost = lambda face: middle(face)[0] < 39.3 and middle(face)[1] > 29.4
    painted = ["glass" if foremost(face) else "paint_red" for face in cabin["faces"][:-1]]
    pieces = [outside(cabin, painted + ["steel_dark"], 2)]

    # Above the edge: up one side, over the crown and down the other. Closed below.
    edge = cowling["edge"]
    aft = [wall] + [fs for fs in stations if wall < fs < edge[-1][0]] + [edge[1][0], edge[-1][0]]

    def above(fs):
        low = theta(fs, g.polyline(edge, fs))
        side = [section(fs)(g.lerp(low, 90.0, k / 12)) for k in range(13)]
        return [(fs, y, z) for y, z in side] + [(fs, -y, z) for y, z in side[-2::-1]]

    upper = g.loft([above(fs) for fs in sorted(set(aft))], cap_start=False)
    around = len(above(wall))
    # The face from one edge to the other is the bay's roof.
    materials = ["steel_dark" if k % around == around - 1 else "paint_red" for k in range(len(upper["faces"]) - 1)] + ["steel_dark"]
    pieces.append({**upper, "face_materials": materials})
    # The firewall: the cockpit view leaves out what is above the seats.
    low, high = (clipped(above(wall), OPEN_WL, side) for side in (-1.0, 1.0))
    pieces.append(piece("steel_dark", {"vertices": low, "faces": [tuple(reversed(range(len(low))))]}))
    bulkhead = piece("steel_dark", {"vertices": high, "faces": [tuple(reversed(range(len(high))))]})

    # The panel beside the engine, a thin shell on the skin.
    low = cowling["panel"]
    rows = []
    for fs in g.subdivide([p[0] for p in low], 2.5):
        a, b = theta(fs, g.polyline(low, fs)), theta(fs, g.polyline(edge, fs) + 0.2)
        line = [g.lerp(a, b, k / 8) for k in range(9)]
        out = lambda t, inset: (fs, section(fs)(t)[0] - inset, section(fs)(t)[1])
        rows.append([out(t, 0.02) for t in line] + [out(t, 0.35) for t in line[::-1]])
    panel = g.loft(rows)
    pieces += [piece("paint_red", panel), piece("paint_red", g.mirrored(panel))]
    return pieces, bulkhead, curves, stations, [ring(fs) for fs in stations]


def windows(airframe, curves, stations):
    glazing = airframe["fuselage"]["glazing"]
    panes = [window(curves, stations, glazing[name], count) for name, count in CABIN["panes"].items()]
    return [piece("glass", with_skin_normals(curves, m, len(m["faces"]))) for pane in panes for m in (pane, g.mirrored(pane))]


def windshield_bow(airframe, curves, stations):
    """The strip between the two halves of the windshield, up the nose from the sill and over the top to the roof."""
    end = airframe["fuselage"]["glazing"]["windshield"]["lower"][-1][0]
    middle = lambda fs, theta: on_skin(curves, stations, fs, theta, 0.0)[::2]
    foot = [middle(fs, -90.0) for fs in stations if middle(fs, -90.0)[1] > 28.8 and fs < 42.0]
    path = foot[::-1] + [middle(fs, 90.0) for fs in stations if fs < end] + [middle(end, 90.0)]
    rows = []
    for k, (fs, wl) in enumerate(path):
        (x0, z0), (x1, z1) = path[max(k - 1, 0)], path[min(k + 1, len(path) - 1)]
        long = math.dist((x0, z0), (x1, z1))
        out = lambda d: (fs - d * (z1 - z0) / long, wl + d * (x1 - x0) / long)
        (xo, zo), (xi, zi) = out(0.32), out(-0.3)
        half = min(0.55, 0.6 * curves["section"](fs)[0])
        rows.append([(xo, half, zo), (xo, -half, zo), (xi, -half, zi), (xi, half, zi)])
    return piece("paint_red", g.loft(rows))


def fittings(airframe, curves, stations):
    """What is fixed to the skin: the hinges and handles of the doors, and the caps of the tanks."""
    spec = airframe["fuselage"]["fittings"]

    def pad(at, size, proud):
        """A small block on the starboard skin, its edges cut."""
        fs, wl = at
        (a, b) = (size[0] / 2, size[1] / 2)
        ring = lambda k, out: [on_skin(curves, stations, fs + x * k * a, fuselage_theta(curves, fs + x * k * a, wl + z * k * b), out)
                               for x, z in ((-1, -1), (1, -1), (1, 1), (-1, 1))]
        return g.loft([ring(1.0, -0.2), ring(1.0, 0.6 * proud), ring(0.8, proud)])

    blocks = [("aluminium", pad(at, (2.6, 1.6), 0.45)) for at in spec["hinges"]] + [("paint_black", pad(spec["handle"], (5.0, 1.2), 0.7))]
    pieces = [piece(material, m) for material, one in blocks for m in (one, g.mirrored(one))]
    for (fs, wl), side in ((spec["main_cap"], -1.0), (spec["auxiliary_cap"], 1.0)):
        inner, outer = (on_skin(curves, stations, fs, fuselage_theta(curves, fs, wl), out) for out in (0.02, 1.0))
        flip = lambda p: (p[0], side * p[1], p[2])
        up = g.unit(g.sub(flip(outer), flip(inner)))
        pieces.append(piece("aluminium", g.revolve([(-0.3, 1.7), (0.35, 1.7), (0.5, 1.45), (0.55, 0.0)], flip(inner), up, 20)))
        pieces.append(piece("steel_dark", g.revolve([(0.5, 0.5), (0.8, 0.45), (0.85, 0.0)], flip(inner), up, 8)))
    return pieces


def mast(airframe):
    """The fairing about the mast: a streamlined tube with a flat top."""
    rows = []
    for wl, lead, trail, half in airframe["fuselage"]["mast"]["sections"]:
        upper, _ = g.naca4(0.0, 0.3, 1.0)
        xs = [0.5 * (1 - math.cos(math.pi * k / 14)) for k in range(15)]
        width = max(upper(x) for x in xs)
        side = [(g.lerp(lead, trail, x), half * upper(x) / width, wl) for x in xs]
        rows.append([side[0]] + side[1:-1] + [(trail, 0.0, wl)] + [(x, -y, z) for x, y, z in side[-2:0:-1]])
    louvres = [box((101.6 + 1.0 * k, -2.75, 90.6), (102.0 + 1.0 * k, 2.75, 93.0)) for k in range(5)]
    pitot = bent_tube([(95.0, 0.0, 71.6), (90.4, 0.0, 71.6)], 0.28, 8)
    return [piece("paint_red", g.loft(rows))] + [piece("paint_black", m) for m in louvres] + [piece("aluminium", pitot)]


def nose_lights(curves, stations):
    """The two landing lights behind one oval window in the nose."""
    def oval(half_bl, half_wl, centre, proud, material):
        """A patch on the front of the nose: rows of points across, closed behind."""
        front = lambda y, z: nose_fs(curves, y, z) - proud
        ring = lambda k: [(centre[0] + half_bl * k * math.cos(a), centre[1] + half_wl * k * math.sin(a)) for a in (2 * math.pi * i / 20 for i in range(20))]
        rings = [[(front(y, z), y, z) for y, z in ring(k)] for k in (0.02, 0.5, 0.85, 1.0)]
        rings.append([(x + 1.0, y, z) for x, y, z in rings[-1]])
        return piece(material, g.loft(rings))

    return [oval(5.6, 2.1, (0.0, 23.6), 0.12, "paint_black")] + [oval(1.75, 1.7, (y, 23.6), 0.3, "lens_clear") for y in (-2.4, 2.4)]


def nose_fs(curves, bl, wl):
    """The station at which the front of the nose passes through a butt line and waterline."""
    def inside(fs):
        half, mid, _, belly, wall, _ = curves["section"](fs)
        height, n = belly if wl < mid else wall
        return abs(bl / half) ** n + abs((wl - mid) / height) ** n <= 1.0
    lo, hi = curves["front"], curves["front"] + 30.0
    for _ in range(40):
        mid = (lo + hi) / 2
        lo, hi = (lo, mid) if inside(mid) else (mid, hi)
    return hi


# --- cockpit -------------------------------------------------------------

def cockpit(airframe, curves, stations, rings):
    """The lining below the windows, the pedestal with the panel, the console between the seats, and the seats."""
    pedestal = [(46.8, 31.0), (46.2, 38.0), (48.0, 44.0), (52.0, 47.0), (59.3, 48.8), (58.3, 35.0), (62.0, 31.6), (62.0, 19.6), (49.0, 19.6)]
    # As the panel's own outline: helicopter.rs, `draw`.
    arch = [(7.25 * math.cos(a), 48.1 + 1.45 * math.sqrt(math.sin(a))) for a in (math.pi * k / 16 for k in range(17))]
    face = g.loft([[(fs, y, z) for y, z in [(7.25, 34.6), *arch, (-7.25, 34.6)]] for fs in (58.2, 59.55)])
    console = [(60.0, 19.6), (60.0, 31.8), (66.0, 28.0), (92.0, 28.0), (92.0, 19.6)]
    back = [(89.5, 29.0), (93.3, OPEN_WL), (94.4, OPEN_WL), (94.4, 29.0)]
    seat = rounded([(67.6, 25.6), (68.4, 31.4), (71.0, 32.6), (90.0, 30.6), (90.0, 25.6)], 1.5)
    seats = []
    for bl in (-10.7, 10.7):
        seats.append(piece("seat_grey", prism(seat, bl - 8.4, bl + 8.4)))
        seats.append(piece("seat_grey", prism(rounded([(86.6, 31.0), (90.4, 55.0), (93.4, 55.0), (91.6, 31.0)], 1.2), bl - 8.2, bl + 8.2)))
    return cabin_lining(airframe, CABIN, curves, stations, rings, "tub") + seats + [
        piece("trim_grey", prism(pedestal, -5.6, 5.6)),
        piece("panel_charcoal", face),
        piece("trim_grey", prism(console, -2.0, 2.0)),
        piece("trim_grey", prism(back, -19.0, 19.0)),
    ]


def controls(airframe):
    """The T-bar cyclic, the pilot's collective and both pairs of pedals."""
    foot, top = (66.5, 0.0, 27.0), (64.8, 0.0, 44.6)
    grips = []
    for side in (-1.0, 1.0):
        elbow, low = (65.6, side * 10.7, 44.8), (66.4, side * 10.7, 38.4)
        grips += [piece("paint_black", bent_tube([(64.8, 0.0, 44.6), (65.2, side * 5.0, 44.8), elbow], 0.5)),
                  piece("rubber", bent_tube([elbow, (66.0, side * 10.7, 42.0), low], 0.72))]
    lever = (88.0, 1.0, 24.0)
    grip = [(78.0, 1.4, 30.5), (72.0, 1.8, 34.4)]
    parts = [
        part("cyclic_pitch", foot, [piece("paint_black", cylinder((66.5, -1.0, 27.0), (66.5, 1.0, 27.0), 1.0))],
             articulation=articulation(airframe, "cyclic_pitch", RIGHT)),
        part("cyclic_roll", foot, [piece("paint_black", bent_tube([foot, (66.4, 0.0, 34.0), top], 0.6))] + grips,
             parent="cyclic_pitch", articulation=articulation(airframe, "cyclic_roll", FORWARD)),
        part("collective_lever", lever, [piece("paint_black", bent_tube([lever, (80.0, 1.2, 29.4), grip[0]], 0.55)),
                                         piece("rubber", bent_tube(grip, 0.85))],
             articulation=articulation(airframe, "collective_lever", RIGHT)),
    ]
    for name, offset in (("pedals_right", 2.8), ("pedals_left", -2.8)):
        pads = [box((51.6, bl + offset - 1.3, 26.0), (52.0, bl + offset + 1.3, 29.4)) for bl in (-9.6, 9.6)]
        arms = [cylinder((52.4, bl + 0.6 * offset, 22.0), (51.9, bl + offset, 26.6), 0.35, 8) for bl in (-9.6, 9.6)]
        parts.append(part(name, (52.0, 0.0, 22.0), [piece("aluminium", m) for m in pads + arms],
                          articulation=articulation(airframe, name, FORWARD)))
    return parts


# --- engine bay ----------------------------------------------------------

def engine(airframe):
    """The engine, its frame, the fan's scroll, the exhaust and the battery."""
    spec = airframe["engine"]
    crank, (aft_fs, exhaust_wl) = spec["crank_wl"], spec["exhaust"]
    pieces = [
        piece("engine_grey", box((105.0, -5.0, crank - 5.0), (123.4, 5.0, crank + 4.6))),
        piece("engine_grey", box((106.5, -4.2, crank - 9.6), (121.0, 4.2, crank - 4.8))),
        piece("engine_grey", cylinder((123.0, 0.0, crank), (131.2, 0.0, spec["fan_wl"]), 3.4, 16)),
        piece("steel_dark", box((101.2, -3.6, 19.4), (109.2, 3.6, 25.6))),
    ]
    for fs in spec["cylinders_fs"]:
        for side in (-1.0, 1.0):
            fins = []
            for k in range(6):
                fins += [(5.0 + 1.1 * k, 2.55), (5.45 + 1.1 * k, 2.55), (5.5 + 1.1 * k, 3.0), (6.0 + 1.1 * k, 3.0)]
            barrel = g.revolve(fins, (fs, 0.0, crank), (0.0, side, 0.0), 16)
            head = [(y * side, r) for y, r in ((11.6, 3.2), (13.4, 3.2), (14.4, 2.5))]
            pieces.append(piece("engine_grey", barrel))
            pieces.append(piece("aluminium", g.revolve([(abs(y), r) for y, r in head], (fs, 0.0, crank), (0.0, side, 0.0), 16)))
            stack = [(fs, side * 11.6, crank - 3.0), (fs + 0.8, side * 11.4, crank - 6.6), (fs + 3.2, side * 10.4, exhaust_wl)]
            pieces.append(piece("steel_dark", bent_tube(stack, 0.85, 8)))
    for side in (-1.0, 1.0):
        pieces.append(piece("steel_dark", bent_tube([(107.0, side * 10.4, exhaust_wl), (121.5, side * 10.4, exhaust_wl)], 1.2, 10)))
    pieces.append(piece("steel_dark", bent_tube([(121.5, -10.4, exhaust_wl), (121.5, 10.4, exhaust_wl)], 1.2, 10)))
    pieces.append(piece("steel_dark", bent_tube([(118.0, 9.4, exhaust_wl), (aft_fs, 9.4, exhaust_wl)], 1.6, 14)))

    # The fan turns with the crankshaft inside its scroll.
    front, rear = spec["fan_fs"]
    centre, radius = (front, 0.0, spec["fan_wl"]), spec["fan_radius"]
    depth = rear - front
    scroll = g.revolve([(0.0, radius * 0.72), (0.5, radius * 0.96), (1.2, radius), (depth - 0.6, radius), (depth, radius * 0.95),
                        (depth + 0.1, radius * 0.6), (depth + 1.6, radius * 0.64), (depth + 2.6, radius * 0.74),
                        (depth + 2.6, radius * 0.70), (depth + 1.0, radius * 0.52), (depth - 1.0, radius * 0.5), (depth - 1.0, 0.0)], centre, AFT, 32)
    pieces.append(piece("tail_white", scroll))
    pieces.append(piece("steel_dark", g.revolve([(depth - 0.9, radius * 0.49), (depth - 0.8, radius * 0.2), (depth + 0.6, radius * 0.16), (depth + 0.8, 0.0)],
                                                centre, AFT, 20)))
    # The scroll blows forward over the cylinders.
    pieces.append(piece("tail_white", box((123.0, -7.0, crank + 4.8), (131.6, 7.0, crank + 9.0))))

    # The frame: from the firewall to the aft landing gear and up to the tailcone.
    foot, high = lambda s: (119.6, s * 13.4, 19.8), lambda s: (124.2, s * 13.2, 47.6)
    for s in (-1.0, 1.0):
        for a, b in [((95.7, s * 15.0, 18.2), foot(s)), ((104.0, s * 16.4, 35.6), foot(s)), (foot(s), high(s)),
                     ((95.7, s * 15.0, 18.6), (104.0, s * 16.0, 37.0)), ((95.8, s * 15.0, 21.4), (118.6, s * 13.6, 21.0)),
                     (high(s), (131.0, s * 4.6, 60.6)), (high(s), (131.4, s * 4.2, 51.0))]:
            pieces.append(piece("steel_dark", cylinder(a, b, 0.5, 8)))
    pieces.append(piece("steel_dark", cylinder(foot(-1.0), foot(1.0), 0.5, 8)))
    pieces.append(piece("steel_dark", cylinder(high(-1.0), high(1.0), 0.5, 8)))
    return pieces


# --- tail ----------------------------------------------------------------

def tailcone_at(airframe, fs):
    """The middle and the half width and height of the tailcone at a station."""
    cone = airframe["tailcone"]
    (x0, t0, b0), (x1, t1, b1) = cone["front"], cone["end"]
    t = (fs - x0) / (x1 - x0)
    top, bottom = g.lerp(t0, t1, t), g.lerp(b0, b1, t)
    return (fs, 0.0, (top + bottom) / 2), g.lerp(cone["front_half_width"], cone["end_half_width"], t), (top - bottom) / 2


def fixed_surface(stations, material, section):
    return piece(material, g.surface([{**st, "section": section} for st in stations], chordwise=8))


# The strokes of the letters, in a cell 4 wide and 6 high.
STROKES = {
    "N": [[(0, 0), (0, 6), (4, 0), (4, 6)]],
    "E": [[(4, 0), (0, 0), (0, 6), (4, 6)], [(0, 3), (3.2, 3)]],
    "Z": [[(0, 6), (4, 6), (0, 0), (4, 0)]],
    "0": [[(1, 0), (0, 1), (0, 5), (1, 6), (3, 6), (4, 5), (4, 1), (3, 0), (1, 0)]],
    "2": [[(0, 5), (1, 6), (3, 6), (4, 5), (4, 3.8), (0, 0), (4, 0)]],
}


def registration(airframe):
    """The registration on both sides of the tailcone, as strokes on its skin."""
    spec = airframe["livery"]["registration"]
    unit, weight = spec["height"] / 6.0, spec["stroke"] / 2.0
    length = (5.6 * len(spec["text"]) - 1.6) * unit
    pieces = []
    for side in (-1.0, 1.0):
        def on_cone(u, v):
            """A point of the text, `u` along it and `v` up from its middle. It reads from the nose on the left and from the tail on the right."""
            fs = spec["middle_fs"] - side * (u - length / 2)
            centre, half, height = tailcone_at(airframe, fs)
            a = v / height
            return (fs, side * (half + 0.05) * math.cos(a), centre[2] + (height + 0.05) * math.sin(a))

        vertices, faces = [], []
        for k, letter in enumerate(spec["text"]):
            for line in STROKES[letter]:
                points = [((5.6 * k + x) * unit, (z - 3.0) * unit) for x, z in line]
                for a, b in zip(points, points[1:]):
                    long = math.dist(a, b)
                    du, dv = weight * (b[0] - a[0]) / long, weight * (b[1] - a[1]) / long
                    first = len(vertices)
                    steps = 4
                    for i in range(steps + 1):
                        u, v = g.lerp(a[0] - du, b[0] + du, i / steps), g.lerp(a[1] - dv, b[1] + dv, i / steps)
                        vertices += [on_cone(u + dv, v - du), on_cone(u - dv, v + du)]
                    faces += [(first + 2 * i, first + 2 * i + 2, first + 2 * i + 3, first + 2 * i + 1) for i in range(steps)]
        pieces.append(piece("paint_white", {"vertices": vertices, "faces": faces}))
    return pieces


def tail(airframe):
    cone, stab, fins = airframe["tailcone"], airframe["stabilizer"], airframe["fins"]
    first, last = cone["front"][0], cone["end"][0]
    joints = [158.2, 175.6, 200.0, 226.4, 252.4]

    def ring(fs, grow=0.0):
        centre, half, height = tailcone_at(airframe, fs)
        return [g.add(centre, p) for p in g.ellipse(RIGHT, UP, half + grow, height + grow, 24)]

    pieces = [piece("paint_red", g.loft([ring(fs) for fs in g.subdivide([first, *joints, last], 14.0)]))]
    pieces += [piece("seam_grey", g.loft([ring(fs, 0.06), ring(fs + 0.35, 0.06)])) for fs in joints]
    # The frame that carries the cone, seen between it and the cowling.
    pieces.append(piece("steel_dark", g.loft([ring(first - 1.6, -1.2), ring(first, -0.4)])))

    angle = math.radians(stab["incidence"])
    place = lambda bl: {"le": (stab["leading_fs"], bl, stab["wl"]), "chord": stab["chord"],
                        "chord_dir": (math.cos(angle), 0.0, -math.sin(angle)), "up": (math.sin(angle), 0.0, math.cos(angle))}
    pieces.append(fixed_surface([place(-stab["half_span"]), place(0.0), place(stab["half_span"])], "paint_red", g.naca4(0.0, 0.3, 0.12)))
    for name in ("upper", "lower"):
        rows = []
        for fs, wl, chord in fins[name]:
            rows.append({"le": (fs, fins["bl"], wl), "chord": chord, "chord_dir": AFT, "up": LEFT})
        pieces.append(fixed_surface(rows, "paint_red", g.naca4(0.02, 0.4, 0.09)))

    # The gearbox, its shaft to the rotor on the left and the bracket of the fins on the right.
    rotor = airframe["tail_rotor"]["position"]
    at = (rotor["fs"], 0.0, rotor["wl"])
    pieces += [
        piece("aluminium", g.revolve([(-3.0, 1.9), (-2.2, 2.4), (1.6, 2.4), (2.6, 1.8)], at, AFT, 16)),
        piece("aluminium", cylinder(at, (rotor["fs"], rotor["bl"] + 0.8, rotor["wl"]), 0.9)),
        piece("paint_red", box((269.4, 1.2, 68.8), (276.8, fins["bl"] + 0.2, 69.4))),
        piece("paint_red", box((269.4, 1.2, 74.4), (276.8, fins["bl"] + 0.2, 75.0))),
        piece("steel_dark", cylinder((266.0, 0.0, 71.4), (271.0, 0.0, 71.9), 1.4)),
        # The skid under the lower fin.
        piece("steel_dark", bent_tube([(271.2, fins["bl"], 51.0), (272.2, fins["bl"], 48.6), (275.6, fins["bl"], 46.0), (278.4, fins["bl"], 45.6)], 0.4, 8)),
        # Antennas: the whip on the cone's front and the one below its end.
        piece("paint_white", g.surface([{"le": (131.6, 0.0, 61.6), "chord": 4.6, "chord_dir": AFT, "up": LEFT, "section": g.naca4(0.0, 0.3, 0.14)},
                                        {"le": (136.0, 0.0, 65.4), "chord": 1.3, "chord_dir": AFT, "up": LEFT, "section": g.naca4(0.0, 0.3, 0.2)},
                                        {"le": (146.0, 0.0, 81.8), "chord": 1.0, "chord_dir": AFT, "up": LEFT, "section": g.naca4(0.0, 0.3, 0.2)}], chordwise=6)),
        piece("paint_black", bent_tube([(250.2, 0.0, 67.4), (254.0, 0.0, 58.8)], 0.35, 8)),
    ]
    centre, _, height = tailcone_at(airframe, 227.8)
    beacon = (227.8, 0.0, centre[2] + height - 0.2)
    pieces += [piece("aluminium", g.revolve([(0.0, 1.5), (0.7, 1.4)], beacon, UP, 16)),
               piece("lens_red", g.revolve([(0.7, 1.1), (2.6, 1.0), (3.2, 0.6), (3.3, 0.0)], beacon, UP, 16))]
    pieces.append(piece("lens_clear", g.revolve([(0.0, 0.6), (0.8, 0.5), (1.1, 0.0)], (277.0, fins["bl"], 72.0), AFT, 10)))
    return pieces


# --- rotors --------------------------------------------------------------

def main_rotor(airframe):
    """The hub and both blades, level and at a small pitch, in the plane of the teeter bolt."""
    rotor, place = airframe["rotor"], airframe["rotor"]["position"]
    hub, radius = (place["fs"], 0.0, place["wl"]), rotor["diameter"] / 2
    chord = lambda r: g.polyline([(9.0, 3.0), (13.0, 4.6), (17.0, rotor["inboard_chord"]), (75.0, rotor["inboard_chord"]), (90.0, rotor["outboard_chord"])], r)

    # The blade that points aft: it goes to the right.
    def station(r):
        beta = math.radians(4.0 + rotor["twist"] * (r / radius - 0.75))
        chord_dir = (0.0, -math.cos(beta), -math.sin(beta))
        width = chord(r)
        return {"le": g.sub(g.add(hub, (r, 0.0, 0.0)), g.scale(chord_dir, 0.25 * width)), "chord": width, "chord_dir": chord_dir,
                "up": (0.0, -math.sin(beta), math.cos(beta)), "section": g.naca4(0.0, 0.3, g.polyline([(9.0, 0.5), (17.0, 0.15)], r))}

    inner = g.surface([station(r) for r in (9.0, 13.0, 17.0, 40.0, 75.0, 90.0, 120.0, radius - 4.0)], chordwise=8)
    tip = g.surface([station(r) for r in (radius - 4.0, radius)], chordwise=8)
    grip = [piece("steel_dark", g.revolve([(2.6, 1.7), (5.2, 2.1), (8.4, 2.1), (9.8, 1.1)], hub, AFT, 12)),
            piece("rubber", g.revolve([(3.2, 2.3), (3.8, 2.7), (4.4, 2.3), (5.0, 2.7), (5.6, 2.3)], hub, AFT, 12))]
    horn = piece("steel_dark", bent_tube([(100.0 + 5.4, 1.6, 103.5), (100.0 + 5.4, 4.6, 103.0)], 0.5, 8))
    link = piece("aluminium", cylinder((100.0 + 5.4, 4.6, 103.0), (100.0 + 3.4, 3.2, 96.4), 0.28, 8))
    one = grip + [horn, link, piece("blade_grey", inner), piece("blade_tip", tip)]
    turned = [{**p, **g.transformed(p, lambda v: g.rotate_about(v, hub, UP, math.pi))} for p in one]
    middle = [
        piece("steel_dark", box((97.2, -1.9, 101.4), (102.8, 1.9, 105.6))),
        piece("steel_dark", cylinder((100.0, -2.6, 103.5), (100.0, 2.6, 103.5), 0.8)),
        piece("aluminium", g.revolve([(0.0, 1.3), (1.0, 1.2), (1.4, 0.0)], (100.0, 0.0, 105.6), UP, 12)),
    ]
    tilting = articulation(airframe, "main_rotor_tilt_aft", RIGHT), articulation(airframe, "main_rotor_tilt_right", FORWARD)
    plate = g.revolve([(-0.9, 1.6), (-0.8, 3.2), (0.2, 3.4), (0.9, 3.4), (1.0, 1.6)], (hub[0], 0.0, 95.6), UP, 20)
    return [
        part("main_rotor_tilt_aft", hub, [], articulation=tilting[0]),
        part("main_rotor_tilt_right", hub, [piece("aluminium", plate)], parent="main_rotor_tilt_aft", articulation=tilting[1]),
        part("main_rotor", hub, middle + one + turned, parent="main_rotor_tilt_right", articulation=articulation(airframe, "main_rotor", UP)),
    ]


def tail_rotor(airframe):
    rotor, place = airframe["tail_rotor"], airframe["tail_rotor"]["position"]
    hub, radius = (place["fs"], place["bl"], place["wl"]), rotor["diameter"] / 2

    # The blade that points down: it goes forward and pushes the air to the left... the tail to the right.
    def station(r):
        beta = math.radians(8.0)
        width = g.polyline([(3.0, 1.6), (5.0, rotor["chord"]), (radius, rotor["chord"])], r)
        chord_dir = (math.cos(beta), math.sin(beta), 0.0)
        return {"le": g.sub(g.add(hub, (0.0, 0.0, -r)), g.scale(chord_dir, 0.35 * width)), "chord": width, "chord_dir": chord_dir,
                "up": (math.sin(beta), -math.cos(beta), 0.0), "section": g.naca4(0.0, 0.3, g.polyline([(3.0, 0.4), (5.0, 0.14)], r))}

    blade = [piece("tail_white", g.surface([station(r) for r in (3.0, 5.0, 11.0, 15.0)], chordwise=6)),
             piece("lens_red", g.surface([station(r) for r in (15.0, 18.0)], chordwise=6)),
             piece("tail_white", g.surface([station(r) for r in (18.0, radius)], chordwise=6))]
    other = [{**p, **g.transformed(p, lambda v: g.rotate_about(v, hub, LEFT, math.pi))} for p in blade]
    middle = [piece("steel_dark", cylinder(g.add(hub, (0.0, -0.9, 0.0)), g.add(hub, (0.0, 1.2, 0.0)), 1.3)),
              piece("steel_dark", cylinder(g.add(hub, (0.0, 0.0, -4.0)), g.add(hub, (0.0, 0.0, 4.0)), 0.8, 8))]
    return part("tail_rotor", hub, middle + blade + other, articulation=articulation(airframe, "tail_rotor", RIGHT))


# --- landing gear --------------------------------------------------------

def skids(airframe):
    """The tubes on each side with their legs, and the cross tubes in the fuselage's node."""
    gear = airframe["skids"]
    radius = gear["tube"] / 2
    bl, wl = gear["bl"], radius
    (nose_fs_, nose_wl), start, end = gear["nose"], gear["straight_from"], gear["straight_to"]
    path = [(nose_fs_, bl, nose_wl), (39.6, bl, 4.0), (43.6, bl, 2.1), (start, bl, wl), (end, bl, wl)]
    front, rear = gear["front_leg_fs"], gear["rear_leg_fs"]

    def leg(fs, top, chord):
        foot = (fs, bl - 0.2, 2.2)
        along = g.unit(g.sub(top, foot))
        ring = g.ellipse(AFT, g.unit(g.cross(along, AFT)), chord, 0.95, 12)
        return [g.tube([foot, top], lambda i: ring), box((fs - 1.9, bl - 1.1, 1.0), (fs + 1.9, bl + 1.1, 2.6))]

    pieces = [piece("aluminium", bent_tube(path, radius, 12)),
              piece("aluminium", g.loft([[(x, bl + y, z) for y, z in ((-h, 0.1), (h, 0.1), (h, 0.1 + t), (-h, 0.1 + t))] for x, h, t in ((end, 0.8, 1.7), (gear["extension_to"], 1.1, 0.25 + 0.6))]))]
    pieces += [piece("paint_red", m) for m in leg(front, (front, 15.4, 19.2), 1.6)]
    pieces += [piece("steel_dark", m) for m in leg(rear, (rear, 14.6, 20.4), 1.1)]
    pivot = (92.0, bl, wl)
    right = part("skid_right", pivot, pieces)
    left = part("skid_left", (pivot[0], -bl, wl), mirror_pieces(pieces))
    cross = [piece("steel_dark", cylinder((rear, -14.6, 20.4), (rear, 14.6, 20.4), 1.1))]
    fairing = [piece("paint_red", g.loft([[(front + a * math.cos(t), y + b * math.sin(t), z) for t in (2 * math.pi * k / 14 for k in range(14))]
                                          for a, b, y, z in ((2.9, 2.2, 15.6, 17.6), (2.2, 1.9, 14.6, 20.0), (1.2, 1.4, 13.6, 24.0))]))]
    return [right, left], cross + fairing + mirror_pieces(fairing)


# --- the helicopter ------------------------------------------------------

def position_light(side):
    """The middle of the light on the side of the cabin (poh:1-3, measured)."""
    return (73.0, side * 21.4, 24.0)


def lights(airframe, to_model):
    """The helicopter's own lights, where the model draws them. Model frame;
    the fixtures' photometry is the `lights` crate's (lights/src/fixture.rs)."""
    source = "poh:7: a position light on each side of the cabin and one on the tail, a red flashing light on the tailcone, two landing lights in the nose"
    forward = [0.0, 0.0, -1.0]
    out = [{"fixture": {"kind": "position", "side": name}, "position": to_model(73.0, side * 22.6, 24.0), "axis": forward, "switch": "exterior", "source": source}
           for name, side in (("left", -1.0), ("right", 1.0))]
    out.append({"fixture": {"kind": "position", "side": "aft"}, "position": to_model(278.4, airframe["fins"]["bl"], 72.0), "axis": forward,
                "switch": "exterior", "source": source})
    out.append({"fixture": {"kind": "anticollision", "white": False, "rate": 50.0}, "position": to_model(227.8, 0.0, 75.2), "axis": forward,
                "switch": "exterior", "source": source + "; 50 flashes a minute, within 14 CFR 27.1401's 40 to 100: rule"})
    for bl, down in ((-2.4, 6.0), (2.4, 14.0)):
        axis = [0.0, -math.sin(math.radians(down)), -math.cos(math.radians(down))]
        out.append({"fixture": {"kind": "beam", "peak": 75000.0, "half": 7.0}, "position": to_model(41.0, bl, 23.6), "axis": axis, "switch": "landing",
                    "source": source + "; the handbook sets them at different angles; the angles and the beams are estimates"})
    return out


def metadata(airframe):
    """What a loader needs besides geometry, in SI and the model file's axes."""
    cg, units, eye = airframe["cg"]["reference"], airframe["units"], airframe["cabin"]["pilot_eye"]
    metre = units["length_m"]
    to_model = lambda fs, bl, wl: [bl * metre, wl * metre, fs * metre]
    return {
        "name": airframe["name"],
        "icao_type": airframe["icao_type"],
        "units": "metres, radians",
        "axes": "x right, y up, z aft (the nose points along -z)",
        "origin": "maker's datum: 100 in ahead of the mast, on the centreline, at the ground under the unloaded skids",
        "reference_cg": to_model(cg["fs"], cg["bl"], cg["wl"]),
        "reference_weight_kg": cg["weight"] * units["weight_kg"],
        "ground_y": 0.0,
        "pilot_eye": to_model(eye["fs"], eye["bl"], eye["wl"]),
        "pilot_gaze": math.radians(eye["gaze"]),
        "ground_pitch": 0.0,
        "controls": airframe["controls"],
        "sources": {key: "{} ({}), {}".format(s["title"], s.get("number", "-"), s.get("revision", "")) for key, s in airframe["sources"].items()},
        "lights": lights(airframe, to_model),
    }


def build(airframe):
    """The whole helicopter as a model description."""
    shell, bulkhead, curves, stations, rings = skin(airframe)
    gear, cross = skids(airframe)
    seams = airframe["fuselage"]["seams"]
    lines = [m for name in ("door", "cabin") for one in (seam(curves, stations, seams[name], seams["width"]),) for m in (one, g.mirrored(one))]
    lamps = []
    for side, material in ((-1.0, "lens_red"), (1.0, "lens_green")):
        at = position_light(side)
        lamps.append(piece(material, g.revolve([(-1.2, 0.9), (0.6, 0.9), (1.2, 0.5), (1.3, 0.0)], at, (0.0, side, 0.0), 12)))
    pole = lambda a, b, r: piece("steel_dark", cylinder(a, b, r))
    body = shell + windows(airframe, curves, stations) + [piece("seam_grey", m) for m in lines] + mast(airframe) + nose_lights(curves, stations) \
        + registration(airframe) \
        + cockpit(airframe, curves, stations, rings) + engine(airframe) + tail(airframe) + cross + lamps \
        + [pole((100.0, 0.0, 88.0), (100.0, 0.0, 102.6), 1.2)]
    return {
        "name": "r22",
        "unit_scale": airframe["units"]["length_m"],
        "metadata": metadata(airframe),
        "materials": airframe["livery"]["materials"],
        "parts": [
            part("fuselage", (0.0, 0.0, 0.0), body),
            {**part("cabin_top", (0.0, 0.0, 0.0), [windshield_bow(airframe, curves, stations), *fittings(airframe, curves, stations), bulkhead, *cabin_lining(airframe, CABIN, curves, stations, rings, "top")], parent="fuselage"), "outside_only": True},
            *gear, *controls(airframe), *main_rotor(airframe), tail_rotor(airframe),
        ],
    }
