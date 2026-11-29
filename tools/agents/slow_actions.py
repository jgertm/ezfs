#!/usr/bin/env python3
"""Lists the slow actions in the profiles Bazel leaves.

`tools/bazel` has every build, test and run write its JSON trace profile
to ~/.local/state/flightsim/profiles/. This reads them and prints each
action that took longer than --over seconds, slowest first, with how
often it ran and in which checkouts: the things worth making faster, or
worth making run less often.

With --budget it holds them to `tools/agents/budget.json` instead: an
action may take the default there, or what its own entry allows, which
says why. It prints what went over and exits 1. An agent runs it on its
own checkout's last builds before it hands work back (--checkout), and
whoever watches the agents runs it over everything. An action over its
budget is profiled and made faster, or given an entry with its reason
(README, "Profiling the build"), never left.

Only completed actions have running times. On an interrupted or older
build, count the actions whose trace records output finalization.
Bazel's slim profiles can omit that event. The wrapper marks successful
builds so their completed actions can still be counted.
"""

import argparse
from bisect import bisect_left
import collections
import gzip
import json
import pathlib
import re
import sys
import time

DIR = pathlib.Path.home() / ".local/state/flightsim/profiles"


def actions(path):
    """(name, seconds running, seconds waiting) of each action in a profile."""
    for action in timed(path):
        yield action["name"], action["ran"], action["waited"]


def timed(path, omitted=None):
    """Completed actions and their running and waiting times.

    Waiting is the time the action held a thread while Bazel kept it
    back for want of local CPUs or memory ("action resource lock"),
    while it queued on the GPU worker, or while its new inputs were
    carried there: not the action's own slowness, but something else's.
    """
    try:
        with gzip.open(path, "rt") as file:
            events = json.load(file).get("traceEvents", [])
    except (OSError, ValueError, EOFError):
        return
    succeeded = path.with_suffix(".ok").exists()
    completed = collections.defaultdict(list)
    # Kept back by Bazel here, or in the GPU worker's queue: both are
    # waiting for something else. So is carrying inputs the worker has
    # not seen to it, which is as long as what changed is large and
    # happens once for each change: a test's first run after a new
    # terrain or page took 53 s of fetching and 44 s of running.
    locks = collections.defaultdict(list)
    for event in events:
        if event.get("cat") == "complete action execution" and event.get("name") == "actuallyCompleteAction":
            completed[event["tid"]].append(event["ts"])
        carried = event.get("cat") == "Remote execution file fetching" or (
            event.get("cat") == "Remote execution upload time" and event.get("name") == "upload missing inputs"
        )
        if event.get("ph") == "X" and (carried or event.get("cat") in ("action resource lock", "Remote execution queuing time")):
            locks[event.get("tid")].append((event["ts"], event.get("dur", 0)))
    for times in completed.values():
        times.sort()
    for event in events:
        if event.get("ph") != "X" or event.get("cat") != "action processing":
            continue
        start, length = event["ts"], event.get("dur", 0)
        end = start + length
        if not succeeded:
            times = completed[event["tid"]]
            i = bisect_left(times, start)
            if i == len(times) or times[i] >= end:
                if omitted is not None:
                    omitted.append(event.get("name", "?"))
                continue
        waited = sum(dur for ts, dur in locks[event.get("tid")] if start <= ts <= end)
        yield {
            "name": event.get("name", "?"),
            "ran": (length - waited) / 1e6,
            "waited": waited / 1e6,
        }


def held(profiles, budget):
    """Hold observed running times to the budget."""
    allowed = [(re.compile(entry["match"]), entry["seconds"], entry["why"]) for entry in budget["allowed"]]
    worst = {}
    omitted = []
    for path in profiles:
        for action in timed(path, omitted):
            name, ran = action["name"], action["ran"]
            limit = next((seconds for pattern, seconds, _ in allowed if pattern.search(name)), budget["seconds"])
            if ran <= limit:
                continue
            if ran > worst.get(name, (0,))[0]:
                worst[name] = (ran, limit, path.name[:15])
    print(f"{len(profiles)} profiles held to the budget: {len(worst)} actions over")
    for name, (ran, limit, when) in sorted(worst.items(), key=lambda item: -item[1][0]):
        print(f"{ran:8.0f} s, allowed {limit:g} s  {when}  {name[:150]}")
    if omitted:
        print(f"{len(omitted)} intervals had no recorded completion and were excluded")
    return 1 if worst else 0


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--dir", type=pathlib.Path, default=DIR, help="where the profiles are")
    parser.add_argument("--over", type=float, default=30.0, help="list actions that took longer than this, seconds")
    parser.add_argument("--hours", type=float, default=24.0, help="read profiles written in the last so many hours")
    parser.add_argument("--top", type=int, default=40, help="how many to list")
    parser.add_argument("--budget", type=pathlib.Path, help="hold the actions to this budget (tools/agents/budget.json) and exit 1 if any is over")
    parser.add_argument("--checkout", help="only the profiles of this checkout, by its directory's name")
    parser.add_argument("--last", type=int, help="only the last so many profiles")
    # Accepted by older callers that supplied a core count for the load estimate.
    parser.add_argument("--cores", type=int, help=argparse.SUPPRESS)
    args = parser.parse_args()

    since = time.time() - args.hours * 3600
    runs = collections.defaultdict(list)
    waits = collections.defaultdict(float)
    profiles = [path for path in sorted(args.dir.glob("*.profile.gz")) if path.stat().st_mtime >= since]
    if args.checkout:
        # <time>-<checkout>-<command>-<pid>.profile.gz
        profiles = [path for path in profiles if path.name.split("-", 1)[1].rsplit("-", 2)[0] == args.checkout]
    if args.last:
        profiles = profiles[-args.last :]
    if args.budget:
        sys.exit(held(profiles, json.loads(args.budget.read_text())))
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
