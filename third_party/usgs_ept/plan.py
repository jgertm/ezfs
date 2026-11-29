#!/usr/bin/env python3
"""Plans the pins of USGS's point clouds: the Entwine Point Tiles of a
survey in s3://usgs-lidar-public whose octree nodes cover boxes of
latitude and longitude, from the root down to a depth, each downloaded
once to take its checksum. Prints the rows MODULE.bazel lists.

    python3 third_party/usgs_ept/plan.py CA_AlamedaCo_2_2021 --depth 8 \\
        --box oakland:37.795,-122.287,37.816,-122.258 --cache /tmp/ept

A node at depth d holds points 1/128 of its cube's side apart
(`span` in the survey's ept.json), its cube 1/2^d of the root's: for
the Alameda survey of 2021, 1.45 m on the ground at depth 8.
"""

import argparse
import base64
import hashlib
import json
import math
import os
import urllib.request

BUCKET = "https://s3-us-west-2.amazonaws.com/usgs-lidar-public"


def fetch(url, path):
    if not os.path.exists(path):
        os.makedirs(os.path.dirname(path), exist_ok=True)
        urllib.request.urlretrieve(url, path)
    return path


def mercator(lat, lon):
    """EPSG:3857 of a latitude and longitude, degrees."""
    r = 6378137.0
    return math.radians(lon) * r, math.log(math.tan(math.pi / 4 + math.radians(lat) / 2)) * r


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("survey", help="its directory in the bucket, as CA_AlamedaCo_2_2021")
    parser.add_argument("--depth", type=int, required=True, help="the deepest level of nodes taken")
    parser.add_argument("--box", action="append", required=True, help="name:south,west,north,east, degrees")
    parser.add_argument("--cache", required=True, help="where the downloads are kept")
    args = parser.parse_args()

    base = f"{BUCKET}/{args.survey}"
    cache = os.path.join(args.cache, args.survey)
    ept = json.load(open(fetch(f"{base}/ept.json", f"{cache}/ept.json")))
    if ept["dataType"] != "laszip" or ept["srs"].get("horizontal") != "3857":
        raise SystemExit(f"{args.survey}: not LAZ in EPSG:3857")
    bounds = ept["bounds"]
    side = bounds[3] - bounds[0]
    hierarchy = {}

    def page(key):
        hierarchy.update(json.load(open(fetch(f"{base}/ept-hierarchy/{key}.json", f"{cache}/h/{key}.json"))))

    page("0-0-0-0")
    nodes = set()
    for box in args.box:
        _, edges = box.split(":")
        south, west, north, east = map(float, edges.split(","))
        (x0, y0), (x1, y1) = mercator(south, west), mercator(north, east)
        for d in range(args.depth + 1):
            size = side / 2**d
            for x in range(int((x0 - bounds[0]) // size), int((x1 - bounds[0]) // size) + 1):
                for y in range(int((y0 - bounds[1]) // size), int((y1 - bounds[1]) // size) + 1):
                    for z in range(2**d):
                        key = f"{d}-{x}-{y}-{z}"
                        if hierarchy.get(key) == -1:
                            page(key)
                        if hierarchy.get(key, 0) > 0:
                            nodes.add(key)
    for key in sorted(nodes, key=lambda k: tuple(map(int, k.split("-")))):
        path = fetch(f"{base}/ept-data/{key}.laz", f"{cache}/data/{key}.laz")
        digest = base64.b64encode(hashlib.sha256(open(path, "rb").read()).digest()).decode()
        print(f'        ("{args.survey}", "{key}", "sha256-{digest}"),  # {os.path.getsize(path)} bytes, {hierarchy[key]} points')


if __name__ == "__main__":
    main()
