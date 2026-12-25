"""The Piper PA-28-181 Archer III as a model description.

`build(airframe)` is a pure function from the parsed airframe.toml to the
plain-data description documented in tools/blender/ezfs_blender/
description.py. Everything is in the station frame, in the airframe file's
units (inches): x is the fuselage station (aft), y the butt line (right),
z the waterline (up).

Every dimension comes from airframe.toml, which records its source. What
is left in this file is shape: how many points, how round a tip is.
"""

import functools
import math

from ezfs_blender import geometry as g
from ezfs_blender.light_aircraft import (
    AFT, DOWN, FORWARD, LEFT, RIGHT, UP, articulation, cabin_top, chord_point, cooling_inlets, corner_setback, cylinder, dashboard,
    flap_ring, fuselage, fuselage_curves, mirror_pieces, mirror_point, part, piece, propeller_part, tan, wheel, wheel_fairing,
)

# How the cabin is made: light_aircraft.py.
CABIN = {
    "panes": {"windshield": 10, "door_window": 4, "rear_side_window": 4, "aft_window": 4},
    "lining_end": 158.0,
    "dash_depth": 11.0,
    "lip": 0.35,
    "glare_shield": (52.2, 57.8),
    "deck_end": 186.0,
    "floor": 31.0,
}


def windshield_post(airframe, curves):
    """The post between the halves of the windshield, a closed bar along the crown that shows on both sides of the glass."""
    spec = airframe["fuselage"]["glazing"]["post"]
    half = spec["width"] / 2

    def ring(fs):
        section = curves["section"](fs)
        top = section[1] + section[5][0]
        # Its ends go into the lining.
        under = top - g.lerp(0.1, 0.7, min(1.0, min(fs - spec["fs"][0], spec["fs"][1] - fs) / 1.2))
        return [(fs, -half, top + 0.35), (fs, half, top + 0.35), (fs, half, under), (fs, -half, under)]

    mesh = g.loft([ring(fs) for fs in g.subdivide([spec["fs"][0], spec["fs"][0] + 1.2, spec["fs"][1] - 1.2, spec["fs"][1]], 2.6)])
    above = lambda face: all(mesh["vertices"][i][2] > curves["section"](mesh["vertices"][i][0])[1] + curves["section"](mesh["vertices"][i][0])[5][0] for i in face)
    return {**mesh, "face_materials": ["paint_white" if above(face) else "trim_grey" for face in mesh["faces"]]}


# --- wing ----------------------------------------------------------------

def tabulated(xs, zs):
    """A function z(x) of the chord fraction through heights in percent, smooth in the square root of x: a round nose."""
    at = g.smooth_curve([(math.sqrt(x / 100.0), z / 100.0) for x, z in zip(xs, zs)])
    return functools.lru_cache(maxsize=None)(lambda x: at(math.sqrt(min(max(x, 0.0), 1.0))))


@functools.lru_cache(maxsize=None)
def laminar_section(xs, half_thickness, design_lift):
    """`upper(x)`, `lower(x)` of a six-digit section: its thickness on the a = 1.0 mean line."""
    thickness = tabulated(xs, half_thickness)

    def camber(x):
        log = lambda v: v * math.log(v) if v > 0.0 else 0.0
        return -design_lift / (4.0 * math.pi) * (log(1.0 - x) + log(x))

    return (lambda x: camber(x) + thickness(x)), (lambda x: camber(x) - thickness(x))


