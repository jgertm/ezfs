"""The Cessna 172S as a model description.

`build(airframe)` is a pure function from the parsed airframe.toml to the
plain-data description documented in tools/blender/flightsim_blender/
description.py. Everything is in the station frame, in the airframe file's
units (inches): x is the fuselage station (aft), y the butt line (right),
z the waterline (up).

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


# --- fuselage ------------------------------------------------------------

# Segments around one side of the fuselage, keel to crown: belly, accent
# stripe, trim stripe, upper side, window band, roof.
BANDS = [8, 2, 1, 3, 4, 8]
BELLY, ACCENT, TRIM, SIDE, WINDOWS, ROOF = range(6)


def fuselage_curves(airframe):
    """Functions of fuselage station for the outline of the fuselage."""
    sections = airframe["fuselage"]["profile"]["sections"]
    column = lambda i: g.smooth_curve([(s[0], s[i]) for s in sections])
    return {"top": column(1), "bottom": column(2), "half_width": column(3), "z_mid": column(4), "exponent": column(5)}


def fuselage_half_width(airframe, fs, wl):
    """The butt line of the fuselage skin at a station and height."""
    c = {name: curve(fs) for name, curve in fuselage_curves(airframe).items()}
    theta = g.theta_at_height(c["z_mid"], c["top"], c["bottom"], c["exponent"], wl)
    return g.superellipse_point(c["half_width"], c["z_mid"], c["top"], c["bottom"], c["exponent"], theta)[0]


def fuselage_material(airframe, band, fs):
    glazing, stripe = airframe["fuselage"]["glazing"], airframe["fuselage"]["stripe"]
    within = lambda span: span[0] <= fs <= span[1]
    if band == WINDOWS and any(within(glazing[w]) for w in ("windshield", "door_window", "rear_side_window", "rear_window")):
        return "glass"
    if band == ROOF and any(within(glazing[w]) for w in ("windshield", "rear_window")):
        return "glass"
    if band == ACCENT and within(stripe["fs"]):
        return "paint_accent"
    if band == TRIM and within(stripe["fs"]):
        return "paint_trim"
    return "paint_white"


def fuselage_rings(airframe, extra=()):
    """The faceted skin shared by the exterior and fitted interior trim."""
    profile, glazing, stripe = (airframe["fuselage"][k] for k in ("profile", "glazing", "stripe"))
    curves = fuselage_curves(airframe)
    marks = sorted(
        {s[0] for s in profile["sections"]}
        | {fs for w in ("windshield", "door_window", "rear_side_window", "rear_window") for fs in glazing[w]}
        | set(stripe["fs"]) | set(extra)
    )
    stations = g.subdivide(marks, 3.0)

    def ring(fs):
        heights = stripe["wl"] + [g.polyline(glazing["sill"], fs), g.polyline(glazing["side_top"], fs)]
        return g.banded_ring(
            fs, curves["half_width"](fs), curves["z_mid"](fs), curves["top"](fs), curves["bottom"](fs),
            curves["exponent"](fs), heights, BANDS,
        )

    return stations, [ring(fs) for fs in stations]


def fuselage(airframe):
    glazing = airframe["fuselage"]["glazing"]
    base = airframe["fuselage"]["stations"]["windshield_base"]
    stations, rings = fuselage_rings(airframe, [base + 10.0])
    mesh = g.loft(rings)
    around = 2 * sum(BANDS)
    skin = [
        fuselage_material(airframe, g.band_of_face(i, BANDS)[0], (a + b) / 2)
        for a, b in zip(stations, stations[1:])
        for i in range(around)
    ]
    exterior = {**mesh, "face_materials": skin + ["paint_white", "paint_white"]}
    # Inside the cabin the exterior is back-facing. Carry the opaque trim
    # from the sides of the dash back under the door windows, down to the
    # keel, so looking past the end of the dash reveals the kick panel.
    lining = []
    for row, (a, b) in enumerate(zip(stations, stations[1:])):
        if b <= glazing["windshield"][0] or a >= glazing["door_window"][1]:
            continue
        for i in range(around):
            if g.band_of_face(i, BANDS)[0] < WINDOWS:
                lining.append(tuple(reversed(mesh["faces"][row * around + i])))
    used = sorted({v for face in lining for v in face})
    remap = {v: n for n, v in enumerate(used)}
    inset = [(fs, bl * 0.99, wl * 0.99) for fs, bl, wl in (mesh["vertices"][i] for i in used)]
    interior = {"vertices": inset, "faces": [tuple(remap[v] for v in face) for face in lining]}
    return [exterior, piece("panel_charcoal", interior)]


def dashboard(airframe):
    """Opaque glare shield from the windshield base to the pilot-facing panel.

    Follow the cabin skin down to the keel to close the aft view into the
    cowling. The small inset keeps the outside livery clear of the insert.
    """
    base = airframe["fuselage"]["stations"]["windshield_base"]
    front = airframe["fuselage"]["glazing"]["windshield"][0]
    aft = base + 10.0
    stations, rings = fuselage_rings(airframe, [aft])
    vertices, faces = [], []
    for fs, ring in zip(stations, rings):
        if not front <= fs <= aft:
            continue
        # Fit to the actual faces that the GPU draws. An independently
        # tessellated smooth ellipse can lie outside the chords of the skin.
        mid = (max(p[2] for p in ring) + min(p[2] for p in ring)) / 2
        inset = [(fs, y * .98, mid + (z - mid) * .98) for _, y, z in ring]
        crown = min(g.lerp(10.5, 11.1, (fs-front)/(aft-front)), max(p[2] for p in inset) - .02)
        section = []
        for a, b in zip(inset, inset[1:] + inset[:1]):
            if a[2] <= crown:
                section.append(a)
            if (a[2] < crown < b[2]) or (b[2] < crown < a[2]):
                _, y, _ = g.lerp3(a, b, (crown-a[2])/(b[2]-a[2]))
                section.append((fs, y, crown))
        lip = [p for p in section if p[2] == crown]
        n = len(vertices)
        vertices.extend([max(lip), min(lip)])
        if n:
            faces.append((n-2, n-1, n+1, n))
        if fs == aft:
            # The panel is seen from aft. Its perimeter meets the glare
            # shield, but no duplicate lower skin is needed around the bay.
            start = len(vertices)
            vertices.extend(section)
            faces.append(tuple(range(start, len(vertices))))
    return piece("panel_charcoal", {"vertices": vertices, "faces": faces})


# --- wing ----------------------------------------------------------------

def wing_station(airframe, ws):
    """The wing section at wing station `ws` on the right-hand wing."""
    wing = airframe["wing"]
    plan, pos, sec = wing["planform"], wing["position"], wing["section"]
    outboard = max(0.0, (ws - wing["break_ws"]) / (wing["tip_ws"] - wing["break_ws"]))
    spanwise = (ws - wing["root_ws"]) / (wing["tip_ws"] - wing["root_ws"])
    incidence = math.radians(g.lerp(sec["root_incidence"], sec["tip_incidence"], min(max(spanwise, 0.0), 1.0)))
    return {
        "le": (
            pos["root_leading_edge_fs"] + plan["tip_leading_edge_aft"] * outboard,
            ws,
            # Dihedral starts at the root rib; the centre section is flat.
            pos["root_leading_edge_wl"] + max(0.0, ws - wing["root_ws"]) * tan(sec["dihedral"]),
        ),
        "chord": g.lerp(plan["root_chord"], plan["tip_chord"], outboard),
        "chord_dir": (math.cos(incidence), 0.0, -math.sin(incidence)),
        "up": (math.sin(incidence), 0.0, math.cos(incidence)),
        "section": g.naca4(0.02, 0.4, 0.12),
    }


def aileron_hinge_fraction(airframe, ws):
    a = airframe["aileron"]
    t = (ws - a["inboard_ws"]) / (a["outboard_ws"] - a["inboard_ws"])
    return 1.0 - g.lerp(a["inboard_chord"], a["outboard_chord"], t) / wing_station(airframe, ws)["chord"]


def chord_point(station, x, lift=0.0):
    """The point at chord fraction `x` on a station's chord line, `lift` units above it."""
    return g.add(station["le"], g.add(g.scale(station["chord_dir"], x * station["chord"]), g.scale(station["up"], lift)))


