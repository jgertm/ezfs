#!/usr/bin/env python3
"""Lists the slow actions in the profiles Bazel leaves.

`tools/bazel` has every build, test and run write its JSON trace profile
to ~/.local/state/flightsim/profiles/. This reads them and prints each
action that took longer than --over seconds, slowest first, with how
often it ran and in which checkouts: the things worth making faster, or
worth making run less often.
"""

import argparse
import collections
import gzip
import json
import pathlib
import time

DIR = pathlib.Path.home() / ".local/state/flightsim/profiles"


def actions(path):
    """(name, seconds running, seconds waiting) of each action in a profile.

    Waiting is the time the action held a thread while Bazel kept it
    back for want of local CPUs or memory ("action resource lock"): not
    the action's own slowness, but something else's.
    """
    try:
        with gzip.open(path, "rt") as file:
            events = json.load(file).get("traceEvents", [])
    except (OSError, ValueError, EOFError):
        return
    locks = collections.defaultdict(list)
    for event in events:
        if event.get("ph") == "X" and event.get("cat") == "action resource lock":
            locks[event.get("tid")].append((event["ts"], event.get("dur", 0)))
    for event in events:
        if event.get("ph") != "X" or event.get("cat") != "action processing":
            continue
        start, length = event["ts"], event.get("dur", 0)
        waited = sum(dur for ts, dur in locks[event.get("tid")] if start <= ts <= start + length)
        yield event.get("name", "?"), (length - waited) / 1e6, waited / 1e6


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--dir", type=pathlib.Path, default=DIR, help="where the profiles are")
    parser.add_argument("--over", type=float, default=30.0, help="list actions that took longer than this, seconds")
    parser.add_argument("--hours", type=float, default=24.0, help="read profiles written in the last so many hours")
    parser.add_argument("--top", type=int, default=40, help="how many to list")
    args = parser.parse_args()

    since = time.time() - args.hours * 3600
    runs = collections.defaultdict(list)
    waits = collections.defaultdict(float)
    profiles = [path for path in sorted(args.dir.glob("*.profile.gz")) if path.stat().st_mtime >= since]
    for path in profiles:
        for name, ran, waited in actions(path):
            if ran > args.over or waited > args.over:
                runs[name].append(ran)
                waits[name] += waited
    print(f"{len(profiles)} profiles of the last {args.hours:g} h; actions that ran or waited over {args.over:g} s:")
    print(f"{'worst s':>8} {'total s':>8} {'waited s':>8} {'runs':>5}  action")
    ranked = sorted(runs.items(), key=lambda item: -sum(item[1]))
    for name, seconds in ranked[: args.top]:
        print(f"{max(seconds):8.0f} {sum(seconds):8.0f} {waits[name]:8.0f} {len(seconds):5}  {name[:150]}")


if __name__ == "__main__":
    main()
