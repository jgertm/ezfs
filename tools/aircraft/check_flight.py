"""Check that an aircraft's flight model file agrees with its airframe data.

    check_flight --flight flight.toml --airframe airframe.toml

The flight model is SI in body axes at the centre of gravity; the airframe
file is in the manufacturer's stations and units. Whatever both state must
be the same thing. Exits non-zero and lists what differs.
"""

import argparse
import math
import sys
import tomllib

INCH, POUND, FOOT, HORSEPOWER = 0.0254, 0.45359237, 0.3048, 745.69987


def parse_args(argv):
    parser = argparse.ArgumentParser(prog="check_flight", description=__doc__.split("\n")[0])
    parser.add_argument("--flight", required=True)
    parser.add_argument("--airframe", required=True)
    return parser.parse_args(argv)


def body(airframe, fs, bl, wl):
    """A station-frame point (inches) in body axes FRD at the reference centre of gravity (metres)."""
    cg = airframe["cg"]["reference"]
    return ((cg["fs"] - fs) * INCH, bl * INCH, (cg["wl"] - wl) * INCH)


def expectations(airframe, flight):
    """(what, value in the flight file, value from the airframe, tolerance)."""
    parts, gear, overall = airframe["parts"], airframe["gear"], airframe["overall"]
    mean = lambda travel: math.radians((abs(travel[0]) + abs(travel[1])) / 2)
    contacts = {c["name"]: c for c in flight["contacts"]}
    nose, main = gear["nose_axle"], gear["main_axle"]
    ground = gear["ground_wl"]
    scalars = [
        ("mass", flight["mass"], airframe["cg"]["reference"]["weight"] * POUND, 0.01),
        ("wing_area", flight["wing_area"], overall["wing_area_sqft"] * FOOT**2, 1e-3),
        ("wing_span", flight["wing_span"], overall["span"] * INCH, 1e-3),
        ("chord", flight["chord"], airframe["mac"]["length"] * INCH, 1e-4),
        ("engine.power", flight["engine"]["power"], airframe["propeller"]["power_hp"] * HORSEPOWER, 1.0),
        ("deflection.elevator", flight["deflection"]["elevator"], mean(parts["elevator"]["travel"]), 1e-4),
        ("deflection.aileron", flight["deflection"]["aileron"], mean(parts["aileron_left"]["travel"]), 1e-4),
        # Yaw comes from the rudder angle measured parallel to the waterline.
        ("deflection.rudder", flight["deflection"]["rudder"],
         math.atan(math.tan(math.radians(parts["rudder"]["travel"][1])) * math.cos(math.radians(airframe["rudder"]["hinge_sweep"]))), 2e-3),
        ("nose steer_max", contacts["nose"]["steer_max"], math.radians(parts["nose_gear_steering"]["pedal_travel"][1]), 1e-4),
    ]
    points = [
        ("nose contact", contacts["nose"]["pos"], body(airframe, nose[0], 0.0, ground)),
        ("right main contact", contacts["right main"]["pos"], body(airframe, main[0], main[1], ground)),
        ("left main contact", contacts["left main"]["pos"], body(airframe, main[0], -main[1], ground)),
    ]
    return scalars + [
        ("{} {}".format(what, axis), got[i], want[i], 1e-3)
        for what, got, want in points
        for i, axis in enumerate("xyz")
    ]


def main(argv):
    args = parse_args(argv)
    with open(args.flight, "rb") as f:
        flight = tomllib.load(f)
    with open(args.airframe, "rb") as f:
        airframe = tomllib.load(f)
    failed = 0
    for what, got, want, tolerance in expectations(airframe, flight):
        ok = abs(got - want) <= tolerance
        failed += not ok
        print("{:24s} {:14.5f}   airframe {:14.5f}   {}".format(what, got, want, "ok" if ok else "FAIL"))
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