def wing_tip(airframe):
    """The tip fairing: sections shrinking along a quarter ellipse outboard of the last rib."""
    wing = airframe["wing"]
    span = wing["planform"]["tip_fairing_span"]
    base = wing_station(airframe, wing["tip_ws"])

    def shrunk(d):
        k = max(0.12, math.sqrt(max(0.0, 1.0 - (d / span) ** 2)))
        st = wing_station(airframe, wing["tip_ws"] + d)
        centre = chord_point({**st, "chord": base["chord"]}, 0.45)
        return {**st, "chord": base["chord"] * k, "le": g.sub(centre, g.scale(st["chord_dir"], 0.45 * base["chord"] * k))}

    return g.surface([shrunk(span * f) for f in (0.0, 0.35, 0.65, 0.85, 0.96, 1.0)], chordwise=16)


def wing_parts(airframe, side):
    """Fixed wing, flap and aileron of one side (`side` is +1 right, -1 left)."""
    wing, flap, aileron = airframe["wing"], airframe["flap"], airframe["aileron"]
    name = "right" if side > 0 else "left"
    station = lambda ws: wing_station(airframe, ws)
    flap_x = 1.0 - flap["chord_fraction"]
    flap_span = g.subdivide([flap["inboard_ws"], flap["outboard_ws"]], 40.0)
    aileron_span = g.subdivide([aileron["inboard_ws"], aileron["outboard_ws"]], 36.0)
    with_x = lambda ws, **kw: {**station(ws), **kw}

    tip_y = wing["tip_ws"] + wing["planform"]["tip_fairing_span"]
    tip_centre = chord_point(station(tip_y), 0.45 * 0.12)
    strobe = g.revolve(
        [(-1.5, 0.0), (-1.0, 0.7), (0.0, 0.9), (wing["strobe"]["protrusion"], 0.0)],
        (tip_centre[0], tip_y, tip_centre[2]), RIGHT, 10,
    )
    strut = airframe["wing"]["strut"]
    foot_fs, foot_wl = strut["lower"]
    strut_foot = (foot_fs, fuselage_half_width(airframe, foot_fs, foot_wl), foot_wl)
    strut_dir = g.unit(g.sub(strut["upper"], strut_foot))
    strut_across = g.unit(g.cross(strut_dir, AFT))
    strut_section = g.ellipse(AFT, strut_across, strut["chord"] / 2, strut["thickness"] / 2, 14)
    # The strut ends inside the wing: carry its line up to the chord plane there.
    over = station(strut["upper"][1])
    strut_top = g.add(strut["upper"], g.scale(strut_dir, (chord_point(over, 0.3)[2] - strut["upper"][2]) / strut_dir[2]))

    fixed = [
        # The centre section: the wing runs through the cabin roof to the centreline,
        # where it meets the other side.
        piece("paint_white", g.surface([station(0.0), station(flap["inboard_ws"])], chordwise=16)),
        piece("paint_white", g.surface([station(ws) for ws in flap_span], x1=flap_x, chordwise=14)),
        piece("paint_white", g.surface(
            [with_x(ws, x1=aileron_hinge_fraction(airframe, ws)) for ws in aileron_span], chordwise=14)),
        piece("paint_white", g.surface([station(aileron["outboard_ws"]), station(wing["tip_ws"])], chordwise=16)),
        piece("paint_accent", wing_tip(airframe)),
        piece("strobe_clear", strobe),
        piece("aluminium", g.tube(
            [g.sub(strut_foot, g.scale(strut_dir, 2.0)), strut_top],
            lambda i: strut_section)),
    ]
    flap_pieces = [piece("paint_white", g.surface([station(ws) for ws in flap_span], x0=flap_x, chordwise=6))]
    aileron_pieces = [piece("paint_white", g.surface(
        [with_x(ws, x0=aileron_hinge_fraction(airframe, ws)) for ws in aileron_span], chordwise=6))]

    # Hinge lines, inboard end to outboard end on the right-hand wing.
    below = -flap["pivot_below_nose"]
    flap_line = [chord_point(station(ws), flap_x, below) for ws in (flap_span[0], flap_span[-1])]
    aileron_line = [chord_point(station(ws), aileron_hinge_fraction(airframe, ws)) for ws in (aileron_span[0], aileron_span[-1])]

    def hinge(line):
        """Pivot at mid span and the axis about which positive rotation lowers the trailing edge."""
        a, b = (line if side > 0 else [mirror_point(p) for p in reversed(line)])
        return g.lerp3(a, b, 0.5), g.unit(g.sub(b, a))

    flip = (lambda pieces: pieces) if side > 0 else mirror_pieces
    flap_pivot, flap_axis = hinge(flap_line)
    aileron_pivot, aileron_axis = hinge(aileron_line)
    root = station(wing["root_ws"])["le"]
    return [
        part("wing_" + name, (root[0], side * root[1], root[2]), flip(fixed)),
        part("flap_" + name, flap_pivot, flip(flap_pieces), parent="wing_" + name,
             articulation=articulation(airframe, "flap_" + name, flap_axis)),
        part("aileron_" + name, aileron_pivot, flip(aileron_pieces), parent="wing_" + name,
             articulation=articulation(airframe, "aileron_" + name, aileron_axis)),
    ]


