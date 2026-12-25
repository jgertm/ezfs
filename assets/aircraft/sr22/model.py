"""The Cirrus SR22 as a model description.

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
    flap_ring, fuselage, fuselage_curves, laminar_section, mirror_pieces, mirror_point, on_line, part, piece, propeller_part,
    tan, wheel, wheel_fairing,
)

# How the cabin is made: light_aircraft.py.
CABIN = {
    "panes": {"windshield": 10, "door_window": 4, "rear_side_window": 4},
    "lining_end": 222.0,
    "dash_depth": 18.0,
    "lip": 0.35,
    "glare_shield": (115.0, 115.0),
    "apron": True,
    "deck_end": 252.0,
    "floor": 89.8,
}


# --- wing ----------------------------------------------------------------

def wing_station(airframe, bl):
    """The wing section at butt line `bl` on the right-hand wing."""
    wing = airframe["wing"]
    plan, spec = wing["planform"], wing["section"]
    lead, trail = g.polyline(plan["leading_edge"], bl), g.polyline(plan["trailing_edge"], bl)
    incidence = math.radians(g.polyline(list(zip(spec["twist_bl"], (spec["root_incidence"], spec["tip_incidence"]))), bl))
    position = wing["position"]
    return {
        "le": (lead, bl, position["leading_edge_wl"] + (bl - position["bl"]) * tan(spec["dihedral"])),
        "chord": trail - lead, "chord_dir": (math.cos(incidence), 0.0, -math.sin(incidence)),
        "up": (math.sin(incidence), 0.0, math.cos(incidence)),
        "section": laminar_section(tuple(spec["x"]), tuple(spec["half_thickness"]), spec["design_lift"]),
    }


def wing_tip(airframe):
    """The tip cap: the leading edge swept back to the tip, the lower surface swept up to the upper one."""
    wing = airframe["wing"]
    start, tip = airframe["aileron"]["outboard_bl"], wing["planform"]["tip_bl"]
    curve = wing["planform"]["tip_leading_edge"]
    lead = g.smooth_curve([(b, fs) for b, fs in curve])

    def cap(bl):
        st = wing_station(airframe, bl)
        upper, lower = st["section"]
        aft = max(0.0, lead(bl) - st["le"][0]) if bl > curve[0][0] else 0.0
        depth = max(0.03, math.sqrt(max(0.0, 1.0 - ((bl - start) / (tip - start)) ** 2.6)))
        return {**st, "le": g.add(st["le"], g.scale(st["chord_dir"], aft)), "chord": max(0.8, st["chord"] - aft),
                "section": (lambda x: upper(x) * (0.55 + 0.45 * depth), lambda x: upper(x) * (0.55 + 0.45 * depth) - depth * (upper(x) - lower(x)))}

    return g.surface([cap(bl) for bl in [start, 208.0] + [p[0] for p in curve]], chordwise=12)


def tip_light(airframe):
    """The middle of the light in the leading edge of the right wing's tip."""
    lights = airframe["wing"]["lights"]
    return (lights["fs"], lights["bl"], wing_station(airframe, lights["bl"])["le"][2] + lights["above_chord"])