def wing_station(airframe, bl):
    """The wing section at butt line `bl` on the right-hand wing."""
    wing = airframe["wing"]
    plan, spec = wing["planform"], wing["section"]
    outboard = max(0.0, (bl - wing["break_bl"]) / (wing["theoretical_tip_bl"] - wing["break_bl"]))
    straight = wing["leading_edge_fs"] + plan["tip_leading_edge_aft"] * outboard
    chord = g.lerp(wing["chord"], wing["tip_chord"], outboard)
    lead = straight if bl >= plan["fairing_end_bl"] else g.polyline(
        [(plan["fuselage_bl"], plan["fairing_leading_edge_fs"]), (plan["fairing_end_bl"], wing["leading_edge_fs"])], bl)
    incidence = math.radians(g.polyline(list(zip(spec["twist_bl"], (spec["root_incidence"], spec["tip_incidence"]))), bl))
    direction = (math.cos(incidence), 0.0, -math.sin(incidence))
    # The twist is about the quarter chord.
    rise = bl * tan(spec["dihedral"]) + 0.25 * chord * (math.sin(incidence) - math.sin(math.radians(spec["root_incidence"])))
    le = (straight, bl, wing["position"]["root_leading_edge_wl"] + rise)
    upper, lower = laminar_section(tuple(spec["x"]), tuple(spec["half_thickness"]), spec["design_lift"])
    ahead = straight - lead
    if ahead <= 0.0:
        section = (upper, lower)
    else:
        # The fairing stretches the front third of the section forward.
        whole, front = chord + ahead, chord / 3.0

        def stretched(side):
            def at(x):
                along = x * whole
                inside = along * front / (front + ahead) if along < front + ahead else along - ahead
                return side(inside / chord) * chord / whole
            return at
        section, chord = (stretched(upper), stretched(lower)), whole
        le = g.sub(le, g.scale(direction, ahead))
    return {
        "le": le, "chord": chord, "chord_dir": direction,
        "up": (math.sin(incidence), 0.0, math.cos(incidence)), "section": section,
    }


def aileron_hinge_fraction(airframe, bl):
    a = airframe["aileron"]
    t = (bl - a["inboard_bl"]) / (a["outboard_bl"] - a["inboard_bl"])
    return 1.0 - g.lerp(a["inboard_chord"], a["outboard_chord"], t) / wing_station(airframe, bl)["chord"]


def wing_tip(airframe):
    """The tip cap: both corners rounded in the plan, the lower surface swept up to the upper one."""
    wing = airframe["wing"]
    plan, start = wing["planform"], wing["aileron_end_bl"]
    span = plan["tip_bl"] - start

    def cap(d):
        st = wing_station(airframe, start + d)
        upper, lower = st["section"]
        depth = max(0.03, math.sqrt(max(0.0, 1.0 - (d / span) ** 2)))
        front = corner_setback(span - d, *plan["tip_corner"])
        back = corner_setback(span - d, *plan["tip_corner_aft"])
        return {**st, "le": g.add(st["le"], g.scale(st["chord_dir"], front)), "chord": st["chord"] - front - back,
                "section": (lambda x: upper(x) * (0.55 + 0.45 * depth), lambda x: upper(x) * (0.55 + 0.45 * depth) - depth * (upper(x) - lower(x)))}

    return g.surface([cap(span * f) for f in (0.0, 0.25, 0.5, 0.7, 0.85, 0.95, 0.985, 1.0)], chordwise=14)


def tip_light(airframe):
    """The middle of the light at the front corner of the right wing's tip."""
    wing = airframe["wing"]
    st = wing_station(airframe, wing["planform"]["tip_bl"] - 2.6)
    x = wing["lights"]["chord_fraction"]
    return chord_point(st, x, 0.35 * st["section"][0](x) * st["chord"])


