"""Gather the credits the page shows into one file.

    gather --out credits.json --source <module>=<credits.toml> ... --crate <Cargo.toml> ...

A credit record, `credits.toml`, is beside the pins of each module under
`third_party/`. It names what the module downloads, one `[[source]]`
each:

    [[source]]
    name = "OpenStreetMap"                # what it is
    provider = "OpenStreetMap contributors"   # who made it, and who serves it
    licence = "Open Database License 1.0"     # one of check.py's LICENCES
    licence_url = "https://..."           # the licence's text, where it has one
    licence_statement = "OpenStreetMap is open data, licensed under ..."
    licence_source = "https://www.openstreetmap.org/copyright"
    licence_checked = "2026-11-27"        # the day it was read there
    url = "https://www.openstreetmap.org" # where it comes from
    use = "Where landmarks are ..."       # what the simulator uses it for
    changes = "The build ..."             # optional: see below
    attribution = "© OpenStreetMap contributors"   # optional: see below
    attribution_url = "https://www.openstreetmap.org/copyright"

`licence_statement` quotes the source's own terms, or says in its own
words that it states none, as read at `licence_source` (one address or
several, comma-separated) on `licence_checked`. The licence is named
from it, never guessed: a source that states none is "No licence
stated". `changes` says how the build alters what it downloads, which
the CC BY licences require and some publishers ask for; the page shows
it.

`attribution` is for a licence that prescribes the words of the credit
and wants them seen: the page shows them at all times beside the control
that opens the credits, linked to `attribution_url`, which must then be
there. A module nothing of which reaches the page (a browser for the
tests) has no sources and says why instead:

    not_in_page = "Headless Chrome ... draws the gallery."

A record with neither, with both, or with a field missing or unknown is
an error. Each `--crate` is the manifest of a crate linked into the
page; its name, version and licence go into the list of crates.

Each source also gets its licence's short name, `licence_short`, from
`SHORT`, for the Credits menu's column: a licence without one is an
error.

The output, which app/src/credits.rs reads:

    {"sources": [{"module": "openstreetmap", "name": ..., "licence_short": "ODbL 1.0", ...}],
     "not_in_page": [{"module": "chrome", "reason": ...}],
     "crates": [{"name": "glam", "version": "0.34.3", "licence": "MIT OR Apache-2.0"}]}
"""

import argparse
import json
import sys
import tomllib

REQUIRED = {"name", "provider", "licence", "licence_statement", "licence_source", "licence_checked", "url", "use"}
OPTIONAL = {"licence_url", "changes", "attribution", "attribution_url"}

# The short name of each licence in check.py's LICENCES: the SPDX
# identifier's words where it has one (https://spdx.org/licenses/), the
# publisher's own short name otherwise.
SHORT = {
    "Public domain": "Public domain",
    "Public domain (U.S. Government work)": "Public domain",
    "Public domain (CC0 1.0 Universal)": "CC0 1.0",
    "Creative Commons Attribution 4.0 International": "CC BY 4.0",
    "Creative Commons Attribution-ShareAlike 4.0 International": "CC BY-SA 4.0",
    "Open Database License 1.0": "ODbL 1.0",
    "NOAA ENC User Agreement": "NOAA ENC",
    "Community Data License Agreement – Permissive, Version 2.0": "CDLA-Permissive 2.0",
    "No licence stated": "None stated",
}


def parse_args(argv):
    parser = argparse.ArgumentParser(prog="gather", description=__doc__.split("\n")[0], fromfile_prefix_chars="@")
    parser.add_argument("--out", required=True)
    parser.add_argument("--source", action="append", default=[], metavar="MODULE=CREDITS.TOML")
    parser.add_argument("--crate", action="append", default=[], metavar="CARGO.TOML")
    return parser.parse_args(argv)


def load(path):
    with open(path, "rb") as f:
        return tomllib.load(f)


def record(module, path):
    """A module's sources, and why it has none if it has none."""
    data = load(path)
    unknown = set(data) - {"source", "not_in_page"}
    if unknown:
        raise ValueError(f"{path}: unknown {sorted(unknown)}")
    sources, reason = data.get("source", []), data.get("not_in_page")
    if bool(sources) == bool(reason):
        raise ValueError(f"{path}: wants either [[source]] entries or not_in_page with the reason")
    for source in sources:
        missing, unknown = REQUIRED - set(source), set(source) - REQUIRED - OPTIONAL
        if missing or unknown:
            raise ValueError(f"{path}: {source.get('name', 'a source')}: missing {sorted(missing)}, unknown {sorted(unknown)}")
        if any(not isinstance(v, str) or not v.strip() for v in source.values()):
            raise ValueError(f"{path}: {source['name']}: every field is a line of text")
        if ("attribution" in source) != ("attribution_url" in source):
            raise ValueError(f"{path}: {source['name']}: attribution and attribution_url go together")
        if source["licence"] not in SHORT:
            raise ValueError(f"{path}: {source['name']}: no short name for {source['licence']!r} in SHORT")
    return [{"module": module, **source, "licence_short": SHORT[source["licence"]]} for source in sources], reason


def crate(path):
    package = load(path)["package"]
    licence = package.get("license")
    if not licence:
        # A crate may name a file with its terms instead of an expression.
        if "license-file" not in package:
            raise ValueError(f"{path}: no licence")
        licence = f"see {package['license-file']} in the crate"
    return {"name": package["name"], "version": package["version"], "licence": licence}


def gather(sources, crates):
    records = [(module, *record(module, path)) for module, path in sorted(sources)]
    return {
        "sources": [source for _, found, _ in records for source in found],
        "not_in_page": [{"module": module, "reason": reason} for module, _, reason in records if reason],
        "crates": sorted((crate(path) for path in crates), key=lambda c: (c["name"], c["version"])),
    }


def main(argv):
    args = parse_args(argv)
    sources = [tuple(pair.split("=", 1)) for pair in args.source]
    with open(args.out, "w", encoding="utf-8") as f:
        json.dump(gather(sources, args.crate), f, ensure_ascii=False, indent=1)
        f.write("\n")


if __name__ == "__main__":
    main(sys.argv[1:])