# --- horizontal tail -----------------------------------------------------

def tail_station(airframe, bl):
    """The horizontal tail section at butt line `bl`, stabilizer and elevator as one aerofoil.

    The leading and trailing edges are straight from the centreline to the
    tip. `hinge` is the chord fraction of the hinge line.
    """
    stab, elev = airframe["stabilizer"], airframe["elevator"]
    t = bl / stab["half_span"]
    ahead = g.lerp(stab["root_chord_ahead_of_hinge"], stab["tip_chord_ahead_of_hinge"], t)
    chord = ahead + g.lerp(elev["root_chord"], elev["tip_chord"], t)
    return {
        "le": (stab["hinge_fs"] - ahead, bl, stab["wl"]),
        "chord": chord,
        "chord_dir": AFT,
        "up": UP,
        "section": g.naca4(0.0, 0.4, stab["thickness_ratio"]),
        "hinge": ahead / chord,
    }


def corner_setback(distance_from_tip, across, along):
    """How far a rounded tip corner pulls an edge back, a quarter ellipse `across` by `along`."""
    inside = min(1.0, max(0.0, 1.0 - distance_from_tip / across))
    return along * (1.0 - math.sqrt(1.0 - inside ** 2))


def stabilizer_tip_station(airframe, bl):
    """The stabilizer outboard of the horn: the part of the tail section ahead of the horn.

    Towards the tip the leading edge corner is rounded; the section keeps
    its trailing edge and shrinks towards it.
    """
    stab, elev = airframe["stabilizer"], airframe["elevator"]
    st = tail_station(airframe, bl)
    back = corner_setback(stab["half_span"] - bl, *stab["tip_corner"])
    chord = st["chord"] - back
    ahead = st["hinge"] * st["chord"] - back
    return {**st, "le": g.add(st["le"], g.scale(AFT, back)), "chord": chord,
            "x1": (ahead - elev["horn_chord"] - elev["horn_gap"]) / chord}


