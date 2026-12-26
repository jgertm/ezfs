"""Write the list of aircraft the page offers.

    manifest --out aircraft.json \
        --aircraft c172sp <airframe.toml> <served .glb> <served flight.json> <served picture> <model speeds>

One `--aircraft` per aircraft: an id, its airframe file to read the
name and ICAO type from, and the paths the page fetches its model, its
flight model and the picture the chooser shows at (workspace-relative,
as the server serves them): the aircraft's `_thumbnail`
(assets/aircraft/aircraft.bzl); an empty string means no picture. Last,
the speeds its flight model gives (`flight_speeds.json`, written by
tools/aircraft/model_speeds.rs). The page reads the output
(app/src/assets.rs); the first entry is the default aircraft.

Each entry carries the aircraft's speeds for the pilot, from its
airframe file's `[speeds]` (see assets/aircraft/README.md, "Speeds for
the pilot"), in the order the chooser shows them:

    "speeds": [{"kind": "rotation", "symbol": "Vr", "unit": "KIAS",
                "low": 55, "high": 55, "provenance": "published",
                "source": "poh:4-15", "note": "...", "flap": 0.0}, ...]

`low` and `high` are equal but for a range. `provenance` is where the
speed comes from, and `source` names it:

    published   the maker's book or the type certificate: the document
    reported    a pilot report: the publication
    rule        worked out from published figures by a rule: the rule
                and the figures (an airframe file's basis `derived`)
    model       the flight model, by the build: model_speeds.rs

A limit that is also a Mach number has `mach`; a cruise has
`altitude_ft`, the pressure altitude it is for; a speed flown with flap
has `flap`, the lever, 0 to 1. A speed may have `compare`: a figure from
another source (`unit`, `value`, `source`, `tolerance`, a fraction) that
assets/aircraft/speeds_test.rs holds it to, as a modelled Vy to a pilot
report's climb speed.

`icao_types_like` lists the type designators (ICAO Doc 8643) of other
variants of the same aircraft: a recorded flight of one flies this
aircraft. An airframe file without the list gives an empty one.

`panel` is the airframe file's `[panel]`, the cockpit panel that the
overlay draws (assets/aircraft/README.md, "Cockpit panel"), or null.
`home` is the airport it starts at, the airframe file's `home_airport`, or null
for the simulator's own.
`armaments` is what it can be armed with, its usual armament first: the
`id` and `name` of each `[[armament]]`, and whether it has guns. Air
Combat is played with an aircraft that has some with guns.
"""

import argparse
import json
import re
import sys
import tomllib


def parse_args(argv):
    parser = argparse.ArgumentParser(prog="manifest", description=__doc__.split("\n")[0])
    parser.add_argument("--out", required=True)
    parser.add_argument("--aircraft", nargs=6, action="append", required=True,
                        metavar=("ID", "AIRFRAME", "MODEL", "FLIGHT", "PICTURE", "MODEL_SPEEDS"))
    return parser.parse_args(argv)


# What the pilot is told, in this order, and the usual symbol for each
# where there is one; an airframe file's `symbol` overrides it.
KINDS = {
    "rotation": "Vr",
    "best_climb": "Vy",
    "approach": None,
    "cruise": None,
    "never_exceed": "Vne",
}
UNITS = ("kias", "kcas", "keas", "ktas")


# An airframe file's basis for a speed, and its provenance in the list.
PROVENANCE = {"published": "published", "reported": "reported", "derived": "rule", "model": "model"}
MODEL_SOURCE = "the flight model: tools/aircraft/model_speeds.rs"