def wing_parts(airframe, side):
    """Fixed wing, flap and aileron of one side (`side` is +1 right, -1 left)."""
    flap, aileron = airframe["flap"], airframe["aileron"]
    name = "right" if side > 0 else "left"
    station = functools.lru_cache(maxsize=None)(lambda bl: wing_station(airframe, bl))
    flap_x = 1.0 - flap["chord_fraction"]
    skin_x = lambda bl: 1.0 - flap["visible_chord"] / station(bl)["chord"]
    aileron_x = 1.0 - aileron["chord_fraction"]
    flap_span = g.subdivide([flap["inboard_bl"], flap["outboard_bl"]], 36.0)
    aileron_span = g.subdivide([aileron["inboard_bl"], aileron["outboard_bl"]], 30.0)

    def over_flap(bl):
        """The upper skin where it carries on over the flap's nose."""
        st = station(bl)
        upper = st["section"][0]
        return {**st, "section": (upper, lambda x: upper(x) - 0.25 / st["chord"]), "x0": flap_x - 0.005, "x1": skin_x(bl)}

    lamp = tip_light(airframe)
    cover = g.revolve([(-2.4, 0.0), (-1.8, 0.9), (-0.4, 1.3), (1.4, 1.2), (2.6, 0.6), (3.0, 0.0)], lamp, AFT, 10)
    fixed = [
        # The centre section runs through the cabin floor to the centreline.
        piece("paint_white", g.surface([station(0.0), station(flap["inboard_bl"])], chordwise=16)),
        piece("paint_white", g.surface([{**station(bl), "x1": flap_x} for bl in flap_span], chordwise=16)),
        piece("paint_white", g.surface([over_flap(bl) for bl in flap_span], chordwise=3)),
        piece("paint_white", g.surface([{**station(bl), "x1": aileron_x} for bl in aileron_span], chordwise=16)),
        piece("paint_accent", wing_tip(airframe)),
        piece("strobe_clear", cover),
    ]
    # The walkway from the trailing edge to the door: both sides have one.
    patch = lambda bl, x: chord_point(station(bl), x, station(bl)["section"][0](x) * station(bl)["chord"] + 0.12)
    rows = [[patch(bl, g.lerp(0.42, skin_x(bl) - 0.01, k / 8)) for k in range(9)] for bl in (26.0, 31.0, 37.0, 42.0)]
    fixed.append(piece("walkway_grey", g.loft(rows, cap_start=False, cap_end=False, closed=False)))
    flap_pieces = [piece("paint_white", g.loft([flap_ring(station(bl), skin_x(bl), flap_x) for bl in flap_span]))]
    aileron_pieces = [piece("paint_white", g.surface([{**station(bl), "x0": aileron_x} for bl in aileron_span], chordwise=6))]

    # Hinge lines, inboard end to outboard end on the right-hand wing.
    flap_line = [chord_point(station(bl), flap_x, -flap["pivot_below_nose"]) for bl in (flap_span[0], flap_span[-1])]
    aileron_line = [chord_point(station(bl), aileron_x) for bl in (aileron_span[0], aileron_span[-1])]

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
    """The tailplane's section at butt line `bl`, stabilizer and elevator as one aerofoil; `hinge` is the chord fraction of the hinge."""
    stab = airframe["stabilizer"]
    lead, trail = g.polyline(stab["leading_edge"], bl), g.polyline(stab["trailing_edge"], bl)
    front = corner_setback(stab["half_span"] - bl, *stab["tip_corner"])
    chord = trail - lead - front
    # The cap is thinner towards its end.
    thin = max(0.03, 1.0 - max(0.0, (bl - stab["rib_bl"]) / (stab["half_span"] - stab["rib_bl"])) ** 3)
    return {
        "le": (lead + front, bl, stab["wl"]), "chord": chord, "chord_dir": AFT, "up": UP,
        "section": g.naca4(0.0, 0.4, stab["thickness_ratio"] * thin), "hinge": (stab["hinge_fs"] - lead - front) / chord,
    }


