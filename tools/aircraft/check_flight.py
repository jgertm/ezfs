"""Check that an aircraft's flight model file agrees with its airframe data.

    check_flight --flight flight.toml --airframe airframe.toml

The flight model is SI in body axes at the centre of gravity; the airframe
file is in the manufacturer's stations and units. The airframe file lists,
under [[flight_check]], what both state; those must be the same thing.
Exits non-zero and lists what differs.
"""

import argparse
import sys
import tomllib

import airframe as af


def parse_args(argv):
    parser = argparse.ArgumentParser(prog="check_flight", description=__doc__.split("\n")[0])
    parser.add_argument("--flight", required=True)
    parser.add_argument("--airframe", required=True)
    return parser.parse_args(argv)


def body(airframe, station):
    """A station-frame point [FS, BL, WL] in body axes FRD at the reference centre of gravity, metres."""
    cg, metre = airframe["cg"]["reference"], airframe["units"]["length_m"]
    fs, bl, wl = station
    return [(cg["fs"] - fs) * metre, (bl - cg.get("bl", 0.0)) * metre, (cg["wl"] - wl) * metre]


def expected(airframe, check):
    """The value(s) the flight file should hold for one check, as a list."""
    if "station" in check:
        fs, bl, wl = (af.number(airframe, v) for v in check["station"])
        return body(airframe, [fs, -bl if check.get("mirror") else bl, wl])
    scale = af.si_scale(airframe, check)
    if "mean_abs" in check:
        values = af.at(airframe, check["mean_abs"])
        return [sum(abs(v) for v in values) / len(values) * scale]
    less = af.number(airframe, check.get("less", 0.0))
    return [(af.number(airframe, check["equals"]) - less) * scale + check.get("offset", 0.0)]


def main(argv):
    args = parse_args(argv)
    with open(args.flight, "rb") as f:
        flight = tomllib.load(f)
    with open(args.airframe, "rb") as f:
        airframe = tomllib.load(f)
    checks = airframe.get("flight_check", [])
    failed = 0 if checks else 1
    if not checks:
        print("FAIL: the airframe file declares no [[flight_check]]")
    for check in checks:
        try:
            got = af.at(flight, check["field"])
            want = expected(airframe, check)
        except (KeyError, IndexError, StopIteration) as error:
            print("{:28s} FAIL: cannot evaluate: {!r}".format(check["field"], error))
            failed += 1
            continue
        got = got if isinstance(got, list) else [got]
        ok = len(got) == len(want) and all(abs(a - b) <= check["tolerance"] for a, b in zip(got, want))
        failed += not ok
        show = lambda values: " ".join("{:.5f}".format(v) for v in values)
        print("{:28s} {}   airframe {}   {}".format(check["field"], show(got), show(want), "ok" if ok else "FAIL"))
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