def wing_parts(airframe, side):
    """Fixed wing, flap and aileron of one side (`side` is +1 right, -1 left)."""
    wing, flap, aileron = airframe["wing"], airframe["flap"], airframe["aileron"]
    name = "right" if side > 0 else "left"
    station = functools.lru_cache(maxsize=None)(lambda bl: wing_station(airframe, bl))
    fairing_end = wing["planform"]["fairing_end_bl"]
    # Chord fractions of the flap's nose and of the skin's edge, at every station the same distance from the trailing edge.
    flap_x = lambda bl: 1.0 - flap["chord_fraction"] * wing["chord"] / station(bl)["chord"]
    skin_x = lambda bl: 1.0 - flap["visible_chord"] / station(bl)["chord"]
    flap_span = g.subdivide([flap["inboard_bl"], fairing_end, flap["outboard_bl"]], 30.0)
    aileron_span = g.subdivide([aileron["inboard_bl"], aileron["outboard_bl"]], 36.0)

    def over_flap(bl):
        """The upper skin where it carries on over the flap's nose."""
        st = station(bl)
        upper = st["section"][0]
        return {**st, "section": (upper, lambda x: upper(x) - 0.25 / st["chord"]), "x0": flap_x(bl) - 0.005, "x1": skin_x(bl)}

    lamp = tip_light(airframe)
    cover = g.revolve([(-2.2, 0.0), (-1.6, 1.3), (-0.4, 1.7), (1.4, 1.5), (2.6, 0.7), (3.0, 0.0)], lamp, AFT, 10)
    fixed = [
        # The centre section runs through the cabin floor to the centreline.
        piece("paint_white", g.surface([station(0.0), station(flap["inboard_bl"])], chordwise=16)),
        piece("paint_white", g.surface([{**station(bl), "x1": flap_x(bl)} for bl in flap_span], chordwise=16)),
        piece("paint_white", g.surface([over_flap(bl) for bl in flap_span], chordwise=3)),
        piece("paint_white", g.surface(
            [{**station(bl), "x1": aileron_hinge_fraction(airframe, bl)} for bl in aileron_span], chordwise=16)),
        piece("paint_accent", wing_tip(airframe)),
        piece("strobe_clear", cover),
    ]
    if side > 0:
        # The black walkway from the trailing edge to the door.
        patch = lambda bl, x: chord_point(station(bl), x, station(bl)["section"][0](x) * station(bl)["chord"] + 0.12)
        rows = [[patch(bl, g.lerp(0.42, skin_x(bl) - 0.01, k / 8)) for k in range(9)] for bl in (23.0, 28.0, 33.0, 38.0)]
        fixed.append(piece("walkway_black", g.loft(rows, cap_start=False, cap_end=False, closed=False)))
    flap_pieces = [piece("paint_white", g.loft([flap_ring(station(bl), skin_x(bl), flap_x(bl)) for bl in flap_span]))]
    aileron_pieces = [piece("paint_white", g.surface(
        [{**station(bl), "x0": aileron_hinge_fraction(airframe, bl)} for bl in aileron_span], chordwise=6))]

    # Hinge lines, inboard end to outboard end on the right-hand wing.
    below = -flap["pivot_below_nose"]
    flap_line = [chord_point(station(bl), flap_x(bl), below) for bl in (flap_span[0], flap_span[-1])]
    aileron_line = [chord_point(station(bl), aileron_hinge_fraction(airframe, bl)) for bl in (aileron_span[0], aileron_span[-1])]

    def hinge(line):
        """Pivot at mid span and the axis about which positive rotation lowers the trailing edge."""
        a, b = (line if side > 0 else [mirror_point(p) for p in reversed(line)])
        return g.lerp3(a, b, 0.5), g.unit(g.sub(b, a))

    flip = (lambda pieces: pieces) if side > 0 else mirror_pieces
    flap_pivot, flap_axis = hinge(flap_line)
    aileron_pivot, aileron_axis = hinge(aileron_line)
    root = station(flap["inboard_bl"])["le"]
    return [
        part("wing_" + name, (root[0], side * root[1], root[2]), flip(fixed)),
        part("flap_" + name, flap_pivot, flip(flap_pieces), parent="wing_" + name,
             articulation=articulation(airframe, "flap_" + name, flap_axis)),
        part("aileron_" + name, aileron_pivot, flip(aileron_pieces), parent="wing_" + name,
             articulation=articulation(airframe, "aileron_" + name, aileron_axis)),
    ]


# --- tail ----------------------------------------------------------------

def tail_station(airframe, bl):
    """The stabilator's section at butt line `bl`, with the tip's corners rounded."""
    stab = airframe["stabilizer"]
    front = corner_setback(stab["half_span"] - bl, *stab["tip_corner"])
    back = corner_setback(stab["half_span"] - bl, *stab["tip_corner_aft"])
    chord = stab["chord"] - front - back
    # The cap is thinner towards its end.
    thin = max(0.03, 1.0 - max(0.0, (bl - stab["rib_bl"]) / (stab["half_span"] - stab["rib_bl"])) ** 3)
    return {
        "le": (stab["hinge_fs"] - stab["hinge_chord_fraction"] * stab["chord"] + front, bl, stab["wl"]),
        "chord": chord, "chord_dir": AFT, "up": UP,
        "section": g.naca4(0.0, 0.4, stab["thickness_ratio"] * thin),
    }