def horn_station(airframe, bl):
    """The elevator outboard of `horn_bl`: an aerofoil of its own from the horn's nose to the trailing edge.

    It is as thick at the hinge as the tail section inboard of it, so the
    elevator's surface carries on across the step in its leading edge.
    """
    stab, elev = airframe["stabilizer"], airframe["elevator"]
    st = tail_station(airframe, bl)
    behind = st["chord"] * (1.0 - st["hinge"]) - corner_setback(stab["half_span"] - bl, elev["tip_corner"], elev["tip_corner"])
    chord = elev["horn_chord"] + behind
    half_thickness_at_hinge = st["section"][0](st["hinge"]) * st["chord"]
    unit_section = g.naca4(0.0, 0.4, 1.0)[0](elev["horn_chord"] / chord) * chord
    return {**st, "le": (stab["hinge_fs"] - elev["horn_chord"], bl, stab["wl"]), "chord": chord,
            "section": g.naca4(0.0, 0.4, half_thickness_at_hinge / unit_section)}


def tail_parts(airframe):
    stab, elev, tab = airframe["stabilizer"], airframe["elevator"], airframe["elevator_tab"]
    station = lambda bl: tail_station(airframe, bl)
    fixed_x = lambda bl: {**station(bl), "x1": station(bl)["hinge"]}
    tab_x = lambda bl: 1.0 - tab["chord"] / station(bl)["chord"]
    half_span, horn_bl = stab["half_span"], elev["horn_bl"]

    def elevator_strip(bl0, bl1, cut_for_tab=False):
        def st(bl):
            s = station(bl)
            return {**s, "x0": s["hinge"], "x1": tab_x(bl) if cut_for_tab else 1.0}
        return g.surface([st(bl0), st(bl1)], chordwise=5)

    # The slanted inboard end: from almost nothing at the hinge to the full chord.
    root = station(elev["root_bl"])
    root_end = g.surface([
        {**root, "x0": root["hinge"], "x1": root["hinge"] + 0.02},
        {**station(elev["root_trailing_bl"]), "x0": station(elev["root_trailing_bl"])["hinge"]},
    ], chordwise=5)

    tip_levels = [horn_bl] + [half_span - stab["tip_corner"][0] * f for f in (1.0, 0.7, 0.4, 0.2, 0.08, 0.0)]
    stabilizer_tip = g.surface([stabilizer_tip_station(airframe, bl) for bl in tip_levels], chordwise=8)
    horn_levels = [horn_bl] + [half_span - elev["tip_corner"] * f for f in (1.0, 0.6, 0.3, 0.1, 0.0)]
    horn_mesh = g.surface([horn_station(airframe, bl) for bl in horn_levels], chordwise=8)

    stabilizer_right = [
        piece("paint_white", g.surface([fixed_x(0.0), fixed_x(horn_bl)], chordwise=12)),
        piece("paint_white", stabilizer_tip),
    ]
    inboard = elev["root_trailing_bl"]
    plain_half = [
        piece("paint_white", root_end),
        piece("paint_white", elevator_strip(inboard, horn_bl)),
        piece("paint_white", horn_mesh),
    ]
    tab_half = [
        piece("paint_white", root_end),
        piece("paint_white", elevator_strip(inboard, tab["inboard_bl"])),
        piece("paint_white", elevator_strip(tab["inboard_bl"], tab["outboard_bl"], cut_for_tab=True)),
        piece("paint_white", elevator_strip(tab["outboard_bl"], horn_bl)),
        piece("paint_white", horn_mesh),
    ]
    tab_stations = [{**station(bl), "x0": tab_x(bl)} for bl in (tab["inboard_bl"], tab["outboard_bl"])]
    tab_mid = (tab["inboard_bl"] + tab["outboard_bl"]) / 2
    return [
        part("stabilizer", (stab["hinge_fs"] - stab["root_chord_ahead_of_hinge"], 0.0, stab["wl"]),
             stabilizer_right + mirror_pieces(stabilizer_right)),
        part("elevator", (stab["hinge_fs"], 0.0, stab["wl"]), tab_half + mirror_pieces(plain_half),
             parent="stabilizer", articulation=articulation(airframe, "elevator", RIGHT)),
        part("elevator_tab", chord_point(station(tab_mid), tab_x(tab_mid)),
             [piece("paint_white", g.surface(tab_stations, chordwise=3))],
             parent="elevator", articulation=articulation(airframe, "elevator_tab", RIGHT)),
    ]