def tailplane_parts(airframe, side):
    stab, tab = airframe["stabilizer"], airframe["elevator_tab"]
    name = "right" if side > 0 else "left"
    station = lambda bl: tail_station(airframe, bl)
    rib, root = stab["rib_bl"], stab["elevator_root_bl"]
    tip = [stab["half_span"] - (stab["half_span"] - rib) * f for f in (1.0, 0.75, 0.5, 0.3, 0.15, 0.05, 0.0)]
    fixed = [
        piece("paint_white", g.surface([{**station(bl), "x1": station(bl)["hinge"]} for bl in (0.0, rib)], chordwise=12)),
        piece("paint_accent", g.surface([station(bl) for bl in tip], chordwise=12)),
    ]
    tab_x = lambda bl: 1.0 - tab["chord"] / station(bl)["chord"]
    ahead = lambda bl: {**station(bl), "x0": station(bl)["hinge"]}
    tab_ends = (tab["inboard_bl"], tab["outboard_bl"])
    elevator = [
        piece("paint_white", g.surface([ahead(root), ahead(tab_ends[0])], chordwise=6)),
        piece("paint_white", g.surface([{**ahead(bl), "x1": tab_x(bl)} for bl in tab_ends], chordwise=5)),
        piece("paint_white", g.surface([ahead(tab_ends[1]), ahead(rib - 0.2)], chordwise=6)),
    ]
    tab_pieces = [piece("paint_white", g.surface([{**station(bl), "x0": tab_x(bl)} for bl in (tab_ends[0] + 0.1, tab_ends[1] - 0.1)], chordwise=2))]
    middle = (tab_ends[0] + tab_ends[1]) / 2
    flip = (lambda pieces: pieces) if side > 0 else mirror_pieces
    return [
        part("horizontal_tail_" + name, (stab["leading_edge"][0][0], side * 4.0, stab["wl"]), flip(fixed)),
        part("elevator_" + name, (stab["hinge_fs"], side * rib / 2, stab["wl"]), flip(elevator), parent="horizontal_tail_" + name,
             articulation=articulation(airframe, "elevator_" + name, RIGHT)),
        part("elevator_tab_" + name, (station(middle)["le"][0] + tab_x(middle) * station(middle)["chord"], side * middle, stab["wl"]),
             flip(tab_pieces), parent="elevator_" + name, articulation=articulation(airframe, "elevator_tab_" + name, RIGHT)),
    ]


def fin_station(airframe, wl):
    """The vertical tail's section at `wl`, fin and rudder as one aerofoil; `hinge` is the chord fraction of the hinge."""
    fin, rudder = airframe["fin"], airframe["rudder"]
    foot, top = fin["leading_edge"][0][1], fin["leading_edge"][-1][1]
    lead = g.smooth_curve([(z, x) for x, z in fin["leading_edge"]])(max(wl, foot))
    trail = g.polyline([(z, x) for x, z in rudder["trailing_edge"]], wl)
    chord = trail - lead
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
    top, cap = fin["leading_edge"][-1][1], fin["cap"]
    first = station(top)
    lead = g.smooth_curve([(z, x) for x, z in cap["leading_edge"]])
    crown = cap["leading_edge"][-1][1]

    def cap_ring(wl):
        f = (wl - top) / (crown - top)
        st = {**first, "le": (lead(wl), 0.0, wl), "chord": g.lerp(first["le"][0] + first["chord"], cap["aft_fs"], f) - lead(wl)}
        thin = math.sqrt(1.0 - (0.97 * f) ** 2) * first["chord"] / st["chord"]
        half = first["section"][0]
        return {**st, "section": (lambda x: half(x) * thin, lambda x: -half(x) * thin)}

    levels = g.subdivide([rudder["hinge_foot"][1] + 0.3] + [z for _, z in fin["leading_edge"]], 9.0)
    fixed = [
        piece("paint_white", g.surface([ahead(wl) for wl in levels], chordwise=12)),
        piece("paint_accent", g.surface([cap_ring(g.lerp(top, crown, f)) for f in (0.0, 0.35, 0.65, 0.85, 0.96, 1.0)], chordwise=12)),
    ]
    rudder_levels = g.subdivide([z for _, z in rudder["trailing_edge"]][:-1] + [top - 0.2], 14.0)
    hinge_axis = g.unit((rudder["hinge_foot"][0] - rudder["hinge_top"][0], 0.0, rudder["hinge_foot"][1] - rudder["hinge_top"][1]))
    middle = g.lerp3((rudder["hinge_foot"][0], 0.0, rudder["hinge_foot"][1]), (rudder["hinge_top"][0], 0.0, rudder["hinge_top"][1]), 0.5)
    return [
        part("fin", (fin["leading_edge"][0][0], 0.0, fin["leading_edge"][0][1]), fixed),
        part("rudder", middle, [piece("paint_white", g.surface([behind(wl) for wl in rudder_levels], chordwise=6))],
             parent="fin", articulation=articulation(airframe, "rudder", hinge_axis)),
    ]


