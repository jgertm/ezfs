"""Hold the gathered credits to the modules the build depends on.

    check --module-file MODULE.bazel --credits credits.json

Every module the root MODULE.bazel takes from `third_party/` must have
its credit record gathered: a source cannot be added without one. Every
source names its licence from `LICENCES`, never a placeholder, with the
source's own words for it, where and when they were read, and what the
licence asks of the page. And what the page relies on is there:
OpenStreetMap's prescribed credit and link, and the crates of the page.
"""

import argparse
import datetime
import json
import re
import sys

# The licences a source may be under, each with the address of its text
# (None: it has none) and whether it requires that changes be indicated,
# in `changes`. A source under another licence adds it here, with what
# that licence asks. "No licence stated" is for a source whose own words
# state none; its `licence_statement` says so, and the README's
# "Credits" lists it as an open question.
LICENCES = {
    "Public domain": (None, False),
    "Public domain (U.S. Government work)": (None, False),
    "Public domain (CC0 1.0 Universal)": ("https://creativecommons.org/publicdomain/zero/1.0/", False),
    # CC BY 4.0 and CC BY-SA 4.0, section 3(a)(1)(B): "indicate if You
    # modified the Licensed Material".
    "Creative Commons Attribution 4.0 International": ("https://creativecommons.org/licenses/by/4.0/", True),
    "Creative Commons Attribution-ShareAlike 4.0 International": ("https://creativecommons.org/licenses/by-sa/4.0/", True),
    "Open Database License 1.0": ("https://opendatacommons.org/licenses/odbl/1-0/", False),
    # CDLA-Permissive-2.0, section 3.1: who shares the data makes the
    # agreement's text, or a link to it, available; changes need not be
    # indicated.
    # NOAA's chart-specific agreement accompanies the published S-57 cell.
    "NOAA ENC User Agreement": ("https://www.charts.noaa.gov/ENCs/US4CA1AK.zip", True),
    "Community Data License Agreement – Permissive, Version 2.0": ("https://cdla.dev/permissive-2-0/", False),
    "No licence stated": (None, False),
}


def parse_args(argv):
    parser = argparse.ArgumentParser(prog="check", description=__doc__.split("\n")[0])
    parser.add_argument("--module-file", required=True)
    parser.add_argument("--credits", required=True)
    return parser.parse_args(argv)


def licence_problems(source):
    """What is wrong with how a source states its licence."""
    name, licence = source.get("name", "a source"), source.get("licence")
    found = []
    if licence not in LICENCES:
        return [
            f"{name}: licence {licence!r} is not one of {sorted(LICENCES)}: read the source's terms and name "
            f"its licence, or add it to LICENCES in credits/check.py with what it asks (README, \"Credits\")"
        ]
    address, wants_changes = LICENCES[licence]
    if source.get("licence_url") != address:
        found.append(f"{name}: {licence} wants licence_url {address!r}, not {source.get('licence_url')!r}")
    if wants_changes and not source.get("changes"):
        found.append(f"{name}: {licence} requires that changes be indicated: say in `changes` what the build does to it")
    if licence == "Open Database License 1.0" and not (source.get("attribution") and source.get("attribution_url")):
        found.append(f"{name}: the Open Database License wants its credit seen: `attribution` and `attribution_url`")
    statement = source.get("licence_statement", "")
    if '"' not in statement:
        found.append(f"{name}: licence_statement quotes no words of the source")
    addresses = [a.strip() for a in source.get("licence_source", "").split(",")]
    if not all(a.startswith("https://") for a in addresses):
        found.append(f"{name}: licence_source wants the https addresses the licence was read at")
    try:
        datetime.date.fromisoformat(source.get("licence_checked", ""))
    except ValueError:
        found.append(f"{name}: licence_checked wants the day it was read, YYYY-MM-DD")
    if not source.get("url", "").startswith("https://"):
        found.append(f"{name}: url wants the https address it comes from")
    return found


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
    for source in credits["sources"]:
        found.extend(licence_problems(source))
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