# --- vertical tail -------------------------------------------------------

def rudder_hinge_fs(airframe, wl):
    r = airframe["rudder"]
    return r["hinge_point"][0] + (wl - r["hinge_point"][1]) * tan(r["hinge_sweep"])


def tail_end_fs(airframe):
    """The aft end of the airplane: the spinner tip plus the published length."""
    return airframe["fuselage"]["nose"]["spinner_tip_fs"] + airframe["overall"]["length"]


def fin_station(airframe, wl):
    """The vertical tail section at waterline `wl`, fin and rudder as one aerofoil."""
    fin, r = airframe["fin"], airframe["rudder"]
    (fs0, wl0), (fs1, wl1) = fin["root_leading_edge"], fin["tip_leading_edge"]
    le = fs0 + (wl - wl0) * (fs1 - fs0) / (wl1 - wl0)
    hinge = rudder_hinge_fs(airframe, wl)
    te_at = lambda z: tail_end_fs(airframe) - (r["top_wl"] - z) * tan(r["trailing_edge_sweep"])
    if wl >= r["trailing_edge_break_wl"]:
        te = te_at(wl)
    else:
        # Below the break the trailing edge is vertical, then the bottom
        # edge runs forward and down to the hinge.
        foot = r["bottom_wl"] + 0.25 * (r["trailing_edge_break_wl"] - r["bottom_wl"])
        full = te_at(r["trailing_edge_break_wl"])
        te = full if wl >= foot else g.lerp(hinge + 3.0, full, (wl - r["bottom_wl"]) / (foot - r["bottom_wl"]))
    return {
        "le": (le, 0.0, wl),
        "chord": te - le,
        "chord_dir": AFT,
        "up": RIGHT,
        "section": g.naca4(0.0, 0.4, fin["thickness_ratio"] * min(1.0, 40.0 / (te - le))),
        "hinge": (hinge - le) / (te - le),
    }


def fin_parts(airframe):
    fin, r = airframe["fin"], airframe["rudder"]
    curves = fuselage_curves(airframe)
    station = lambda wl: fin_station(airframe, wl)
    foot = r["bottom_wl"] + 0.25 * (r["trailing_edge_break_wl"] - r["bottom_wl"])
    # The fin starts inside the tailcone all along its root, the tailcone's low aft end included.
    buried = curves["top"](airframe["fuselage"]["stations"]["tailcone_end"]) - 1.5
    fin_levels = g.subdivide([min(buried, fin["root_leading_edge"][1] - 5.0), r["top_wl"]], 14.0)
    rudder_levels = [r["bottom_wl"], foot] + g.subdivide([r["trailing_edge_break_wl"], r["top_wl"]], 14.0)

    # The dorsal fin: a thin plate from the tailcone top up to the fin's leading edge.
    start = fin["dorsal_start_fs"]
    meet_wl = fin["root_leading_edge"][1] + 16.0
    meet = station(meet_wl)["le"]
    outline = [(start, curves["top"](start) - 0.5), (meet[0], meet_wl), (meet[0] + 4.0, curves["top"](meet[0]) - 1.0)]
    dorsal = g.loft([[(fs, bl, wl) for fs, wl in outline] for bl in (-0.4, 0.4)])
    beacon = g.revolve([(0.0, 1.6), (2.5, 1.5), (fin["beacon_top_wl"] - r["top_wl"], 0.0)],
                       (fin["beacon_fs"], 0.0, r["top_wl"]), UP, 10, cap_start=False)

    hinge_axis = g.unit((-math.sin(math.radians(r["hinge_sweep"])), 0.0, -math.cos(math.radians(r["hinge_sweep"]))))
    return [
        part("fin", (fin["root_leading_edge"][0], 0.0, fin["root_leading_edge"][1]), [
            piece("paint_white", g.surface([{**station(wl), "x1": station(wl)["hinge"]} for wl in fin_levels], chordwise=12)),
            piece("paint_white", dorsal),
            piece("beacon_red", beacon),
        ]),
        part("rudder", (r["hinge_point"][0], 0.0, r["hinge_point"][1]), [
            piece("paint_white", g.surface([{**station(wl), "x0": station(wl)["hinge"]} for wl in rudder_levels], chordwise=6)),
        ], parent="fin", articulation=articulation(airframe, "rudder", hinge_axis)),
    ]


