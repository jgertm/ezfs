#!/usr/bin/env python3
"""Says where the time of the builds went, from the profiles Bazel leaves.

`slow_actions.py` says which action is slow. This says what a build's
wall time was spent on, which is mostly not the actions' own running:

- waiting: for one of the machine's places (`tools/bazel`'s queue). The
  wrapper names a profile for the second it was called and Bazel writes
  into it the second it started, so the wait is the difference;
- on remote machines alone: Bazel had actions in flight and none of them ran
  here, so the build was waiting for remote machines and for nothing on
  this machine, while holding one of its places;
- here: at least one action ran on this machine;
- the rest: loading, analysis, fetching repositories, Bazel starting.

And, of the remote actions, how long they queued there for
each second they ran there: over 1 means the queue is what the builds
wait for. README, "Profiling the build".
"""

import argparse
import collections
import datetime
import gzip
import json
import multiprocessing
import pathlib
import re
import sys

DIR = pathlib.Path.home() / ".local/state/ezfs/profiles"
NAME = re.compile(r"^(\d{8}T\d{6})-(.+)-(build|test|coverage)-\d+\.profile\.gz$")


def read(path):
    """One build's times, seconds, or None for a profile that is not one."""
    match = NAME.match(path.name)
    if not match:
        return None
    try:
        with gzip.open(path, "rt") as file:
            profile = json.load(file)
    except (OSError, ValueError, EOFError):
        return None
    called = datetime.datetime.strptime(match[1], "%Y%m%dT%H%M%S").replace(tzinfo=datetime.timezone.utc).timestamp()
    started = profile.get("otherData", {}).get("profile_start_ts", called * 1000) / 1000
    actions, local, wall, queued, ran = {}, {}, 0, 0.0, 0.0
    for event in profile.get("traceEvents", []):
        if "ts" not in event:
            continue
        wall = max(wall, event["ts"] + event.get("dur", 0))
        if event.get("ph") == "C" and event.get("name") == "action count":
            actions[event["ts"]] = event.get("args", {}).get("action", 0)
        elif event.get("ph") == "C" and event.get("name") == "action count (local)":
            local[event["ts"]] = event.get("args", {}).get("local action", 0)
        elif event.get("cat") == "Remote execution queuing time":
            queued += event.get("dur", 0) / 1e6
        elif event.get("cat") == "Remote execution process wall time":
            ran += event.get("dur", 0) / 1e6
    times = sorted(actions)
    step = (times[1] - times[0]) / 1e6 if len(times) > 1 else 0
    remote = sum(step for t in times if actions[t] > 0 and local.get(t, 0) == 0)
    here = sum(step for t in times if local.get(t, 0) > 0)
    return {
        "day": match[1][:8],
        "checkout": match[2],
        "waiting": max(0.0, started - called),
        "wall": wall / 1e6,
        "remote": remote,
        "here": here,
        "remote queued": queued,
        "remote ran": ran,
    }


def table(builds):
    """The lines of the table: a day to a line, and all of them."""
    days = collections.defaultdict(list)
    for build in builds:
        days[build["day"]].append(build)
    days["all"] = list(builds)
    lines = [f"{'day':<9}{'builds':>7}{'waiting':>9}{'remote':>8}{'here':>7}{'rest':>7}{'hours':>7}{'queued/ran':>12}"]
    for day, of_day in days.items():
        total = lambda key: sum(build[key] for build in of_day)
        whole = total("waiting") + total("wall")
        rest = max(0.0, total("wall") - total("remote") - total("here"))
        share = lambda seconds: f"{100 * seconds / whole:.0f}%" if whole else "-"
        ratio = f"{total('remote queued') / total('remote ran'):.1f}" if total("remote ran") else "-"
        lines.append(f"{day:<9}{len(of_day):>7}{share(total('waiting')):>9}{share(total('remote')):>8}{share(total('here')):>7}{share(rest):>7}{whole / 3600:>7.1f}{ratio:>12}")
    return lines


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--dir", type=pathlib.Path, default=DIR, help="where the profiles are")
    parser.add_argument("--days", type=float, default=3, help="profiles of the last this many days")
    parser.add_argument("--checkout", help="only this checkout's builds")
    args = parser.parse_args()
    since = (datetime.datetime.now(datetime.timezone.utc) - datetime.timedelta(days=args.days)).strftime("%Y%m%dT%H%M%S")
    paths = [path for path in sorted(args.dir.glob("*.profile.gz")) if path.name >= since and (not args.checkout or f"-{args.checkout}-" in path.name)]
    # A profile is a few megabytes of JSON: a few at a time, not every core's worth.
    with multiprocessing.Pool(4) as pool:
        builds = [build for build in pool.imap(read, paths, chunksize=16) if build]
    if not builds:
        sys.exit(f"no profiles of the last {args.days:g} days in {args.dir}")
    print("\n".join(table(builds)))
    print("waiting: for a place in the machine's queue; remote: nothing ran here, the build waited for remote machines;")
    print("here: an action ran on this machine; hours: all of it; queued/ran: of the remote actions, seconds queued for each second run.")


if __name__ == "__main__":
    main()