def speed(kind, table, modelled, where):
    """One of `[speeds]`, as the list has it; raises ValueError if it is not well formed."""
    basis = table.get("basis")
    if basis not in PROVENANCE:
        raise ValueError("{}: basis {!r} is not one of {}".format(where, basis, list(PROVENANCE)))
    units = [u for u in UNITS if u in table]
    if basis == "model":
        if units or kind not in modelled:
            raise ValueError("{}: the flight model gives {}, and a modelled speed has no number of its own".format(where, sorted(modelled)))
        units, value, source = ["keas"], round(modelled[kind]), MODEL_SOURCE
    else:
        if len(units) != 1:
            raise ValueError("{}: one of {} is needed, not {}".format(where, UNITS, units))
        if "source" not in table:
            raise ValueError("{}: a {} speed names its source".format(where, basis))
        value, source = table[units[0]], table["source"]
    low, high = (value, value) if isinstance(value, (int, float)) else tuple(value)
    if not 0 < low <= high:
        raise ValueError("{}: {!r} is not a speed or a range of speeds".format(where, value))
    out = {
        "kind": kind,
        "symbol": table.get("symbol", KINDS[kind]),
        "unit": units[0].upper(),
        "low": low,
        "high": high,
        "provenance": PROVENANCE[basis],
        "source": source,
        "note": table.get("note", ""),
    }
    for key in ("mach", "flap"):
        if key in table:
            out[key] = table[key]
    if "compare" in table:
        # A figure of another source the speed is held to by the tests.
        compare = table["compare"]
        unit = [u for u in UNITS if u in compare]
        if len(unit) != 1 or "source" not in compare or "tolerance" not in compare:
            raise ValueError("{}.compare: a speed, its source and a tolerance".format(where))
        out["compare"] = {"unit": unit[0].upper(), "value": compare[unit[0]], "source": compare["source"],
                          "tolerance": compare["tolerance"], "note": compare.get("note", "")}
    if kind == "cruise":
        out["altitude_ft"] = table["altitude_ft"]
    return out


def speeds(airframe, modelled, where):
    """The `[speeds]` of an airframe file, five or a helicopter's four, with the flight model's where it says so."""
    tables = airframe.get("speeds", {})
    # A helicopter has no wing to rotate for the take-off.
    kinds = [k for k in KINDS if k != "rotation" or "helicopter" not in airframe.get("aero", {})]
    unknown = [k for k in tables if k not in kinds]
    missing = [k for k in kinds if k not in tables]
    if unknown or missing:
        raise ValueError("{}: speeds {} are needed, each published, reported, worked out by rule or from the model; {} are missing, {} unknown".format(
            where, kinds, missing, unknown))
    return [speed(kind, tables[kind], modelled, "{}: speeds.{}".format(where, kind)) for kind in kinds]


def designators(value, where):
    """An airframe file's `icao_types_like`; raises ValueError if one is not a type designator."""
    if not isinstance(value, list) or not all(isinstance(d, str) and re.fullmatch("[A-Z][A-Z0-9]{1,3}", d) for d in value):
        raise ValueError("{}: icao_types_like: type designators of ICAO Doc 8643, not {!r}".format(where, value))
    return value


def numbers(value, count, where):
    """`count` numbers as they are; raises ValueError otherwise."""
    if not isinstance(value, list) or len(value) != count or not all(isinstance(v, (int, float)) for v in value):
        raise ValueError("{}: {} numbers are needed, not {!r}".format(where, count, value))
    return value


# The kinds of panel that carry airspeed marks, and the last speed of their scale, kt; a tape has none.
AIRSPEED_SCALES = {"six_pack": 200, "light_glass": None}


def airspeed_marks(table, most, where):
    """The marks of an airspeed scale that ends at `most`, whole knots as `instruments::AirspeedMarks` reads them; raises ValueError if they are out of order."""
    white, green, red = (table.get(k) for k in ("white", "green", "red"))
    speeds = numbers(white, 2, where + ".white") + numbers(green, 2, where + ".green") + [red]
    if not all(isinstance(v, int) for v in speeds) or not white[0] < green[0] < white[1] < green[1] < red:
        raise ValueError("{}: a white and a green arc and a red line in whole knots, in order, not {!r}".format(where, table))
    if most is not None and red > most:
        raise ValueError("{}: the dial ends at {} kt, not {!r}".format(where, most, table))
    return {"white": white, "green": green, "red": red}


# The records of the kinds without an attitude indicator, and how many numbers each field has.
MARKS = {
    "helicopter": {"airspeed": 2, "avoid": 2, "turns": 2, "limits": 2, "manifold": 2, "tanks": 2},
    "metric_fighter": {"airspeed": 2, "boost": 2, "rpm": 2, "gear": None, "clock": 2, "tank": 3},
}