def stabilator_parts(airframe, side):
    stab, tab = airframe["stabilizer"], airframe["elevator_tab"]
    name = "right" if side > 0 else "left"
    station = lambda bl: tail_station(airframe, bl)
    tab_x = 1.0 - tab["chord"] / stab["chord"]
    tip = [stab["half_span"] - (stab["half_span"] - stab["rib_bl"]) * f for f in (1.0, 0.75, 0.5, 0.3, 0.15, 0.05, 0.0)]
    surface = [
        piece("paint_white", g.surface([{**station(bl), "x1": tab_x} for bl in (stab["root_bl"], tab["outboard_bl"])], chordwise=12)),
        piece("paint_white", g.surface([station(bl) for bl in (tab["outboard_bl"], stab["rib_bl"])], chordwise=14)),
        piece("paint_accent", g.surface([station(bl) for bl in tip], chordwise=12)),
    ]
    tab_pieces = [piece("paint_white", g.surface(
        [{**station(bl), "x0": tab_x} for bl in (tab["inboard_bl"], tab["outboard_bl"] - 0.2)], chordwise=3))]
    flip = (lambda pieces: pieces) if side > 0 else mirror_pieces
    return [
        part("horizontal_tail_" + name, (stab["hinge_fs"], side * 20.0, stab["wl"]), flip(surface),
             articulation=articulation(airframe, "horizontal_tail_" + name, RIGHT)),
        part("elevator_tab_" + name, (station(0.0)["le"][0] + tab_x * stab["chord"], side * 28.0, stab["wl"]), flip(tab_pieces),
             parent="horizontal_tail_" + name, articulation=articulation(airframe, "elevator_tab_" + name, RIGHT)),
    ]


def on_line(a, b, wl):
    """The station of the line through two points (FS, WL) at a waterline."""
    return a[0] + (wl - a[1]) * (b[0] - a[0]) / (b[1] - a[1])


def fin_station(airframe, wl):
    """The vertical tail's section at `wl`, fin and rudder as one aerofoil; `hinge` is the chord fraction of the hinge."""
    fin, rudder = airframe["fin"], airframe["rudder"]
    lead = g.smooth_curve([(z, x) for x, z in fin["leading_edge"]])(max(wl, fin["leading_edge"][0][1]))
    trail = on_line(rudder["trailing_foot"], rudder["trailing_top"], wl)
    chord = trail - lead
    foot, top = fin["leading_edge"][0][1], fin["leading_edge"][-1][1]
    return {
        "le": (lead, 0.0, wl), "chord": chord, "chord_dir": AFT, "up": RIGHT,
        "section": g.naca4(0.0, 0.4, g.lerp(fin["thickness"], fin["tip_thickness"], min(1.0, max(0.0, (wl - foot) / (top - foot)))) / chord),
        "hinge": (on_line(rudder["hinge_foot"], rudder["hinge_top"], wl) - lead) / chord,
    }


def fin_parts(airframe):
    fin, rudder = airframe["fin"], airframe["rudder"]
    station = lambda wl: fin_station(airframe, wl)
    ahead = lambda wl: {**station(wl), "x1": station(wl)["hinge"] - 0.15 / station(wl)["chord"]}
    behind = lambda wl: {**station(wl), "x0": station(wl)["hinge"]}
    marks = [z for _, z in fin["leading_edge"]]
    top = marks[-1]

    # The top rib slopes down aft, with the rounded cap over it.
    fall = (fin["leading_edge"][-1][1] - rudder["trailing_top"][1]) / (rudder["trailing_top"][0] - fin["leading_edge"][-1][0])
    (cap_fs, cap_wl), aft = fin["cap"][-1], fin["top_aft"]
    first = station(top)

    def cap_ring(f):
        """The outline of the cap at the fraction `f` of its height, seen from above."""
        lead = g.lerp(first["le"][0], cap_fs, 1.0 - math.sqrt(1.0 - f * f))
        trail = g.lerp(rudder["trailing_top"][0], aft[0], f)
        upper = first["section"][0]
        thin = math.sqrt(1.0 - (0.97 * f) ** 2)

        def at(x, sign):
            fs = lead + x * (trail - lead)
            base = top - fall * (fs - first["le"][0])
            crown = g.lerp(cap_wl, aft[1], max(0.0, (fs - cap_fs) / (aft[0] - cap_fs)))
            return (fs, sign * upper(x) * first["chord"] * thin, g.lerp(base, crown, f))

        xs = g.chord_fractions(0.0, 1.0, 10)
        return [at(x, 1.0) for x in reversed(xs)] + [at(x, -1.0) for x in xs[1:-1]]

    # The skins end at the sloping rib: clip each section's height along it.
    def sloped(mesh):
        lowest = 88.0
        def clip(v):
            limit = top - fall * (v[0] - first["le"][0])
            share = g.smooth_step(lowest, top, v[2]) if v[2] > lowest else 0.0
            return (v[0], v[1], v[2] - share * (top - limit))
        return g.transformed(mesh, clip)

    levels = g.subdivide([rudder["trailing_foot"][1] + 0.3] + marks, 6.0)
    fixed = [
        piece("paint_white", sloped(g.surface([ahead(wl) for wl in levels], chordwise=12))),
        piece("paint_accent", g.loft([cap_ring(f) for f in (0.0, 0.35, 0.65, 0.85, 0.96, 1.0)])),
    ]
    rudder_levels = g.subdivide([rudder["trailing_foot"][1], 70.0, 88.0, top], 9.0)
    hinge_axis = g.unit((rudder["hinge_foot"][0] - rudder["hinge_top"][0], 0.0, rudder["hinge_foot"][1] - rudder["hinge_top"][1]))
    middle = g.lerp3((rudder["hinge_foot"][0], 0.0, rudder["hinge_foot"][1]), (rudder["hinge_top"][0], 0.0, rudder["hinge_top"][1]), 0.5)
    light_fs, light_wl = rudder["tail_light"]
    lamp = g.revolve([(-3.0, 1.0), (0.0, 1.0), (0.9, 0.7), (1.3, 0.0)], (light_fs - 1.3, 0.0, light_wl), AFT, 10)
    return [
        part("fin", (fin["leading_edge"][0][0], 0.0, fin["leading_edge"][0][1]), fixed),
        part("rudder", middle, [
            piece("paint_white", sloped(g.surface([behind(wl) for wl in rudder_levels], chordwise=6))),
        ], parent="fin", articulation=articulation(airframe, "rudder", hinge_axis)),
        part("tail_light", (light_fs, 0.0, light_wl), [piece("strobe_clear", lamp)]),
    ]


