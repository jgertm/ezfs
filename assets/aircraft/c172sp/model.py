"""The Cessna 172S as a model description.

`build(airframe)` is a pure function from the parsed airframe.toml to the
plain-data description documented in tools/blender/ezfs_blender/
description.py. Everything is in the station frame, in the airframe file's
units (inches): x is the fuselage station (aft), y the butt line (right),
z the waterline (up).

Every dimension comes from airframe.toml, which records its source. What
is left in this file is shape: how many points, how round a tip is.
"""

import math

from ezfs_blender import geometry as g
from ezfs_blender.light_aircraft import (
    AFT, DOWN, FORWARD, LEFT, RIGHT, UP, articulation, blister, chord_point, cooling_inlets, corner_setback, cylinder,
    dashboard, flap_ring, fuselage, fuselage_curves, fuselage_half_width, mirror_pieces, mirror_point, part, piece,
    propeller_part, tan, wheel, wheel_fairing,
)

# How the cabin is made: light_aircraft.py.
CABIN = {
    "panes": {"windshield": 14, "door_window": 5, "rear_side_window": 5, "rear_window": 10},
    "lining_end": 113.0,
    "dash_depth": 6.7,
    "glare_shield": (16.9, 17.9),
}
PROPELLER_PITCH = 60.0  # inches of advance per turn: the "60" of the 7660 blade design


def scoop(airframe, curves):
    """The air scoop under the cowl."""
    half, line = airframe["fuselage"]["inlets"]["scoop_half_width"], airframe["fuselage"]["inlets"]["scoop"]

    def ring(fs, wl):
        roof = curves["bottom"](fs) + 1.5
        corner = min(1.0, 0.4 * (roof - wl))
        return [(fs, half, roof), (fs, half, wl + corner), (fs, half - corner, wl),
                (fs, corner - half, wl), (fs, -half, wl + corner), (fs, -half, roof)]

    rings = [ring(*p) for p in line]
    mouth = [(p[0] - 0.05, p[1] * 0.86, p[2] * 0.86 + rings[1][0][2] * 0.14 - 0.3) for p in rings[1]]
    return [
        piece("paint_white", g.loft(rings[1:])),
        piece("inlet_black", {"vertices": mouth, "faces": [tuple(reversed(range(len(mouth))))]}),
    ]


# --- wing ----------------------------------------------------------------

def wing_station(airframe, ws):
    """The wing section at wing station `ws` on the right-hand wing."""
    wing = airframe["wing"]
    plan, pos, sec = wing["planform"], wing["position"], wing["section"]
    outboard = max(0.0, (ws - wing["break_ws"]) / (wing["tip_ws"] - wing["break_ws"]))
    chord = g.lerp(plan["root_chord"], plan["tip_chord"], outboard)
    section = g.naca4(0.02, 0.4, 0.12)
    twist = lambda at: math.radians(g.polyline(list(zip(sec["twist_ws"], (sec["root_incidence"], sec["tip_incidence"]))), at))

    def spar(incidence, chord):
        """How far the lower surface at the front spar is above the leading edge."""
        x = sec["front_spar"]
        return chord * (section[1](x) * math.cos(incidence) - x * math.sin(incidence))

    incidence = twist(ws)
    # Dihedral is that of the lower surface at the front spar. It starts at
    # the root rib; the centre section is flat.
    lift = max(0.0, ws - wing["root_ws"]) * tan(sec["dihedral"]) + spar(twist(0.0), plan["root_chord"]) - spar(incidence, chord)
    return {
        "le": (pos["root_leading_edge_fs"] + plan["tip_leading_edge_aft"] * outboard, ws, pos["root_leading_edge_wl"] + lift),
        "chord": chord,
        "chord_dir": (math.cos(incidence), 0.0, -math.sin(incidence)),
        "up": (math.sin(incidence), 0.0, math.cos(incidence)),
        "section": section,
    }