def panel(table, where):
    """An airframe file's `[panel]` as `instruments::Panel` reads it (app/src/instruments.rs); raises ValueError if it is not well formed."""
    level = table.get("kind") not in MARKS
    missing = [k for k in ("kind", "size", "centre", "scale") + (("attitude",) if level else ()) if k not in table]
    if missing:
        raise ValueError("{}: {} are missing".format(where, missing))
    kind, size, face = table["kind"], table["size"], table.get("attitude")
    if not isinstance(kind, str) or not kind.replace("_", "").isalnum():
        raise ValueError("{}.kind: {!r} is not a panel kind".format(where, kind))
    if not isinstance(size, list) or len(size) != 2 or not all(isinstance(v, int) and v > 0 for v in size):
        raise ValueError("{}.size: a width and a height in panel pixels, not {!r}".format(where, size))
    if not isinstance(table["scale"], float) or table["scale"] <= 0:
        raise ValueError("{}.scale: metres for each panel pixel, not {!r}".format(where, table["scale"]))
    if not level and face is not None:
        raise ValueError("{}: the kind {!r} has no attitude indicator".format(where, kind))
    if level and (not isinstance(face.get("radius"), (int, float)) or face["radius"] <= 0):
        raise ValueError("{}.attitude.radius: panel pixels, not {!r}".format(where, face.get("radius")))
    marks = table.get("transport")
    if (kind == "transport") != (marks is not None):
        raise ValueError("{}: the kind 'transport', and no other, needs the record 'transport'".format(where))
    if marks is not None:
        fields = ("airspeed", "mach", "fan", "fan_limit")
        numbers([marks.get(k) for k in fields], len(fields), where + ".transport")
        marks = {**{k: marks[k] for k in fields}, "tanks": numbers(marks.get("tanks"), 3, where + ".transport.tanks")}
    dials = {}
    for record, fields in MARKS.items():
        given = table.get(record)
        if (kind == record) != (given is not None):
            raise ValueError("{}: the kind {!r}, and no other, needs the record of that name".format(where, record))
        dials[record] = None if given is None else {
            k: numbers([given.get(k)], 1, "{}.{}.{}".format(where, record, k))[0] if count is None else numbers(given.get(k), count, "{}.{}.{}".format(where, record, k))
            for k, count in fields.items()}
    arcs = table.get("airspeed")
    if (arcs is not None) != (kind in AIRSPEED_SCALES):
        raise ValueError("{}.airspeed: the kinds {} need it, and no other".format(where, list(AIRSPEED_SCALES)))
    return {
        "kind": kind,
        "size": size,
        "centre": numbers(table["centre"], 3, where + ".centre"),
        "scale": table["scale"],
        "face": None if face is None else {
            "eye": numbers(face.get("eye"), 3, where + ".attitude.eye"),
            "centre": numbers(face.get("centre"), 2, where + ".attitude.centre"),
            "radius": face["radius"],
        },
        **dials,
        "transport": marks,
        "airspeed": airspeed_marks(arcs, AIRSPEED_SCALES[kind], where + ".airspeed") if arcs else None,
    }


def home(airframe, where):
    """The airport the aircraft starts at, or None; raises ValueError if it is no location indicator."""
    code = airframe.get("home_airport")
    if code is not None and not (isinstance(code, str) and len(code) == 4 and code.isascii() and code.isalpha() and code.isupper()):
        raise ValueError("{}: home_airport {!r} is not four capital letters".format(where, code))
    return code


def entry(id, airframe_path, model, flight, picture, model_speeds):
    with open(airframe_path, "rb") as f:
        airframe = tomllib.load(f)
    modelled = {}
    if model_speeds:
        with open(model_speeds) as f:
            modelled = json.load(f)
    return {
        "id": id,
        "name": airframe["name"],
        "icao_type": airframe["icao_type"],
        "icao_types_like": designators(airframe.get("icao_types_like", []), airframe_path),
        "model": model,
        "flight": flight,
        "preview": picture or None,
        "home": home(airframe, airframe_path),
        "speeds": speeds(airframe, modelled, airframe_path),
        "panel": panel(airframe["panel"], airframe_path + ": panel") if "panel" in airframe else None,
        "armaments": [{"id": a["id"], "name": a["name"], "guns": "muzzles" in a} for a in airframe.get("armament", [])],
    }


def main(argv):
    args = parse_args(argv)
    ids = [a[0] for a in args.aircraft]
    if len(set(ids)) != len(ids):
        print("an aircraft id is listed twice", file=sys.stderr)
        return 1
    try:
        entries = [entry(*a) for a in args.aircraft]
    except ValueError as e:
        print(e, file=sys.stderr)
        return 1
    with open(args.out, "w") as f:
        json.dump(entries, f, indent=1)
        f.write("\n")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