# --- landing gear --------------------------------------------------------

def gear_parts(airframe):
    gear, size = airframe["gear"], airframe["gear"]["tire_sizes"]
    fairings = gear["fairings"]
    radius = size["diameter"] / 2
    nose_axle, top = tuple(gear["nose_axle"]), tuple(gear["nose_strut_top"])
    fork_top = g.add(nose_axle, (0.6, 0.0, radius + 1.6))
    down = g.unit(g.sub(fork_top, top))
    along = lambda t: g.lerp3(top, fork_top, t)
    fork = [
        cylinder(g.add(fork_top, (0.0, side * a, 0.0)), g.add(end, (0.0, side * b, 0.0)), r, 8)
        for side in (-1.0, 1.0)
        for a, end, b, r in ((0.8, fork_top, 4.0, 0.8), (4.0, nose_axle, 4.0, 0.7))
    ]
    nose = [
        part("nose_gear_steering", top, [piece("paint_white", cylinder(along(-0.1), along(0.5), 1.7))],
             articulation=articulation(airframe, "nose_gear_steering", down)),
        part("nose_strut", fork_top, [piece("aluminium", m) for m in [cylinder(along(0.3), along(1.02), 1.2)] + fork],
             parent="nose_gear_steering", articulation=articulation(airframe, "nose_strut", g.scale(down, -1.0))),
        part("nose_wheel", nose_axle, wheel(nose_axle, size["diameter"], size["width"]),
             parent="nose_strut", articulation=articulation(airframe, "nose_wheel", LEFT)),
        part("nose_wheel_fairing", nose_axle, [wheel_fairing(nose_axle, fairings["nose"])], parent="nose_strut"),
    ]

    length, width, foot = gear["housing"]

    def main(side):
        name = "right" if side > 0 else "left"
        flip = (lambda p: p) if side > 0 else mirror_point
        sided = (lambda pieces: pieces) if side > 0 else mirror_pieces
        axle = tuple(gear["main_axle"])
        leg = lambda wl: (axle[0], gear["main_strut_bl"], wl)
        top_wl = gear["main_strut_top_wl"]
        outline = g.ellipse(AFT, RIGHT, length / 2, width / 2, 16)
        housing = piece("paint_white", g.tube([leg(top_wl), leg(foot)], lambda i: outline))
        strut = [
            piece("aluminium", cylinder(leg(top_wl - 3.0), leg(axle[2]), 1.3)),
            piece("aluminium", cylinder(leg(axle[2]), axle, 0.8, 8)),
        ]
        return [
            part("main_gear_housing_" + name, flip(leg(top_wl)), sided([housing])),
            part("main_gear_strut_" + name, flip(leg(foot)), sided(strut),
                 articulation=articulation(airframe, "main_gear_strut_" + name, UP)),
            part("main_wheel_" + name, flip(axle), sided(wheel(axle, size["diameter"], size["width"])),
                 parent="main_gear_strut_" + name, articulation=articulation(airframe, "main_wheel_" + name, LEFT)),
            part("main_wheel_fairing_" + name, flip(axle), sided([wheel_fairing(axle, fairings["main"])]),
                 parent="main_gear_strut_" + name),
        ]

    return nose + main(1) + main(-1)