# --- propeller -----------------------------------------------------------

def propeller_part(airframe):
    nose, prop = airframe["fuselage"]["nose"], airframe["propeller"]
    axis_wl = airframe["datum"]["waterline"]["propeller_axis_wl"]
    hub = (nose["spinner_base_fs"], 0.0, axis_wl)
    radius, length = nose["spinner_diameter"] / 2, nose["spinner_base_fs"] - nose["spinner_tip_fs"]
    back = nose["spinner_base_fs"] - nose["cowl_front_fs"]
    spinner = g.revolve(
        [(-back - 0.5, radius * 0.9), (-back + 2.0, radius)]
        + [(length * t, radius * math.sqrt(max(0.0, 1.0 - t ** 2.2))) for t in (0.0, 0.25, 0.5, 0.7, 0.85, 0.95, 1.0)],
        hub, FORWARD, 24,
    )

    tip_radius = prop["diameter"] / 2
    pitch = 60.0  # inches of advance per turn: the "60" of the 7660 blade design

    def blade_station(r):
        t = r / tip_radius
        chord = 6.0 * math.sqrt(max(0.02, math.sin(math.pi * min(1.0, (t * 1.02) ** 0.75))))
        beta = math.atan2(pitch, 2 * math.pi * r)
        # The upper blade moves to the right; its leading edge leads and points forward.
        chord_dir = g.add(g.scale(LEFT, math.cos(beta)), g.scale(AFT, math.sin(beta)))
        return {
            "le": g.sub(g.add(hub, (-1.0, 0.0, r)), g.scale(chord_dir, 0.35 * chord)),
            "chord": chord,
            "chord_dir": chord_dir,
            "up": g.add(g.scale(FORWARD, math.cos(beta)), g.scale(LEFT, math.sin(beta))),
            "section": g.naca4(0.03, 0.4, g.lerp(0.18, 0.06, t)),
        }

    radii = [radius * 0.6] + [tip_radius * f for f in (0.2, 0.3, 0.42, 0.55, 0.68, 0.8, 0.9, 0.96, 0.99, 1.0)]
    blade = g.surface([blade_station(r) for r in radii], chordwise=6)
    other = g.transformed(blade, lambda v: g.rotate_about(v, hub, FORWARD, math.pi))
    return part("propeller", hub, [piece("aluminium", spinner), piece("propeller_black", blade), piece("propeller_black", other)],
                articulation=articulation(airframe, "propeller", FORWARD))


# --- landing gear --------------------------------------------------------

def wheel(centre, diameter, width):
    """Tyre and hub, turning about the butt line through `centre`."""
    r, w = diameter / 2, width / 2
    rim = r * 0.42
    tyre = g.revolve(
        [(-w * 0.8, rim), (-w, rim * 1.25), (-w * 0.92, r * 0.86), (-w * 0.55, r * 0.98), (0.0, r),
         (w * 0.55, r * 0.98), (w * 0.92, r * 0.86), (w, rim * 1.25), (w * 0.8, rim)],
        centre, RIGHT, 24,
    )
    hub = g.revolve([(-w * 0.86, 0.0), (-w * 0.84, rim), (w * 0.84, rim), (w * 0.86, 0.0)], centre, RIGHT, 16)
    return [piece("rubber", tyre), piece("aluminium", hub)]