# --- landing gear --------------------------------------------------------

def gear_parts(airframe):
    gear, sizes, fairings = airframe["gear"], airframe["gear"]["tire_sizes"], airframe["gear"]["fairings"]
    nose_axle, top = tuple(gear["nose_axle"]), tuple(gear["nose_strut_top"])
    knee = tuple(gear["nose_strut_foot"])
    side_of = lambda p, bl: (p[0], bl, p[2])
    # The tube ends ahead of the wheel, and a fork trails from it to the axle.
    fork = [cylinder(side_of(knee, side * 0.6), side_of(knee, side * 3.6), 0.8, 8) for side in (-1.0, 1.0)] \
        + [cylinder(side_of(knee, side * 3.6), side_of(nose_axle, side * 3.6), 0.7, 8) for side in (-1.0, 1.0)]
    nose = [
        part("nose_strut", top, [piece("paint_white", cylinder(top, knee, 1.3))], articulation=articulation(airframe, "nose_strut", UP)),
        part("nose_gear_steering", knee, [piece("aluminium", m) for m in fork], parent="nose_strut",
             articulation=articulation(airframe, "nose_gear_steering", DOWN)),
        part("nose_wheel", nose_axle, wheel(nose_axle, sizes["nose_diameter"], sizes["nose_width"]),
             parent="nose_gear_steering", articulation=articulation(airframe, "nose_wheel", LEFT)),
        part("nose_wheel_fairing", nose_axle, [wheel_fairing(nose_axle, fairings["nose"])], parent="nose_gear_steering"),
    ]

    def main(side):
        name = "right" if side > 0 else "left"
        flip = (lambda p: p) if side > 0 else mirror_point
        sided = (lambda pieces: pieces) if side > 0 else mirror_pieces
        axle, root, bend = tuple(gear["main_axle"]), tuple(gear["main_leg_root"]), tuple(gear["main_leg_top"])
        leg_end = g.add(axle, (0.0, -sizes["main_width"] / 2 - 0.5, 1.0))
        along = g.unit(g.sub(leg_end, bend))
        upper = g.ellipse(AFT, g.unit(g.cross(along, AFT)), gear["main_leg_chord"][0] / 2, gear["main_leg_thickness"] / 2, 12)
        lower = g.ellipse(AFT, g.unit(g.cross(along, AFT)), gear["main_leg_chord"][1] / 2, gear["main_leg_thickness"] / 2, 12)
        leg = [
            piece("paint_white", g.tube([bend, leg_end], lambda i: (upper, lower)[i])),
            piece("aluminium", cylinder(leg_end, g.add(axle, (0.0, sizes["main_width"] / 2, 0.0)), 0.7, 8)),
        ]
        return [
            part("main_gear_leg_" + name, flip(root), sided(leg),
                 articulation=articulation(airframe, "main_gear_leg_" + name, AFT if side > 0 else FORWARD)),
            part("main_wheel_" + name, flip(axle), sided(wheel(axle, sizes["main_diameter"], sizes["main_width"])),
                 parent="main_gear_leg_" + name, articulation=articulation(airframe, "main_wheel_" + name, LEFT)),
            part("main_wheel_fairing_" + name, flip(axle), sided([wheel_fairing(axle, fairings["main"])]),
                 parent="main_gear_leg_" + name),
        ]

    return nose + main(1) + main(-1)


# --- the airplane --------------------------------------------------------

