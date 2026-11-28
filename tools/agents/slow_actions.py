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

An action can be over its budget for want of the machine rather than
for its own slowness: when the regional assets are made again together,
a dozen tools each start a pool of every core. So an action over its
budget that ran here (not on the GPU worker) while the machine's load
was above its cores, beside other actions of the build, is reported
apart, as having shared the machine, with the load and an estimate of
its time alone (`alone`), and fails only if that is still over. One
over while the load was at or below the cores fails as before.
"""

import argparse
import collections
import gzip
import json
import math
import os
import pathlib
import re
import sys
import time

DIR = pathlib.Path.home() / ".local/state/flightsim/profiles"


def actions(path):
    """(name, seconds running, seconds waiting) of each action in a profile."""
    for action in timed(path):
        yield action["name"], action["ran"], action["waited"]


def mean(series, start, end):
    """The mean of a profile's counter over [start, end], or None."""
    values = [value for at, value in series if start <= at <= end]
    return sum(values) / len(values) if values else None


def alone(ran, load, actions, cores):
    """An estimate of how long an action that ran `ran` s would have taken
    with the machine to itself, given the machine's mean load and the
    mean number of the build's local actions running over its time
    (itself among them): None if it did not share the machine.

    It shared the machine when the load was above the cores and other
    actions ran beside it (more than one and a half on average). Its time
    alone is taken as `ran` times the square root of cores / load, and
    never less than `ran` / actions: an even split among the actions
    running, so that a step that is itself most of the load (a runaway,
    a pool inside a pool) is not excused by it.

    Cores / load alone, the share of runnable threads that each get as
    much, is too generous to a step of many threads: it put the bridges,
    106 s at a load of 174, at 24 s alone, and they take 41 s. Its
    square root was at or above the time alone of each of ten steps
    timed both ways on 2026-11-28 (the bridges 51 s against 41, the
    buildings' heights 50 against 27, the roads 31 against 31), but for
    one within 2 % (the water, single-threaded: 83 against 85).
    """
    if load is None or actions is None or load <= cores or actions < 1.5:
        return None
    return ran * max(math.sqrt(cores / load), 1 / actions)


def timed(path):
    """Each action in a profile: its name, seconds running and waiting,
    and over its time the machine's mean load (`load`), the build's mean
    number of local actions (`actions`), and whether it ran on the GPU
    worker (`remote`).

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
    # Bazel samples these every second or so: the machine's load average
    # (runnable threads, over a minute) and how many of its own actions
    # run here.
    series = collections.defaultdict(list)
    for event in events:
        if event.get("ph") == "C" and event.get("args"):
            series[event.get("name")].append((event["ts"], next(iter(event["args"].values()))))
    # Kept back by Bazel here, or in the GPU worker's queue: both are
    # waiting for something else. So is carrying inputs the worker has
    # not seen to it, which is as long as what changed is large and
    # happens once for each change: a test's first run after a new
    # terrain or page took 53 s of fetching and 44 s of running.
    locks = collections.defaultdict(list)
    remote = collections.defaultdict(list)
    for event in events:
        if event.get("ph") == "X" and str(event.get("cat", "")).startswith("Remote execution"):
            remote[event.get("tid")].append(event["ts"])
        carried = event.get("cat") == "Remote execution file fetching" or (
            event.get("cat") == "Remote execution upload time" and event.get("name") == "upload missing inputs"
        )
        if event.get("ph") == "X" and (carried or event.get("cat") in ("action resource lock", "Remote execution queuing time")):
            locks[event.get("tid")].append((event["ts"], event.get("dur", 0)))
    for event in events:
        if event.get("ph") != "X" or event.get("cat") != "action processing":
            continue
        start, length = event["ts"], event.get("dur", 0)
        end = start + length
        waited = sum(dur for ts, dur in locks[event.get("tid")] if start <= ts <= end)
        yield {
            "name": event.get("name", "?"),
            "ran": (length - waited) / 1e6,
            "waited": waited / 1e6,
            "load": mean(series["System load average"], start, end),
            "actions": mean(series["action count (local)"], start, end),
            "remote": any(start <= ts <= end for ts in remote[event.get("tid")]),
        }


def held(profiles, budget, cores):
    """Prints the actions over `budget` in `profiles`, and apart those
    over only for having shared the machine; 1 if any is over, those
    that shared counted at their estimated time alone."""
    allowed = [(re.compile(entry["match"]), entry["seconds"], entry["why"]) for entry in budget["allowed"]]
    worst, shared = {}, {}
    for path in profiles:
        for action in timed(path):
            name, ran = action["name"], action["ran"]
            limit = next((seconds for pattern, seconds, _ in allowed if pattern.search(name)), budget["seconds"])
            if ran <= limit:
                continue
            estimate = None if action["remote"] else alone(ran, action["load"], action["actions"], cores)
            if estimate is not None and estimate <= limit:
                if ran > shared.get(name, (0,))[0]:
                    shared[name] = (ran, limit, action["load"], action["actions"], estimate, path.name[:15])
            elif ran > worst.get(name, (0,))[0]:
                worst[name] = (ran, limit, estimate, path.name[:15])
    print(f"{len(profiles)} profiles held to the budget: {len(worst)} actions over")
    for name, (ran, limit, estimate, when) in sorted(worst.items(), key=lambda item: -item[1][0]):
        sharing = f", shared the machine but {estimate:.0f} s alone" if estimate is not None else ""
        print(f"{ran:8.0f} s, allowed {limit:g} s{sharing}  {when}  {name[:150]}")
    if shared:
        print(f"{len(shared)} more over only for sharing the machine ({cores} cores), within the budget alone:")
        for name, (ran, limit, load, actions, estimate, when) in sorted(shared.items(), key=lambda item: -item[1][0]):
            print(f"{ran:8.0f} s, allowed {limit:g} s, load {load:.0f} beside {actions - 1:.1f} actions: {estimate:.0f} s alone  {when}  {name[:150]}")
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
    parser.add_argument("--cores", type=int, default=os.cpu_count(), help="the machine's cores: a load above them means it was shared")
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
        sys.exit(held(profiles, json.loads(args.budget.read_text()), args.cores))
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