def wheel_fairing(axle, tyre_diameter, length, width, clearance, open_below):
    """A speed fairing around the tyre on `axle`, the lower part of the tyre showing beneath it.

    A teardrop of superellipse sections, deepest and widest over the axle.
    Its top clears the tyre by `clearance`; its underside is `open_below`
    tyre radii below the axle, and the tyre comes out through it.
    """
    r = tyre_diameter / 2
    widest = 0.327                     # where along the length `fullness` peaks
    mid = axle[2] + 0.2 * r            # height of greatest width
    fullness = lambda t: math.sin(math.pi * t ** 0.62) ** 0.8

    def ring(t):
        f = fullness(t)
        return g.banded_ring(
            axle[0] + (t - widest) * length, width / 2 * f, mid,
            mid + (axle[2] + r + clearance - mid) * f, mid - (mid - axle[2] + open_below * r) * f,
            2.5, [], [8],
        )

    body = g.loft([ring(t) for t in (0.012, 0.04, 0.09, 0.16, 0.25, 0.33, 0.42, 0.55, 0.7, 0.85, 0.95, 0.995)])
    return piece("paint_white", g.transformed(body, lambda v: (v[0], v[1] + axle[1], v[2])))


def cylinder(a, b, radius, segments=12):
    return g.revolve([(0.0, radius), (g.norm(g.sub(b, a)), radius)], a, g.sub(b, a), segments)


def gear_parts(airframe):
    gear, sizes, fairings = airframe["gear"], airframe["gear"]["tire_sizes"], airframe["gear"]["fairings"]
    fairing = lambda axle, which: wheel_fairing(
        axle, sizes[which + "_diameter"], fairings[which + "_length"], fairings[which + "_width"],
        fairings["tyre_clearance"], fairings["open_below_axle"])
    nose_axle, top = tuple(gear["nose_axle"]), tuple(gear["nose_strut_top"])
    # The strut runs from its top to a point above the tyre, on the line towards the axle.
    fork_top = g.add(nose_axle, (1.0, 0.0, sizes["nose_diameter"] / 2 + 1.4))
    down = g.unit(g.sub(fork_top, top))
    along = lambda t: g.lerp3(top, fork_top, t)
    fork = [
        mesh
        for side in (-1.0, 1.0)
        for mesh in (
            cylinder(g.add(fork_top, (0.0, side * 0.8, 0.0)), g.add(fork_top, (0.0, side * 3.4, -0.6)), 0.7, 8),
            cylinder(g.add(fork_top, (0.0, side * 3.4, -0.6)), g.add(nose_axle, (0.0, side * 3.4, 0.0)), 0.6, 8),
        )
    ]
    nose = [
        part("nose_gear_steering", top, [piece("aluminium", cylinder(along(-0.15), along(0.55), 1.4))],
             articulation=articulation(airframe, "nose_gear_steering", down)),
        part("nose_strut", fork_top,
             [piece("aluminium", cylinder(along(0.35), along(1.02), 0.9))] + [piece("aluminium", m) for m in fork],
             parent="nose_gear_steering", articulation=articulation(airframe, "nose_strut", g.scale(down, -1.0))),
        part("nose_wheel", nose_axle, wheel(nose_axle, sizes["nose_diameter"], sizes["nose_width"]),
             parent="nose_strut", articulation=articulation(airframe, "nose_wheel", LEFT)),
        part("nose_wheel_fairing", nose_axle, [fairing(nose_axle, "nose")], parent="nose_strut"),
    ]

    def main(side):
        name = "right" if side > 0 else "left"
        flip = (lambda p: p) if side > 0 else mirror_point
        axle, root = tuple(gear["main_axle"]), tuple(gear["main_leg_root"])
        leg_end = g.add(axle, (0.0, -sizes["main_width"] / 2 - 0.5, 0.0))
        radius = gear["main_leg_diameter"] / 2
        leg = [
            piece("aluminium", cylinder(g.add(root, (0.0, -3.0, 0.6)), leg_end, radius)),
            piece("aluminium", cylinder(leg_end, g.add(axle, (0.0, sizes["main_width"] / 2, 0.0)), 0.7, 8)),
        ]
        sided = (lambda pieces: pieces) if side > 0 else mirror_pieces
        return [
            part("main_gear_leg_" + name, flip(root), sided(leg),
                 articulation=articulation(airframe, "main_gear_leg_" + name, AFT if side > 0 else FORWARD)),
            part("main_wheel_" + name, flip(axle), sided(wheel(axle, sizes["main_diameter"], sizes["main_width"])),
                 parent="main_gear_leg_" + name, articulation=articulation(airframe, "main_wheel_" + name, LEFT)),
            part("main_wheel_fairing_" + name, flip(axle), sided([fairing(axle, "main")]),
                 parent="main_gear_leg_" + name),
        ]

    return nose + main(1) + main(-1)


# --- the airplane --------------------------------------------------------