def lights(airframe, to_model):
    """The airplane's own lights, where the model draws them. Model frame;
    the fixtures' photometry is the `lights` crate's (lights/src/fixture.rs)."""
    tip = tip_light(airframe)
    forward = [0.0, 0.0, -1.0]
    angled = [0.0, -math.sin(math.radians(4.0)), -math.cos(math.radians(4.0))]
    source = "poh:7-74: navigation lights with integral strobes in the wing tips"
    out = []
    for side, bl in (("left", -1.0), ("right", 1.0)):
        at = to_model(tip[0], bl * (tip[1] + 1.6), tip[2])
        out.append({"fixture": {"kind": "position", "side": side}, "position": at, "axis": forward, "switch": "exterior", "source": source})
        out.append({"fixture": {"kind": "anticollision", "white": True, "rate": 50.0}, "position": at, "axis": forward, "switch": "exterior",
                    "source": source + "; 50 flashes a minute, within 14 CFR 23.1401's 40 to 100: rule"})
        # No light is on the tail: the white one that shines aft is in each tip.
        aft = airframe["wing"]["lights"]["aft"]
        out.append({"fixture": {"kind": "position", "side": "aft"},
                    "position": to_model(aft[0], bl * aft[1], wing_station(airframe, aft[1])["le"][2] + aft[2]),
                    "axis": forward, "switch": "exterior", "source": source + "; the place of the white one is estimated"})
    cowl = airframe["fuselage"]["landing_light"]
    out.append({"fixture": {"kind": "beam", "peak": 120000.0, "half": 7.0}, "position": to_model(cowl["fs"] - 0.6, 0.0, cowl["wl"]), "axis": angled,
                "switch": "landing", "source": "poh:7-74: a discharge lamp in the lower cowl; the beam is a rule"})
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
        "origin": "manufacturer's datum: 100 in ahead of the firewall, on the centreline, at waterline 0",
        "reference_cg": to_model(cg["fs"], 0.0, cg["wl"]),
        "reference_weight_kg": cg["weight"] * units["weight_kg"],
        "ground_y": (gear["ground_wl"] - gear["ground_fs"] * tan(gear["ground_attitude"])) * metre,
        "pilot_eye": to_model(eye["fs"], eye["bl"], eye["wl"]),
        "ground_pitch": math.radians(gear["ground_attitude"]),
        "controls": airframe["controls"],
        "sources": {key: "{} ({}), {}".format(s["title"], s.get("number", "-"), s.get("revision", "")) for key, s in airframe["sources"].items()},
        "lights": lights(airframe, to_model),
    }


def landing_light(airframe):
    """The lamp in the front of the lower cowl."""
    spec = airframe["fuselage"]["landing_light"]
    at = (spec["fs"], 0.0, spec["wl"])
    return piece("strobe_clear", g.revolve([(-3.0, spec["radius"]), (0.0, spec["radius"]), (0.4, spec["radius"] * 0.6), (0.5, 0.0)], at, FORWARD, 12))


def build(airframe):
    """The whole airplane as a model description."""
    curves = fuselage_curves(airframe)
    body = [
        *fuselage(airframe, CABIN, ("cowl", "cabin_door"), port_seams=("baggage_door",)),
        *cooling_inlets(airframe, curves), dashboard(airframe, CABIN), landing_light(airframe),
    ]
    prop = airframe["propeller"]
    return {
        "name": "sr22",
        "unit_scale": airframe["units"]["length_m"],
        "metadata": metadata(airframe),
        "materials": airframe["livery"]["materials"],
        "parts": (
            [part("fuselage", (0.0, 0.0, 0.0), body),
             {**part("cabin_top", (0.0, 0.0, 0.0), cabin_top(airframe, CABIN), parent="fuselage"), "outside_only": True}]
            + wing_parts(airframe, 1) + wing_parts(airframe, -1)
            + tailplane_parts(airframe, 1) + tailplane_parts(airframe, -1)
            + fin_parts(airframe)
            + [propeller_part(airframe, prop["drawn_pitch"], prop["blades"], prop["drawn_chord"])]
            + gear_parts(airframe)
        ),
    }
