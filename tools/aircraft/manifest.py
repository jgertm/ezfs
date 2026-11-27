"""Write the list of aircraft the page offers.

    manifest --out aircraft.json \
        --aircraft c172sp <airframe.toml> <served .glb> <served flight.json> "<served preview PNGs>"

One `--aircraft` per aircraft: an id, its airframe file to read the
name and ICAO type from, and the paths the page fetches its model, its
flight model and its preview picture at (workspace-relative, as the
server serves them). The last is a space-separated list, as Bazel's
`$(rootpaths)` gives the outputs of a preview target; the quarter view
is taken, and an empty string means no picture. The page reads the
output (app/src/assets.rs); the first entry is the default aircraft.

Each entry carries the aircraft's speeds for the pilot, from its
airframe file's `[speeds]` (see assets/aircraft/README.md, "Speeds for
the pilot"), in the order the chooser shows them:

    "speeds": [{"kind": "rotation", "symbol": "Vr", "unit": "KIAS",
                "low": 55, "high": 55, "basis": "published",
                "source": "poh:4-15", "note": "..."}, ...],
    "speeds_unpublished": "why some are missing" or null

`low` and `high` are equal but for a range. A limit that is also a Mach
number has `mach`; a cruise has `altitude_ft`, the pressure altitude it
is for. A speed the airframe file does not give is not in the list.
"""

import argparse
import json
import sys
import tomllib


def parse_args(argv):
    parser = argparse.ArgumentParser(prog="manifest", description=__doc__.split("\n")[0])
    parser.add_argument("--out", required=True)
    parser.add_argument("--aircraft", nargs=5, action="append", required=True,
                        metavar=("ID", "AIRFRAME", "MODEL", "FLIGHT", "PREVIEWS"))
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


def speed(kind, table, where):
    """One of `[speeds]`, as the list has it; raises ValueError if it is not well formed."""
    units = [u for u in UNITS if u in table]
    if len(units) != 1:
        raise ValueError("{}: one of {} is needed, not {}".format(where, UNITS, units))
    value = table[units[0]]
    low, high = (value, value) if isinstance(value, (int, float)) else tuple(value)
    if not 0 < low <= high:
        raise ValueError("{}: {!r} is not a speed or a range of speeds".format(where, value))
    if "source" not in table or table.get("basis") not in ("published", "derived"):
        raise ValueError("{}: a speed is published or derived from what is, with its source".format(where))
    out = {
        "kind": kind,
        "symbol": table.get("symbol", KINDS[kind]),
        "unit": units[0].upper(),
        "low": low,
        "high": high,
        "basis": table["basis"],
        "source": table["source"],
        "note": table.get("note", ""),
    }
    if "mach" in table:
        out["mach"] = table["mach"]
    if kind == "cruise":
        out["altitude_ft"] = table["altitude_ft"]
    return out


def speeds(airframe, where):
    """The `[speeds]` of an airframe file, and why any are missing."""
    tables = airframe.get("speeds", {})
    unknown = [k for k, v in tables.items() if isinstance(v, dict) and k not in KINDS]
    if unknown:
        raise ValueError("{}: speeds {} are not among {}".format(where, unknown, list(KINDS)))
    listed = [speed(kind, tables[kind], "{}: speeds.{}".format(where, kind)) for kind in KINDS if kind in tables]
    missing = [kind for kind in KINDS if kind not in tables]
    if missing and "unpublished" not in tables:
        raise ValueError("{}: speeds {} are missing and `speeds.unpublished` does not say why".format(where, missing))
    return listed, tables.get("unpublished") if missing else None


def entry(id, airframe_path, model, flight, previews):
    with open(airframe_path, "rb") as f:
        airframe = tomllib.load(f)
    quarter = [p for p in previews.split() if p.endswith("_preview_quarter.png")]
    listed, unpublished = speeds(airframe, airframe_path)
    return {
        "id": id,
        "name": airframe["name"],
        "icao_type": airframe["icao_type"],
        "model": model,
        "flight": flight,
        "preview": quarter[0] if quarter else None,
        "speeds": listed,
        "speeds_unpublished": unpublished,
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
