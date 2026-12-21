#!/usr/bin/env python3
"""Bazel's credential helper for BuildBuddy: the API key as a header.

Bazel runs `credentials.py get` with {"uri": ...} on its standard input
and sends the headers that this prints on every call to that host. The key
is $BUILDBUDDY_API_KEY, as on a BuildBuddy remote runner, or else the
contents of ~/.config/ezfs/buildbuddy_api_key. See README.md.
"""

import argparse
import json
import os
import sys

KEY = os.path.expanduser("~/.config/ezfs/buildbuddy_api_key")


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("command", choices=["get"], help="what Bazel asks for")
    parser.parse_args()
    json.load(sys.stdin)
    key = os.environ.get("BUILDBUDDY_API_KEY", "").strip()
    if not key:
        try:
            with open(KEY) as f:
                key = f.read().strip()
        except FileNotFoundError:
            sys.exit(f"credentials.py: no BUILDBUDDY_API_KEY and no BuildBuddy API key in {KEY}")
    json.dump({"headers": {"x-buildbuddy-api-key": [key]}}, sys.stdout)


if __name__ == "__main__":
    main()
