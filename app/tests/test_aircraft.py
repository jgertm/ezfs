"""Make the test aircraft of //app:settles_test and //app:headless_aircraft_test from another's files.

    test_aircraft --name "Test Skyhawk" --icao-type TEST \
        --airframe airframe.toml --flight flight.toml --model x.glb --out <dir>

Writes <dir>/airframe.toml and <dir>/flight.toml with the top-level
`name` (and the airframe's `icao_type`) replaced, and copies the model to
<dir>/test.glb. Everything else is the same aircraft.
"""

import argparse
import re
import shutil
import sys


def parse_args(argv):
    parser = argparse.ArgumentParser(prog="test_aircraft", description=__doc__.split("\n")[0])
    for flag in ("--name", "--icao-type", "--airframe", "--flight", "--model", "--out"):
        parser.add_argument(flag, required=True)
    return parser.parse_args(argv)


def renamed(text, key, value):
    out, count = re.subn(r"^{} = .*$".format(key), '{} = "{}"'.format(key, value), text, count=1, flags=re.M)
    if count != 1:
        raise SystemExit("no top-level {} to replace".format(key))
    return out


def main(argv):
    args = parse_args(argv)
    with open(args.airframe) as f:
        airframe = renamed(renamed(f.read(), "name", args.name), "icao_type", args.icao_type)
    with open(args.flight) as f:
        flight = renamed(f.read(), "name", args.name)
    with open(args.out + "/airframe.toml", "w") as f:
        f.write(airframe)
    with open(args.out + "/flight.toml", "w") as f:
        f.write(flight)
    shutil.copyfile(args.model, args.out + "/test.glb")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
