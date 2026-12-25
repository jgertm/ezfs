"""Write the build-only footprint ownership beside a landmark's scene entry."""

import argparse
import json
from pathlib import Path


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--kind", choices=["survey", "airport", "bridge", "masts"], required=True)
    parser.add_argument("--source", type=Path, required=True)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    survey = json.loads(args.source.read_bytes())
    relations = []
    if args.kind == "airport":
        # The model plan contains only buildings accepted by the roof survey,
        # and the mapped parts that they cover.
        # A building with a negative number is not in the map.
        owned = [b for b in survey["buildings"] + survey.get("covered", []) if b["way"] > 0]
        ways = [building["way"] for building in owned if not building.get("relation")]
        relations = [building["way"] for building in owned if building.get("relation")]
    elif args.kind == "bridge":
        ways = [way["id"] for way in survey["ways"]]
    elif args.kind == "masts":
        # KGO stands for three nodes. Other masts have mapped footprints and parts.
        ways = survey.get("osm_ways", [])
        relations = survey.get("osm_relations", [])
    else:
        ways = survey["osm_ways"]
        relations = survey["osm_relations"]
    data = {"osm_ways": sorted(set(ways)), "osm_relations": sorted(set(relations))}
    args.out.write_text(json.dumps(data) + "\n")


if __name__ == "__main__":
    main()
