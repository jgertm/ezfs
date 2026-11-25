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


def entry(id, airframe_path, model, flight, previews):
    with open(airframe_path, "rb") as f:
        airframe = tomllib.load(f)
    quarter = [p for p in previews.split() if p.endswith("_preview_quarter.png")]
    return {
        "id": id,
        "name": airframe["name"],
        "icao_type": airframe["icao_type"],
        "model": model,
        "flight": flight,
        "preview": quarter[0] if quarter else None,
    }


def main(argv):
    args = parse_args(argv)
    ids = [a[0] for a in args.aircraft]
    if len(set(ids)) != len(ids):
        print("an aircraft id is listed twice", file=sys.stderr)
        return 1
    with open(args.out, "w") as f:
        json.dump([entry(*a) for a in args.aircraft], f, indent=1)
        f.write("\n")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
