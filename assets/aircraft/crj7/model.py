"""CRJ-700 in metres aft, right and up from the tip of the nose and the ground at the main wheels.

The outlines are in airframe.toml, from Bombardier's drawing for airport planning.
This file holds the shape between them: cross-sections, windows, engines and gear.
"""

import math

from ezfs_blender import geometry as g
from ezfs_blender import transport as t
from ezfs_blender.transport import AFT, FORWARD, UP, lathe, paint, rod, turned

# --- fuselage --------------------------------------------------------------

# The height of the greatest width.
WIDEST = g.smooth_curve([(0, 2.17), (.5, 2.20), (1.5, 2.36), (2.5, 2.60), (4, 2.80), (6, 2.85), (22, 2.85), (25, 2.96), (29.73, 3.16)])
# Where the paint of the belly ends.
BELLY = 1.98
# The middles of the windows, from the drawing. The exit over the wing has one of them.
WINDOWS = (5.84, 6.60, 7.31, 8.13, 8.95, 9.77, 10.60, 11.42, 12.24, 13.06, 13.88, 14.68, 15.38, 16.21, 16.97, 17.73, 18.54, 19.36, 20.18, 21.00)


def doors(body):
    exits = [((15.95, 16.48, 2.61, 3.62), (1, -1)), ((4.24, 5.15, 2.13, 3.87), (-1,)), ((4.40, 5.00, 2.13, 3.50), (1,))]
    holds = [((10.0, 11.05, 1.60, 2.03), (-1,)), ((21.79, 22.88, 2.10, 2.92), (-1,))]
    for place, signs in exits + holds:
        for sign in signs:
            yield from turned([t.door_seam(body, *place)], sign)


# The fairing between the wing and the fuselage: station, half width, bottom and top.
# The drawing gives the bottom. The width is an estimate.
FAIRING = [
    (11.8, .45, 1.45, 1.95), (12.5, 1.00, 1.30, 2.05), (13.4, 1.32, 1.20, 2.15), (15.0, 1.56, 1.16, 2.38), (18.0, 1.56, 1.08, 2.38),
    (19.2, 1.38, 1.08, 2.15), (20.2, 1.12, 1.20, 2.05), (21.0, .80, 1.35, 1.95), (21.7, .40, 1.45, 1.85)]

# The edges of the windows of the flight deck, and the panes between them: ezfs_blender.transport.Glazing.
# From the drawings of the aircraft and of the view from the flight deck (apm 00-04-02). Seen from the eye,
# the post beside the windshield leans outward, from 41 degrees at the sill to 60 at the top.
# cockpit_view_test.py checks the angles of the view.
EDGES = [(0.0, 0.0, 3.15, 3.66), (2.22, 2.62, 3.15, 3.638), (3.416, 3.407, 3.28, 3.58), (3.9, 3.9, 3.28, 3.58)]
PANES = [(.035, .97), (1.03, 1.95)]
FLOOR, PANEL = 2.27, 1.995

# --- lifting surfaces --------------------------------------------------------

# Thickness over chord along the span: estimates.
THICKNESS = {"wing": [(0, .135), (4.6, .115), (11, .10)], "stabilizer": [(0, .10), (4.27, .09)], "fin": [(3.4, .11), (6.55, .10)]}
WINGLET = [((18.95, 11.00, 1.96), 1.375, 0), ((19.08, 11.16, 1.99), 1.29, 25), ((19.24, 11.28, 2.08), 1.20, 50), ((19.45, 11.36, 2.25), 1.08, 65),
           ((19.90, 11.50, 2.72), .80, 72), ((20.30, 11.605, 3.15), .54, 72)]
# The edge of the dorsal fin in the side view.
DORSAL = [(24.0, 4.13), (24.7, 4.24), (25.4, 4.42), (26.1, 4.60), (26.7, 4.80)]

# The fairing where the stabiliser lies on the fin, from the drawing: its top, its bottom and half its width.
BULLET_TOP = g.smooth_curve([(28.03, 6.06), (28.36, 6.54), (28.62, 6.85), (28.99, 7.05), (29.64, 7.08), (30.71, 6.97), (31.98, 6.61)])
BULLET_BOTTOM = g.smooth_curve([(28.03, 6.03), (28.49, 5.955), (28.88, 5.86), (29.88, 5.94), (31.04, 6.205), (31.98, 6.476)])
BULLET_WIDTH = g.smooth_curve([(28.03, .012), (28.36, .10), (28.99, .145), (30.2, .145), (31.98, .05)])


