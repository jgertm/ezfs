"""737-800 in metres aft, right and up from the tip of the nose and the ground.

The outlines are in airframe.toml, from Boeing's drawing for airport planning.
This file holds the shape between them: cross-sections, windows, engines and gear.
"""

import math

from ezfs_blender import geometry as g
from ezfs_blender import transport as t
from ezfs_blender.transport import AFT, lathe, paint, turned

# --- fuselage --------------------------------------------------------------

# The height of the greatest width: the upper lobe is a circle about it.
WIDEST = g.smooth_curve([(0, 2.97), (.5, 2.98), (1.5, 3.02), (3, 3.20), (5, 3.42), (8, 3.60), (26, 3.60), (30, 3.72), (34, 4.12), (38.02, 4.40)])
# The exponent of the section above the greatest width. The nose has broad shoulders about the
# windows: the view from the front (acaps 4.4) has the post beside the windshield 0.7 to 0.8 m from the middle.
SHOULDER = [(0, 2.0), (1.0, 2.1), (1.9, 2.5), (2.2, 2.7), (3.0, 2.55), (5.0, 2.0)]
# Where the paint of the belly ends.
BELLY = 2.42


def windows(body):
    """The windows of the cabin, 20 inches apart."""
    for i in range(49):
        # The duct of the air conditioning has no window.
        if i != 11:
            yield t.cabin_window(body, 6.35 + .508 * i, 3.87, (.115, .165))


def doors(body):
    for x0, x1, z0, z1 in ((4.55, 5.42, 2.72, 4.56), (31.62, 32.38, 2.72, 4.56), (16.15, 16.66, 3.28, 4.26), (17.17, 17.68, 3.28, 4.26)):
        for sign in (1, -1):
            yield from turned([t.door_seam(body, x0, x1, z0, z1)], sign)
    for x0, x1 in ((8.6, 9.82), (25.4, 26.62)):
        yield t.door_seam(body, x0, x1, 1.72, 2.58)


# The fairing between the wing and the fuselage: station, half width, bottom and top. Its shape is estimated.
FAIRING = [
    (12.2, .70, 1.62, 2.4), (12.9, 1.30, 1.50, 2.7), (13.9, 1.72, 1.45, 2.95), (15.0, 1.95, 1.43, 3.0), (18.0, 2.16, 1.43, 3.04),
    (21.0, 2.14, 1.43, 3.04), (22.5, 1.78, 1.44, 2.95), (24.0, 1.25, 1.51, 2.7), (25.2, .65, 1.62, 2.4)]

# The edges of the windows of the flight deck, and the panes between them: ezfs_blender.transport.Glazing.
# The drawing of the view from the flight deck (acaps 4.4) gives the stations, and the post beside the
# windshield 29 degrees from the eye. It is not to scale: the heights come from its angles, which
# cockpit_view_test.py checks.
EDGES = [(0.0, 0.0, 4.06, 4.43), (1.89, 2.16, 3.96, 4.435), (2.49, 2.64, 3.77, 4.445), (3.36, 3.14, 4.24, 4.48), (4.25, 4.25, 4.24, 4.48)]
PANES = [(.04, .97), (1.03, 1.96), (2.04, 2.95)]
FLOOR, PANEL = 3.05, 1.755

# --- lifting surfaces --------------------------------------------------------

# Thickness over chord along the span. Boeing's drawing does not give it: estimates.
THICKNESS = {"wing": [(0, .150), (5.5, .125), (17, .105)], "stabilizer": [(0, .11), (7.2, .09)], "fin": [(5, .11), (12.55, .09)]}
WINGLET = [((23.49, 17.0, 4.20), 1.290, 0), ((23.62, 17.24, 4.26), 1.24, 25), ((23.77, 17.43, 4.42), 1.18, 50), ((23.95, 17.55, 4.68), 1.11, 68),
           ((24.45, 17.70, 5.40), .93, 77), ((25.00, 17.83, 6.30), .72, 79), ((25.23, 17.868, 6.60), .55, 79), ((25.36, 17.875, 6.63), .42, 79)]
# The edge of the dorsal fin in the side view.
DORSAL = [(29.0, 5.40), (29.6, 5.56), (30.4, 5.78), (31.2, 6.05), (31.95, 6.36), (32.5, 6.66), (33.05, 7.10)]


# --- engines -----------------------------------------------------------------

# The fan cowl: [FS, half width, top, bottom]. Boeing's drawing gives the outline and the
# clearances the lowest point. The cowl is flat below.
COWL = t.columns(("width", "top", "bottom"), [
    (13.36, .90, 2.50, .74), (13.40, .955, 2.55, .685), (13.55, 1.04, 2.61, .62), (13.9, 1.14, 2.65, .575), (14.5, 1.215, 2.665, .56),
    (15.2, 1.215, 2.65, .575), (15.9, 1.13, 2.58, .67), (16.55, 1.00, 2.47, .80)])