# --- the airplane --------------------------------------------------------

def lights(airframe, to_model):
    """The airplane's own lights, where the model draws them. Model frame;
    the fixtures' photometry is the `lights` crate's (lights/src/fixture.rs)."""
    tip = tip_light(airframe)
    forward = [0.0, 0.0, -1.0]
    angled = [0.0, -math.sin(math.radians(4.0)), -math.cos(math.radians(4.0))]
    source = "mm:33-40-00: position light and strobe in each wing tip"
    out = []
    for side, bl in (("left", -1.0), ("right", 1.0)):
        at = to_model(tip[0], bl * (tip[1] + 1.8), tip[2])
        out.append({"fixture": {"kind": "position", "side": side}, "position": at, "axis": forward, "switch": "exterior", "source": source})
        out.append({"fixture": {"kind": "anticollision", "white": True, "rate": 50.0}, "position": at, "axis": forward, "switch": "exterior",
                    "source": source + "; 50 flashes a minute, within 14 CFR 23.1401's 40 to 100: rule"})
    aft = airframe["rudder"]["tail_light"]
    out.append({"fixture": {"kind": "position", "side": "aft"}, "position": to_model(aft[0], 0.0, aft[1]),
                "axis": forward, "switch": "exterior", "source": "the light at the end of the tailcone: place estimated"})
    # The handbook has one landing light in each wing tip. Their beams are rules: no figure was read for them.
    for bl in (-1.0, 1.0):
        out.append({"fixture": {"kind": "beam", "peak": 60000.0, "half": 7.0}, "position": to_model(tip[0] - 2.2, bl * tip[1], tip[2]), "axis": angled,
                    "switch": "landing", "source": "mm:33-40-00: a landing light in each wing tip; the beam is a rule"})
    return out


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
        "origin": "manufacturer's datum: 78.4 in ahead of the wing's straight leading edge, on the centreline, at waterline 0",
        "reference_cg": to_model(cg["fs"], 0.0, cg["wl"]),
        "reference_weight_kg": cg["weight"] * units["weight_kg"],
        "ground_y": (gear["ground_wl"] - gear["ground_fs"] * tan(gear["ground_attitude"])) * metre,
        "pilot_eye": to_model(eye["fs"], eye["bl"], eye["wl"]),
        "ground_pitch": math.radians(gear["ground_attitude"]),
        "controls": airframe["controls"],
        "sources": {key: "{} ({}), {}".format(s["title"], s.get("number", "-"), s.get("revision", "")) for key, s in airframe["sources"].items()},
        "lights": lights(airframe, to_model),
    }


def build(airframe):
    """The whole airplane as a model description."""
    curves = fuselage_curves(airframe)
    body = [
        *fuselage(airframe, CABIN, ("cowl",), starboard_seams=("cabin_door", "baggage_door")),
        *cooling_inlets(airframe, curves), dashboard(airframe, CABIN),
    ]
    return {
        "name": "pa28",
        "unit_scale": airframe["units"]["length_m"],
        "metadata": metadata(airframe),
        "materials": airframe["livery"]["materials"],
        "parts": (
            [part("fuselage", (0.0, 0.0, 0.0), body),
             {**part("cabin_top", (0.0, 0.0, 0.0), [*cabin_top(airframe, CABIN), windshield_post(airframe, curves)], parent="fuselage"), "outside_only": True}]
            + wing_parts(airframe, 1) + wing_parts(airframe, -1)
            + stabilator_parts(airframe, 1) + stabilator_parts(airframe, -1)
            + fin_parts(airframe)
            + [propeller_part(airframe, airframe["propeller"]["pitch"])]
            + gear_parts(airframe)
        ),
    }
