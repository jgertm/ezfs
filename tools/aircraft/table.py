"""Write the aircraft the build offers as Rust data.

    table --out fleet.rs --aircraft c172sp <airframe.toml> --aircraft pc21 <airframe.toml>

One `--aircraft` per aircraft: an id and its airframe file. The output
is the `fleet` module of assets/aircraft/table.rs, which states the
types. Each entry has the aircraft's name and its `[panel]`, the cockpit
panel the overlay draws (assets/aircraft/README.md, "Cockpit panel").
An airframe file without `[panel]` gives an aircraft without a panel.
"""

import argparse
import sys
import tomllib


def parse_args(argv):
    parser = argparse.ArgumentParser(prog="table", description=__doc__.split("\n")[0])
    parser.add_argument("--out", required=True)
    parser.add_argument("--aircraft", nargs=2, action="append", required=True, metavar=("ID", "AIRFRAME"))
    return parser.parse_args(argv)


def numbers(value, count, where):
    """`count` numbers as a Rust array of f32; raises ValueError otherwise."""
    if not isinstance(value, list) or len(value) != count or not all(isinstance(v, (int, float)) for v in value):
        raise ValueError("{}: {} numbers are needed, not {!r}".format(where, count, value))
    return "[{}]".format(", ".join(repr(float(v)) for v in value))


def panel(table, where):
    """An airframe file's `[panel]` as a Rust `Panel`; raises ValueError if it is not well formed."""
    missing = [k for k in ("kind", "size", "centre", "scale", "attitude") if k not in table]
    if missing:
        raise ValueError("{}: {} are missing".format(where, missing))
    kind, size, face = table["kind"], table["size"], table["attitude"]
    if not isinstance(kind, str) or not kind.replace("_", "").isalnum():
        raise ValueError("{}.kind: {!r} is not a panel kind".format(where, kind))
    if not isinstance(size, list) or len(size) != 2 or not all(isinstance(v, int) and v > 0 for v in size):
        raise ValueError("{}.size: a width and a height in panel pixels, not {!r}".format(where, size))
    if not isinstance(table["scale"], float) or table["scale"] <= 0:
        raise ValueError("{}.scale: metres for each panel pixel, not {!r}".format(where, table["scale"]))
    if not isinstance(face.get("radius"), (int, float)) or face["radius"] <= 0:
        raise ValueError("{}.attitude.radius: panel pixels, not {!r}".format(where, face.get("radius")))
    return "Panel {{ kind: PanelKind::{}, size: ({}, {}), centre: {}, scale: {!r}, face: Face {{ eye: {}, centre: {}, radius: {!r} }} }}".format(
        # The Rust compiler refuses a kind that table.rs does not state.
        "".join(word.capitalize() for word in kind.split("_")),
        size[0],
        size[1],
        numbers(table["centre"], 3, where + ".centre"),
        table["scale"],
        numbers(face.get("eye"), 3, where + ".attitude.eye"),
        numbers(face.get("centre"), 2, where + ".attitude.centre"),
        float(face["radius"]),
    )


def entry(id, airframe_path):
    with open(airframe_path, "rb") as f:
        airframe = tomllib.load(f)
    drawn = "Some({})".format(panel(airframe["panel"], airframe_path + ": panel")) if "panel" in airframe else "None"
    return "    Aircraft {{ id: {}, name: {}, panel: {} }},\n".format(rust_string(id), rust_string(airframe["name"]), drawn)


def rust_string(text):
    return '"{}"'.format(text.replace("\\", "\\\\").replace('"', '\\"'))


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
        f.write("// Written by tools/aircraft/table.py from each aircraft's airframe file.\n")
        f.write("use super::{Aircraft, Face, Panel, PanelKind};\n\n")
        f.write("pub const AIRCRAFT: &[Aircraft] = &[\n{}];\n".format("".join(entries)))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