def bullet():
    def ring(x):
        low, high, wide = BULLET_BOTTOM(x), BULLET_TOP(x), BULLET_WIDTH(x)
        corner = lambda v: math.copysign(abs(v) ** .7, v)
        turns = [math.tau * i / 20 for i in range(20)]
        return [(x, wide * corner(math.cos(a)), (low + high) / 2 + (high - low) / 2 * corner(math.sin(a))) for a in turns]
    return paint("tail", g.loft([ring(x) for x in (28.03, 28.12, 28.24, 28.36, 28.49, 28.62, 28.8, 28.99, 29.3, 29.64, 30.2, 30.71, 31.3, 31.98)]))

# --- engines -----------------------------------------------------------------

# The radius of the cowl along the station, from the drawing of the engine.
COWL = [(21.83, .625), (21.87, .665), (22.0, .712), (22.3, .755), (22.8, .775), (23.3, .770), (23.7, .742), (24.05, .695)]
# The fan has a diameter of 1.17 m. Its place in the duct is an estimate.
FAN_FACE, FAN_RADIUS, JOINT = 22.55, .585, 23.15
SEGMENTS = 28


def cowl(x):
    return g.polyline(COWL, x)


def tubular(color, centre, profile):
    """A closed ring from its outline of stations and radii."""
    circle = lambda x, r: [(x, centre[1] + r * math.cos(a), centre[2] + r * math.sin(a)) for a in (math.tau * i / SEGMENTS for i in range(SEGMENTS))]
    return paint(color, g.loft([circle(x, r) for x, r in [*profile, profile[0]]], cap_start=False, cap_end=False))


def nacelle(airframe):
    """What of an engine stays: the front of the cowl, the duct, the core and the pylon."""
    centre = airframe["aero"]["jet"][0]["intake"]
    _, y, z = centre
    ahead = [(x, r) for x, r in COWL if 21.87 < x < JOINT]
    yield tubular("white", centre, [(21.87, .665), *ahead, (JOINT, cowl(JOINT)), (JOINT, .66), (21.95, .62)])
    # The lip is bare metal.
    yield tubular("metal", centre, [(21.872, .664), (21.84, .645), (21.83, .625), (21.85, .598), (21.95, .575), (21.96, .62)])
    yield tubular("duct", centre, [(21.94, .575), (22.2, .572), (FAN_FACE, FAN_RADIUS + .008), (FAN_FACE + .35, FAN_RADIUS + .008), (FAN_FACE + .35, .655), (21.96, .62)])
    axis = (0, y, z)
    yield lathe("dark", (FAN_FACE + .34, y, z), AFT, [(0, FAN_RADIUS), (.02, FAN_RADIUS)], SEGMENTS)
    # The cascades, which the reverser's sleeve covers.
    yield lathe("dark", axis, AFT, [(JOINT - .1, .66), (23.75, .66)], SEGMENTS)
    # The core, its nozzle and the plug.
    yield lathe("metal", axis, AFT, [(23.6, .50), (24.05, .485), (24.6, .39), (25.10, .285), (25.10, .262), (24.9, .27), (24.9, 0)], SEGMENTS)
    yield lathe("exhaust", axis, AFT, [(24.8, .19), (25.1, .17), (25.55, .06), (25.72, 0)], 20)
    # The pylon goes into the fuselage and, behind the fan, to the core.
    section = g.naca4(0, .4, .105)
    stations = [dict(le=(x, bl, z), chord=chord, chord_dir=AFT, up=UP, section=section, x0=0, x1=1)
                for bl, x, chord in ((.45, 22.25, 3.55), (y - .74, 22.35, 3.05), (y - .47, 23.25, 1.85))]
    yield paint("white", g.surface(stations, chordwise=10))


def reverser(add, airframe, side, sign):
    """The rear of the cowl, which slides aft and shows the cascades."""
    centre = airframe["aero"]["jet"][0]["intake"]
    rear = [(x, r) for x, r in COWL if x > JOINT + .05]
    profile = [(JOINT + .006, cowl(JOINT)), *rear, (24.04, .675), (23.7, .69), (JOINT + .006, .69)]
    add("reverser" + side, turned([tubular("white", centre, profile)], sign), (23.6, sign * centre[1], centre[2]), AFT, "wing" + side)