def metadata(airframe):
    """What a loader needs besides geometry, in SI and the model file's axes."""
    cg, gear, units = airframe["cg"]["reference"], airframe["gear"], airframe["units"]
    eye = airframe["cabin"]["pilot_eye"]
    metre = units["length_m"]
    to_model = lambda fs, bl, wl: [bl * metre, wl * metre, fs * metre]
    return {
        "name": airframe["name"],
        "icao_type": airframe["icao_type"],
        "units": "metres, radians",
        "axes": "x right, y up, z aft (the nose points along -z)",
        "origin": "manufacturer's datum: front face of the firewall on the centreline, at waterline 0",
        "reference_cg": to_model(cg["fs"], 0.0, cg["wl"]),
        "reference_weight_kg": cg["weight"] * units["weight_kg"],
        "ground_y": gear["ground_wl"] * metre,
        "pilot_eye": to_model(eye["fs"], eye["bl"], eye["wl"]),
        "ground_pitch": 0.0,
        "controls": airframe["controls"],
        "sources": {key: "{} ({}), {}".format(s["title"], s.get("number", "-"), s.get("revision", "")) for key, s in airframe["sources"].items()},
        "lights": lights(airframe, to_model),
    }


def lights(airframe, to_model):
    """The airplane's own lights, where the model draws them: the wingtip
    assemblies (position light and strobe), the beacon on the fin, the
    white position light at the tail, the landing and taxi lights in the
    left wing's leading edge. Model frame; the fixtures' photometry is
    the `lights` crate's (lights/src/fixture.rs)."""
    wing = airframe["wing"]
    tip_y = wing["tip_ws"] + wing["planform"]["tip_fairing_span"] + wing["strobe"]["protrusion"]
    tip = chord_point(wing_station(airframe, tip_y), 0.45 * 0.12)
    fin, rudder = airframe["fin"], airframe["rudder"]
    forward = [0.0, 0.0, -1.0]

    def down(degrees):
        return [0.0, -math.sin(math.radians(degrees)), -math.cos(math.radians(degrees))]

    def leading_edge(ws):
        st = wing_station(airframe, ws)
        return chord_point(st, 0.0)

    tip_source = "poh:1-3: position light and strobe in each wingtip"
    out = []
    for side, bl in (("left", -1.0), ("right", 1.0)):
        at = to_model(tip[0], bl * tip_y, tip[2])
        out.append({"fixture": {"kind": "position", "side": side}, "position": at, "axis": forward, "switch": "exterior", "source": tip_source})
        out.append({"fixture": {"kind": "anticollision", "white": True, "rate": 50.0}, "position": at, "axis": forward, "switch": "exterior",
                    "source": tip_source + "; 50 flashes a minute, within 14 CFR 23.1401's 40 to 100: rule"})
    out.append({"fixture": {"kind": "position", "side": "aft"}, "position": to_model(tail_end_fs(airframe), 0.0, rudder["bottom_wl"]),
                "axis": forward, "switch": "exterior", "source": "the aft end of the airplane at the rudder's foot: rule"})
    out.append({"fixture": {"kind": "anticollision", "white": False, "rate": 45.0}, "position": to_model(fin["beacon_fs"], 0.0, fin["beacon_top_wl"] - 1.0),
                "axis": forward, "switch": "exterior", "source": "the beacon on the fin, poh:1-3; 45 flashes a minute: rule"})
    # The landing and taxi lights: in the left wing's leading edge, the
    # landing light outboard of the taxi light, aimed a little down. Their
    # places and beams are rules: no figure was read for them.
    for name, ws, degrees, peak, half in (("landing", 112.0, 3.0, 100000.0, 5.0), ("taxi", 100.0, 7.0, 25000.0, 12.0)):
        le = leading_edge(ws)
        out.append({"fixture": {"kind": "beam", "peak": peak, "half": half}, "position": to_model(le[0], -ws, le[2]), "axis": down(degrees),
                    "switch": "landing", "source": "the {} light in the left wing's leading edge: place and beam are rules".format(name)})
    return out


def build(airframe):
    """The whole airplane as a model description."""
    parts = (
        [part("fuselage", (0.0, 0.0, 0.0), [*fuselage(airframe), dashboard(airframe)])]
        + wing_parts(airframe, 1)
        + wing_parts(airframe, -1)
        + tail_parts(airframe)
        + fin_parts(airframe)
        + [propeller_part(airframe)]
        + gear_parts(airframe)
    )
    return {
        "name": "c172sp",
        "unit_scale": airframe["units"]["length_m"],
        "metadata": metadata(airframe),
        "materials": airframe["livery"]["materials"],
        "parts": parts,
    }