def aileron_hinge_fraction(airframe, ws):
    a = airframe["aileron"]
    t = (ws - a["inboard_ws"]) / (a["outboard_ws"] - a["inboard_ws"])
    return 1.0 - g.lerp(a["inboard_chord"], a["outboard_chord"], t) / wing_station(airframe, ws)["chord"]


def wing_tip(airframe):
    """The tip fairing: the upper surface curves down to the lower one at the tip, and the front corner is rounded."""
    wing = airframe["wing"]
    span = wing["planform"]["tip_fairing_span"]
    across, along = wing["planform"]["tip_corner"]
    upper, lower = wing_station(airframe, wing["tip_ws"])["section"]

    def drooped(d):
        st = wing_station(airframe, wing["tip_ws"] + d)
        depth = max(0.03, math.sqrt(max(0.0, 1.0 - (d / span) ** 2)))
        back = corner_setback(span - d, across, along)
        return {**st, "le": g.add(st["le"], g.scale(st["chord_dir"], back)), "chord": st["chord"] - back,
                "section": (lambda x: lower(x) + depth * (upper(x) - lower(x)), lower)}

    return g.surface([drooped(span * f) for f in (0.0, 0.2, 0.4, 0.6, 0.75, 0.87, 0.95, 0.985, 1.0)], chordwise=16)


def strobe_position(airframe):
    """The butt line of the right wing's tip, and the middle of the light on it."""
    wing = airframe["wing"]
    tip_y = wing["tip_ws"] + wing["planform"]["tip_fairing_span"]
    st = wing_station(airframe, tip_y)
    x = wing["strobe"]["chord_fraction"]
    return tip_y, chord_point(st, x, st["section"][1](x) * st["chord"] + 0.4)