# --- the complete aircraft -------------------------------------------------------

def lamps(airframe, body):
    """Where each light is: its kind, place, axis, switch and source."""
    estimated = "estimated; the drawing does not show the lights"
    ahead = [0, 0, -1]
    for side, sign in (("left", -1), ("right", 1)):
        tip = (19.10, sign * 11.0, 1.97)
        yield "position", dict(side=side), tip, ahead, "exterior", estimated
        yield "anticollision", dict(white=True, rate=50.0), tip, ahead, "exterior", estimated + "; 14 CFR 25.1401: 40 to 100 flashes a minute"
        # In the leading edge at the root, three degrees down.
        yield "beam", dict(peak=500000, half=6), (13.42, sign * 1.55, 1.74), [0, -.052336, -.99863], "landing", estimated
    yield "position", dict(side="aft"), (31.98, 0, 6.54), ahead, "exterior", estimated
    for x, z in ((13.0, body["top"](13.0)), (16.0, 1.11)):
        yield "anticollision", dict(white=False, rate=45.0), (x, 0, z), ahead, "exterior", estimated + "; 14 CFR 25.1401"


def build(airframe):
    body, gear = t.body_curves(airframe, WIDEST), airframe["gear"]
    glazing = t.Glazing(body, EDGES, PANES)
    wing, tail, fin = (t.planform(t.surface_named(airframe, name), THICKNESS[name]) for name in ("wing", "stabilizer", "fin"))
    # The pivot of the stabiliser is estimated.
    pivot = t.inside(tail(.3), .60)

    def fill(add):
        marks = [0, .05, .12, .21, .35, .51, .75, 1.02, 1.25, 1.4, 1.53, 1.65, 1.78, 1.9, 2.04, 2.17, 2.3, 2.42, 2.55, 2.68, 2.8, 2.93, 3.06, 3.3, 3.56, 4.07, 5.07,
                 6, 7, 21, 22.07, 23.07, 24.07, 25.07, 26.07, 27.07, 28.06, 29.06, 29.56, 29.73]
        add("fuselage", [t.fuselage_skin(body, g.subdivide(marks, 2.0), BELLY), t.belly_fairing(FAIRING, 1.75, [row[0] for row in FAIRING]),
                         t.nose_well(body, gear), *t.wheel_wells(gear, FAIRING, 1.75), *t.glass(glazing), *t.lining(glazing, FLOOR, 3.86, 7.0), *t.flight_deck(glazing, FLOOR, PANEL, .48)]
            + [m for x in WINDOWS for sign in (1, -1) for m in turned([t.cabin_window(body, x, 3.27, (.128, .168))], sign)])
        # The seam of a door is outside the skin, and the cockpit view shows no skin there.
        add("cabin_top", [*t.cabin_top(glazing, 3.86, PANEL), *doors(body)], parent="fuselage", outside_only=True)
        for sign, side in ((1, "_right"), (-1, "_left")):
            t.wing(add, airframe, sign, wing, spoilers={"ground_spoiler": ("flap_inner", 2), "flight_spoiler": ("flap_outer", 2)},
                   tracks={"flap_inner": (4.14,), "flap_outer": (5.3, 6.6, 7.6)}, track_size=(.085, .14, .28),
                   more=[t.blended_winglet(WINGLET, .08), *nacelle(airframe)])
            reverser(add, airframe, side, sign)
            _, y, z = airframe["aero"]["jet"][0]["intake"]
            t.fan(add, side, sign, (FAN_FACE, y, z), FAN_RADIUS, 28)
        t.stabilizer(add, airframe, tail, "white", .10, (pivot[0], 0, pivot[2]))
        t.fin(add, airframe, fin, 3.62, DORSAL, [bullet()])
        for side, sign in (("left", -1), ("right", 1)):
            t.main_gear(add, gear, side, sign)
        t.nose_gear(add, body, gear)
    return t.assembled("crj7", airframe, lamps(airframe, body), fill, math.radians(airframe["checks"]["ground"]["pitch"]))