FAN_FACE, FAN_RADIUS, JOINT = 14.35, .775, 15.55


def cowl_ring(x, y0, inset=0.0, scale=1.0):
    width, top, bottom = (COWL[k](x) for k in ("width", "top", "bottom"))
    middle = 1.64
    points = []
    for i in range(28):
        a = math.tau * i / 28
        c, s = math.cos(a), math.sin(a)
        # Below the middle the corners are full.
        e = 1.0 if s >= 0 else .80
        point = (y0 + (width - inset) * math.copysign(abs(c) ** e, c), middle + ((top if s >= 0 else 2 * middle - bottom) - middle - inset) * math.copysign(abs(s) ** e, s))
        points.append((x, y0 + (point[0] - y0) * scale, middle + (point[1] - middle) * scale))
    return points


def circle_ring(x, y0, z0, r):
    return [(x, y0 + r * math.cos(a), z0 + r * math.sin(a)) for a in (math.tau * i / 28 for i in range(28))]


def nacelle(airframe):
    """What of an engine stays: the front of the cowl, the duct, and the core."""
    _, y, z = airframe["aero"]["jet"][0]["intake"]
    outer = [cowl_ring(x, y) for x in (13.40, 13.55, 13.9, 14.5, 15.2, JOINT)]
    yield paint("tail", g.loft(outer + [cowl_ring(JOINT, y, .05)], cap_start=False, cap_end=True))
    # The lip is bare metal, and goes on into the duct.
    at_x = lambda x, ring: [(x, b, c) for _, b, c in ring]
    lip = [cowl_ring(13.40, y), cowl_ring(13.36, y, .02), at_x(13.37, cowl_ring(13.37, y, .055)), at_x(13.45, cowl_ring(13.45, y, .115))]
    yield paint("metal", g.loft(lip + [at_x(13.47, cowl_ring(13.45, y, .02)), lip[0]], cap_start=False, cap_end=False))
    throat = at_x(13.45, cowl_ring(13.45, y, .114))
    duct = [throat] + [at_x(g.lerp(13.45, FAN_FACE + .35, u), [g.lerp3(a, b, min(1, u * 1.6)) for a, b in zip(throat, circle_ring(0, y, z, FAN_RADIUS))]) for u in (.25, .5, .75, 1)]
    # The duct is a closed body about the air in it: its outside faces the cowl, so it has a second skin.
    wall = duct + [[g.add(p, (0, .03 * (p[1] - y), .03 * (p[2] - z))) for p in ring] for ring in reversed(duct)]
    yield paint("duct", g.loft(wall + [duct[0]], cap_start=False, cap_end=False))
    yield lathe("dark", (FAN_FACE + .34, y, z), AFT, [(0, FAN_RADIUS), (.02, FAN_RADIUS)], 28)
    # The cascades, which the reverser's sleeve covers.
    yield paint("dark", g.loft([cowl_ring(x, y, .09) for x in (JOINT - .1, 15.9, 16.15)]))
    # The core, its nozzle and the plug.
    centre = (0, y, z + .06)
    yield lathe("metal", centre, AFT, [(16.0, .74), (16.5, .735), (17.0, .62), (17.62, .42), (17.62, .39), (17.4, .38), (17.4, 0)], 28)
    yield lathe("exhaust", centre, AFT, [(17.3, .27), (17.6, .25), (17.95, .10), (18.05, 0)], 20)


def pylon(at):
    """Between the engine and the wing. The heights come from the cowl and the section of the wing."""
    y = 4.83
    st = at(y)
    low = lambda x: g.polyline([(14.6, COWL["top"](14.6) - .12), (16.5, 2.1), (17.7, 2.0), (18.6, 2.25), (19.9, t.on_section(st, .62, 1)[2] + .03)], x)

    def high(x):
        lead = st["le"][0]
        if x < lead + .25:
            return g.polyline([(14.6, COWL["top"](14.6) - .02), (15.4, 2.70), (lead + .25, t.on_section(st, .05, 0)[2] + .02)], x)
        part = min(.75, (x - lead) / st["chord"])
        return g.lerp(t.on_section(st, part, 0)[2] + .012, t.inside(st, part)[2], g.smooth_step(.05, .3, part))
    rows = []
    for x, half in ((14.6, .02), (14.9, .09), (15.5, .15), (16.5, .19), (17.2, .20), (18.0, .19), (18.8, .13), (19.6, .05), (19.9, .015)):
        z0, z1 = low(x), high(x)
        rows.append([(x, y - half, z0), (x, y + half, z0), (x, y + half, g.lerp(z0, z1, .8)), (x, y + half * .5, z1), (x, y - half * .5, z1), (x, y - half, g.lerp(z0, z1, .8))])
    yield paint("grey", g.loft(rows))


