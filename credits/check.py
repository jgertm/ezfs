"""Hold the gathered credits to the modules the build depends on.

    check --module-file MODULE.bazel --credits credits.json

Every module the root MODULE.bazel takes from `third_party/` must have
its credit record gathered: a source cannot be added without one. And
what the page relies on is there: OpenStreetMap's prescribed credit and
link, and the crates of the page.
"""

import argparse
import json
import re
import sys


def parse_args(argv):
    parser = argparse.ArgumentParser(prog="check", description=__doc__.split("\n")[0])
    parser.add_argument("--module-file", required=True)
    parser.add_argument("--credits", required=True)
    return parser.parse_args(argv)


def problems(module_file, credits):
    modules = set(re.findall(r'path\s*=\s*"third_party/([^"/]+)"', module_file))
    credited = {s["module"] for s in credits["sources"]} | {m["module"] for m in credits["not_in_page"]}
    found = []
    if not modules:
        found.append("MODULE.bazel names no module under third_party/: has its form changed?")
    for module in sorted(modules - credited):
        found.append(
            f"third_party/{module} has no credit record: write third_party/{module}/credits.toml, export it, "
            f"and list @{module}//:credits.toml in //credits:credits (README, \"Credits\")"
        )
    for module in sorted(credited - modules):
        found.append(f"{module} is credited but is not a module under third_party/ in MODULE.bazel")
    osm = [s for s in credits["sources"] if s["module"] == "openstreetmap"]
    if not any(
        "OpenStreetMap" in s.get("attribution", "") and s.get("attribution_url") == "https://www.openstreetmap.org/copyright"
        for s in osm
    ):
        found.append("OpenStreetMap's record lacks the credit its licence prescribes, or the link to its copyright page")
    crates = {c["name"] for c in credits["crates"]}
    for name in ["glam", "wgpu", "wasm-bindgen"]:
        if name not in crates:
            found.append(f"the crate {name} is linked into the page and is not in the list of crates")
    return found


def main(argv):
    args = parse_args(argv)
    with open(args.module_file, encoding="utf-8") as f:
        module_file = f.read()
    with open(args.credits, encoding="utf-8") as f:
        credits = json.load(f)
    found = problems(module_file, credits)
    for problem in found:
        print(problem, file=sys.stderr)
    sys.exit(1 if found else 0)


if __name__ == "__main__":
    main(sys.argv[1:])