def wing_parts(airframe, side):
    """Fixed wing, flap and aileron of one side (`side` is +1 right, -1 left)."""
    wing, flap, aileron = airframe["wing"], airframe["flap"], airframe["aileron"]
    name = "right" if side > 0 else "left"
    station = lambda ws: wing_station(airframe, ws)
    flap_x = 1.0 - flap["chord_fraction"]
    skin_x = 1.0 - flap["visible_chord"] / wing["planform"]["root_chord"]
    upper = station(0.0)["section"][0]
    flap_span = g.subdivide([flap["inboard_ws"], flap["outboard_ws"]], 40.0)
    aileron_span = g.subdivide([aileron["inboard_ws"], aileron["outboard_ws"]], 36.0)
    with_x = lambda ws, **kw: {**station(ws), **kw}

    tip_y, tip_centre = strobe_position(airframe)
    strobe = g.revolve(
        [(-1.5, 0.0), (-1.0, 0.7), (0.0, 0.9), (wing["strobe"]["protrusion"], 0.0)], tip_centre, RIGHT, 10,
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
        # The upper skin carries on over the flap's nose.
        piece("paint_white", g.surface(
            [{**station(ws), "section": (upper, lambda x: upper(x) - 0.25 / wing["planform"]["root_chord"])} for ws in flap_span],
            x0=flap_x - 0.005, x1=skin_x, chordwise=3)),
        piece("paint_white", g.surface(
            [with_x(ws, x1=aileron_hinge_fraction(airframe, ws)) for ws in aileron_span], chordwise=14)),
        piece("paint_white", g.surface([station(aileron["outboard_ws"]), station(wing["tip_ws"])], chordwise=16)),
        piece("paint_accent", wing_tip(airframe)),
        piece("strobe_clear", strobe),
        piece("paint_white", g.tube(
            [g.sub(strut_foot, g.scale(strut_dir, 2.0)), strut_top],
            lambda i: strut_section)),
        piece("paint_white", blister(airframe, CABIN, strut["lower"], strut["foot_fairing"])),
    ]
    flap_pieces = [piece("paint_white", g.loft([flap_ring(station(ws), skin_x, flap_x) for ws in flap_span]))]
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
    incidence = math.radians(stab["incidence"])
    chord_dir = (math.cos(incidence), 0.0, -math.sin(incidence))
    return {
        "le": g.sub((stab["hinge_fs"], bl, stab["wl"]), g.scale(chord_dir, ahead)),
        "chord": chord,
        "chord_dir": chord_dir,
        "up": (math.sin(incidence), 0.0, math.cos(incidence)),
        "section": g.naca4(0.0, 0.4, stab["thickness_ratio"]),
        "hinge": ahead / chord,
    }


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
    return {**st, "le": g.add(st["le"], g.scale(st["chord_dir"], back)), "chord": chord,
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
    return {**st, "le": g.sub((stab["hinge_fs"], bl, stab["wl"]), g.scale(st["chord_dir"], elev["horn_chord"])), "chord": chord,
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


def fin_station(airframe, wl):
    """The vertical tail section at waterline `wl`, fin and rudder as one aerofoil.

    `hinge` is the chord fraction where the rudder starts: the hinge line,
    the horn's nose above `horn_wl`, or the end of the tailcone.
    """
    fin, r = airframe["fin"], airframe["rudder"]
    (fs0, wl0), (fs1, wl1) = fin["root_leading_edge"], fin["tip_leading_edge"]
    le = fs0 + (wl - wl0) * (fs1 - fs0) / (wl1 - wl0) if wl < wl1 else g.polyline([(z, x) for x, z in fin["cap"]], wl)
    edge = sorted((z, x) for x, z in r["trailing_edge"])
    te = g.polyline(edge, wl)
    front = r["horn_fs"] if wl > r["horn_wl"] else max(rudder_hinge_fs(airframe, wl), r["foot_fs"])
    chord = te - le
    return {
        "le": (le, 0.0, wl),
        "chord": chord,
        "chord_dir": AFT,
        "up": RIGHT,
        "section": g.naca4(0.0, 0.4, fin["thickness_ratio"] * min(1.0, 42.0 / chord)),
        "hinge": (front - le) / chord,
    }


def fin_parts(airframe):
    fin, r = airframe["fin"], airframe["rudder"]
    station = lambda wl: fin_station(airframe, wl)
    base = airframe["fuselage"]["profile"]["sections"][-1][1] - 1.5
    horn = r["horn_wl"] - 0.1
    until = lambda st, fs: {**st, "x1": (fs - st["le"][0]) / st["chord"]}
    ahead_of_hinge = lambda wl: until(station(wl), rudder_hinge_fs(airframe, wl) - 0.15)
    ahead_of_horn = lambda wl: until(station(wl), r["horn_fs"] - 0.4)
    fixed = [
        piece("paint_white", g.surface([ahead_of_hinge(wl) for wl in g.subdivide([base, horn], 14.0)], chordwise=12)),
        piece("paint_white", g.surface([ahead_of_horn(wl) for wl in [horn] + [wl for _, wl in fin["cap"]] if wl >= horn], chordwise=12)),
    ]

    # The dorsal fin: a thin section from the tailcone's top up to the fin's leading edge.
    edge = [(wl, fs) for fs, wl in fin["dorsal"]]

    def dorsal_station(wl):
        le, end = g.polyline(edge, wl), station(wl)["le"][0] + 8.0
        return {**station(wl), "le": (le, 0.0, wl), "chord": end - le,
                "section": g.naca4(0.0, 0.4, fin["dorsal_thickness"] / (end - le))}

    levels = g.subdivide(sorted({19.0} | {wl for _, wl in fin["dorsal"]}), 2.0)
    beacon = g.revolve([(-0.5, 1.6), (0.0, 1.6), (2.4, 1.5), (fin["beacon_top_wl"] - r["top_wl"], 0.0)],
                       (fin["beacon_fs"], 0.0, r["top_wl"]), UP, 10, cap_start=False)

    light_fs, light_wl = r["tail_light"]
    end = station(light_wl)
    tail_light = g.revolve([(-2.5, 0.75), (0.0, 0.75), (light_fs - end["le"][0] - end["chord"], 0.0)],
                           (end["le"][0] + end["chord"], 0.0, light_wl), AFT, 8)
    behind = lambda wl: {**station(wl), "x0": station(wl)["hinge"]}
    foot, (knee_fs, knee_wl) = r["trailing_edge"][0], r["trailing_edge"][1]
    low = [foot[1] + (knee_wl - foot[1]) * f for f in (0.0, 0.35, 0.7, 1.0)]
    rudder_levels = low + g.subdivide([knee_wl, r["trailing_edge"][2][1], r["horn_wl"]], 12.0)[1:]
    hinge_axis = g.unit((-math.sin(math.radians(r["hinge_sweep"])), 0.0, -math.cos(math.radians(r["hinge_sweep"]))))
    return [
        part("fin", (fin["root_leading_edge"][0], 0.0, fin["root_leading_edge"][1]), fixed + [
            piece("paint_white", g.surface([dorsal_station(wl) for wl in levels], chordwise=8)),
            piece("beacon_red", beacon),
        ]),
        part("rudder", (r["hinge_point"][0], 0.0, r["hinge_point"][1]), [
            piece("paint_white", g.surface([behind(wl) for wl in rudder_levels], chordwise=6)),
            piece("paint_white", g.surface([behind(wl) for wl in (r["horn_wl"] + 0.01, 71.0, r["top_wl"])], chordwise=6)),
            piece("strobe_clear", tail_light),
        ], parent="fin", articulation=articulation(airframe, "rudder", hinge_axis)),
    ]


# --- landing gear --------------------------------------------------------

def gear_parts(airframe):
    gear, sizes, fairings = airframe["gear"], airframe["gear"]["tire_sizes"], airframe["gear"]["fairings"]
    fairing = lambda axle, which: wheel_fairing(axle, fairings[which])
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
        along = g.unit(g.sub(leg_end, root))
        section = g.ellipse(AFT, g.unit(g.cross(along, AFT)), gear["main_leg_chord"] / 2, gear["main_leg_thickness"] / 2, 12)
        leg = [
            piece("paint_white", g.tube([root, leg_end], lambda i: section)),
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

    # Where each leg comes out of the skin, a fairing fixed to the fuselage.
    root, axle = gear["main_leg_root"], gear["main_axle"]
    t = (fuselage_half_width(airframe, 63.0, -16.0) - root[1]) / (axle[1] - root[1])
    out = g.lerp3(root, axle, t)
    leg_foot = blister(airframe, CABIN, (out[0] + 1.0, out[2]), gear["main_leg_foot_fairing"], -0.06)
    return [part("main_gear_foot_fairings", (out[0], 0.0, out[2]),
                 [piece("paint_white", leg_foot), piece("paint_white", g.mirrored(leg_foot))])] \
        + nose + main(1) + main(-1)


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
        "ground_y": (gear["ground_wl"] - gear["ground_fs"] * tan(gear["ground_attitude"])) * metre,
        "pilot_eye": to_model(eye["fs"], eye["bl"], eye["wl"]),
        "ground_pitch": math.radians(gear["ground_attitude"]),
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
    tip_y, tip = strobe_position(airframe)
    tip_y += airframe["wing"]["strobe"]["protrusion"]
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
    out.append({"fixture": {"kind": "position", "side": "aft"}, "position": to_model(rudder["tail_light"][0], 0.0, rudder["tail_light"][1]),
                "axis": forward, "switch": "exterior", "source": "threeview:1-4: the light at the top of the rudder's trailing edge"})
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
    curves = fuselage_curves(airframe)
    parts = (
        [part("fuselage", (0.0, 0.0, 0.0), [
            *fuselage(airframe, CABIN, ("cabin_door", "cowl"), port_seams=("baggage_door",)),
            *cooling_inlets(airframe, curves), *scoop(airframe, curves), dashboard(airframe, CABIN),
        ])]
        + wing_parts(airframe, 1)
        + wing_parts(airframe, -1)
        + tail_parts(airframe)
        + fin_parts(airframe)
        + [propeller_part(airframe, PROPELLER_PITCH)]
        + gear_parts(airframe)
    )
    return {
        "name": "c172sp",
        "unit_scale": airframe["units"]["length_m"],
        "metadata": metadata(airframe),
        "materials": airframe["livery"]["materials"],
        "parts": parts,
    }