def reverser(add, airframe, side, sign):
    """The rear of the cowl, which slides aft and shows the cascades."""
    _, y, z = airframe["aero"]["jet"][0]["intake"]
    outer = [cowl_ring(x, y) for x in (JOINT + .006, 15.9, 16.25, 16.55)]
    inner = [cowl_ring(x, y, inset) for x, inset in ((16.54, .03), (16.2, .07), (15.9, .075), (JOINT + .006, .07))]
    add("reverser" + side, turned([paint("tail", g.loft(outer + inner + [outer[0]], cap_start=False, cap_end=False))], sign), (16.0, sign * y, z), AFT, "wing" + side)


# --- the complete aircraft -------------------------------------------------------

def lamps(airframe, body):
    """Where each light is: its kind, place, axis, switch and source."""
    estimated = "estimated; the drawing does not show the lights"
    ahead = [0, 0, -1]
    for side, sign in (("left", -1), ("right", 1)):
        tip = (23.62, sign * 17.0, 4.22)
        yield "position", dict(side=side), tip, ahead, "exterior", estimated
        yield "anticollision", dict(white=True, rate=50.0), tip, ahead, "exterior", estimated + "; 14 CFR 25.1401: 40 to 100 flashes a minute"
        # In the leading edge at the root, three degrees down.
        yield "beam", dict(peak=600000, half=6), (15.10, sign * 2.0, 2.18), [0, -.052336, -.99863], "landing", estimated
    end = airframe["fuselage"]["sections"][-1]
    yield "position", dict(side="aft"), (end[0], 0, (end[1] + end[2]) / 2), ahead, "exterior", estimated
    for x, z in ((14.5, body["top"](14.5)), (17.0, 1.43)):
        yield "anticollision", dict(white=False, rate=45.0), (x, 0, z), ahead, "exterior", estimated + "; 14 CFR 25.1401"


def build(airframe):
    body, gear = t.body_curves(airframe, WIDEST, SHOULDER, 2.15), airframe["gear"]
    glazing = t.Glazing(body, EDGES, PANES)
    wing, tail, fin = (t.planform(t.surface_named(airframe, name), THICKNESS[name]) for name in ("wing", "stabilizer", "fin"))
    # The pivot of the stabiliser is estimated.
    pivot = t.inside(tail(.3), .62)

    def fill(add):
        marks = [0, .05, .12, .2, .35, .5, .75, 1.0, 1.25, 1.4, 1.5, 1.6, 1.7, 1.8, 1.9, 2.0, 2.1, 2.2, 2.3, 2.4, 2.5, 2.65, 2.8, 3, 3.25, 3.5, 4, 5, 6, 7, 8, 26, 27, 28, 29, 30, 31, 32, 33, 34, 35, 36, 36.6, 37, 37.5, 37.8, 38.02]
        add("fuselage", [t.fuselage_skin(body, g.subdivide(marks, 2.0), BELLY), t.belly_fairing(FAIRING, 2.15, [12.2, 12.5, 12.9, 13.9, 15.0, 18.0, 21.0, 22.5, 24.0, 24.8, 25.2]),
                         t.nose_well(body, gear), *t.wheel_wells(gear, FAIRING, 2.15), *t.glass(glazing), *t.lining(glazing, FLOOR, 4.20, 8.5), *t.flight_deck(glazing, FLOOR, PANEL, .51)]
            + [m for pane in windows(body) for sign in (1, -1) for m in turned([pane], sign)])
        # The seam of a door is outside the skin, and the cockpit view shows no skin there.
        add("cabin_top", [*t.cabin_top(glazing, 4.20, PANEL), *doors(body)], parent="fuselage", outside_only=True)
        for sign, side in ((1, "_right"), (-1, "_left")):
            t.wing(add, airframe, sign, wing, spoilers={"ground_spoiler": ("flap_inner", 1), "flight_spoiler": ("flap_outer", 4)},
                   tracks={"flap_inner": (3.55,), "flap_outer": (6.75, 8.75)}, track_size=(.115, .19, .42),
                   more=[t.blended_winglet(WINGLET, .09), *nacelle(airframe), *pylon(wing)])
            reverser(add, airframe, side, sign)
            _, y, z = airframe["aero"]["jet"][0]["intake"]
            t.fan(add, side, sign, (FAN_FACE, y, z), FAN_RADIUS, 24)
        t.stabilizer(add, airframe, tail, "grey", .12, (pivot[0], 0, pivot[2]))
        t.fin(add, airframe, fin, 4.95, DORSAL)
        for side, sign in (("left", -1), ("right", 1)):
            t.main_gear(add, gear, side, sign)
        t.nose_gear(add, body, gear)
    return t.assembled("b738", airframe, lamps(airframe, body), fill)
