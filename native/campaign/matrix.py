#!/usr/bin/env python3
"""Select live Deck runs from the gallery, retaining the campaign result format."""
import argparse
import json
from pathlib import Path
from urllib.parse import parse_qsl


def settings(query):
    fields = dict(parse_qsl(query.removeprefix("?"), keep_blank_values=True))
    for key in ("lat", "lon", "heading", "agl", "pitch", "speed"):
        if key in fields:
            fields[key] = json.loads(fields[key])
    return fields


def matrix(ablations=False, *, catalog=None, name=None):
    if catalog is None:
        local = Path(__file__).resolve()
        catalog = local.with_name("deck.json")
        if not catalog.is_file():
            catalog = local.parents[2] / "gallery/deck.json"
    scenes = json.loads(Path(catalog).read_text())["scenes"]
    by_name = {row["name"]: settings(row["query"]) for row in scenes}
    rows = []
    for scene in scenes:
        if name:
            if scene["name"] != name:
                continue
        elif scene["group"] != "settings" and not (ablations and scene["group"] == "ablation"):
            continue
        current = by_name[scene["name"]]
        row = {key: scene[key] for key in ("name", "comparison", "pan", "query")}
        row["settings"] = current
        if row["comparison"]:
            previous = by_name[row["comparison"]]
            row["changed_settings"] = {
                key: [previous.get(key), current.get(key)]
                for key in sorted(previous.keys() | current.keys())
                if previous.get(key) != current.get(key)
            }
        rows.append(row)
    return rows


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--catalog", type=Path, help="path to gallery/deck.json")
    parser.add_argument("--name", help="select a single gallery Deck scene")
    parser.add_argument("--ablations", action="store_true")
    args = parser.parse_args()
    rows = matrix(args.ablations, catalog=args.catalog, name=args.name)
    if not rows:
        parser.error("no matching Deck scene")
    print(json.dumps(rows, indent=2))
