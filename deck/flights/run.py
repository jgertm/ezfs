"""Fly the timed routes on a Steam Deck and keep the report (README.md).

The command builds the Deck program, copies it to a directory of its own on
the Deck, flies each route, collects the frame logs, writes a report in
perf/deck-flights/, and adds a line for each route to the trend file. It
measures nothing where the Deck is not fit: off, asleep, on battery, in use,
or busy with another program of ours. It does not retry.
"""

import argparse
import datetime
import hashlib
import json
import os
import shlex
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).absolute().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent.parent))

import frames  # noqa: E402
import registers  # noqa: E402
from native import deploy  # noqa: E402

# The Deck's files that go beside the program.
SCRIPTS = ("check.sh", "display.py", "fly.sh", "input_watch.py", "sample.sh")
# How long check.sh watches the controls before a run and before each route, s.
WATCH = 10.0
# The Steam client's own application id: Gaming Mode's menus, not a game.
STEAM = "769"
SSH = ["ssh", "-o", "BatchMode=yes", "-o", "ConnectTimeout=8"]


def ssh(host, command, *, input=None, timeout=60):
    return subprocess.run([*SSH, host, command], input=input, capture_output=True, text=True, timeout=timeout)


def fields(text):
    return dict(line.split("=", 1) for line in text.splitlines() if "=" in line)


def unfit(state):
    """Every reason the Deck must not be measured now, joined, or None."""
    why = []
    if state.get("ac") != "1":
        why.append(f"on battery ({state.get('battery')}, {state.get('capacity')}%)")
    if state.get("display", "").lower() != "on":
        why.append(f"display asleep ({state.get('display') or 'no panel state'})")
    if state.get("games", "0") != "0" or state.get("focused") not in (STEAM, ""):
        why.append(f"a game is running (focused application {state.get('focused')})")
    if state.get("ours"):
        why.append(f"another program of ours is running: {state['ours']}")
    if int(state.get("input_keys", "0")) or int(state.get("input_moves", "0")) > 20:
        why.append(f"the controls are in use ({state.get('input_keys')} presses, {state.get('input_moves')} movements in {WATCH:g} s)")
    return "; ".join(why) or None


def check(host, directory):
    """The Deck's state, or an error if it cannot be reached."""
    try:
        done = ssh(host, f"bash {shlex.quote(directory)}/check.sh {WATCH:g}", timeout=WATCH + 40)
    except subprocess.TimeoutExpired:
        return None, "unreachable: no answer (off, asleep, or not on the network)"
    if done.returncode == 255:
        return None, f"unreachable: {done.stderr.strip() or 'ssh failed'} (off, asleep, or not on the network)"
    if done.returncode:
        return None, f"check.sh failed: {done.stderr.strip()}"
    return fields(done.stdout), None


def build_id(checkout, program):
    commit = subprocess.run(["git", "-C", checkout, "rev-parse", "HEAD"], capture_output=True, text=True).stdout.strip()
    dirty = bool(subprocess.run(["git", "-C", checkout, "status", "--porcelain", "--untracked-files=no"], capture_output=True, text=True).stdout.strip())
    digest = hashlib.sha256(program.read_bytes()).hexdigest()[:16]
    return {"commit": commit, "dirty": dirty, "program": digest}


def program_path():
    layout = json.loads((HERE.parent.parent / "native/deck_layout.json").read_text())
    entry = next(e for e in layout["files"] if e["path"] == "ezfs-native/ezfs-native")
    return HERE.parent.parent / entry["short"]


def recorder(directory, record, upload=False):
    """The program's arguments for the session record of a timed flight: none unless asked, so that
    timings stay comparable, and sent to the server that record.toml names only when asked. A record
    goes to `records/` in the flights' directory, where `replay.py --deck-records` reads it."""
    if upload and not record:
        raise ValueError("a flight uploads only a record it keeps")
    if not record:
        return ["--no-record"]
    return ["--record-dir", f"{directory}/records", *([] if upload else ["--no-upload"])]


def fly_command(directory, route, size, seconds, record, upload=False, find_window="child", panel_shot=None, sample=False, shader_stats=False):
    """The command that flies one route on the Deck. `find_window="child"` has fly.sh look for the
    window by the program's process; "runner" looks by timeout's, which finds none (deck/flights/README.md)."""
    env = [f"EZFS_FIND_WINDOW={find_window}"]
    env += [f"EZFS_PANEL_SHOT={panel_shot:g}"] if panel_shot else []
    env += ["EZFS_SAMPLE=1"] if sample else []
    env += ["EZFS_SHADER_STATS=1"] if shader_stats else []
    return [*(["env", *env] if env else []), "bash", f"{directory}/fly.sh", route["name"], str(seconds), size, route["query"], *recorder(directory, record, upload)]


def samples(text, warm):
    """The means of sample.sh's lines after `warm` seconds, and the GPU time of Steam's interface and of
    the program in ms for each second."""
    rows = [line.split(",") for line in text.splitlines()[1:]]
    rows = [r for r in rows if len(r) == 7]
    if not rows:
        return {}

    def column(i, after=warm):
        return [float(r[i]) for r in rows if r[i] and float(r[0]) >= after]

    def mean(values):
        return round(sum(values) / len(values), 1) if values else None

    def rate(i):
        points = [(float(r[0]), float(r[i])) for r in rows if r[i] and float(r[0]) >= warm]
        return round((points[-1][1] - points[0][1]) / (points[-1][0] - points[0][0]), 1) if len(points) > 1 and points[-1][0] > points[0][0] else None

    start = column(3, 0)[:1] + column(4, 0)[:1]
    return {
        "busy_percent": mean(column(1)),
        "power_w": mean([v / 1000 for v in column(2)]),
        "fan_rpm": mean(column(3)),
        "fan_rpm_start": start[0] if start else None,
        "temperature_c": mean([v / 1000 for v in column(4)]),
        "steam_gpu_ms_per_s": rate(5),
        "ours_gpu_ms_per_s": rate(6),
    }


def fly(host, directory, route, size, seconds, local, record=False, upload=False, find_window="child", panel_shot=None, sample=False, shader_stats=False):
    """Flies one route; returns its run record. The raw files go to `local`."""
    command = " ".join(shlex.quote(part) for part in fly_command(directory, route, size, seconds, record, upload, find_window, panel_shot, sample, shader_stats))
    try:
        done = ssh(host, command, timeout=seconds + 120)
    except subprocess.TimeoutExpired:
        return {"status": "timeout"}
    local.mkdir(parents=True, exist_ok=True)
    subprocess.run(["scp", "-q", "-o", "BatchMode=yes", f"{host}:{directory}/out/{route['name']}/*.*", str(local)], check=False)
    status = fields((local / "focus.txt").read_text()) if (local / "focus.txt").exists() else {}
    record = {
        "status": "ok" if done.returncode == 0 else f"exit {done.returncode}",
        "find_window": find_window,
        "window": status.get("window"),
        "focused": status.get("focused"),
        "temperature": status.get("temperature"),
        "input": fields((local / "input.txt").read_text()) if (local / "input.txt").exists() else {},
    }
    if int(record["input"].get("input_keys", "0")) or int(record["input"].get("input_moves", "0")) > 20:
        record["status"] = "disturbed: the controls were used during the flight"
    if (local / "native.log").exists():
        record["device"] = frames.device((local / "native.log").read_text(errors="replace"))
    if (local / "frames.csv").exists():
        rows = frames.rows((local / "frames.csv").read_text())
        kept = frames.measured(rows, route["warm"])
        record["summary"] = frames.summary(kept)
        record["segments"] = frames.segments(kept)
        record["levels"] = [{key: f[key] for key in ("scale", "interval_ms")} for f in kept]
    if (local / "samples.csv").exists():
        record["samples"] = samples((local / "samples.csv").read_text(), route["warm"])
    return record


def value(summary, measure):
    return summary.get("held", {}).get(measure) if measure in frames.LEVEL else summary.get(measure)


def combine(runs):
    """The median of the runs that measured, and the spread between them (the run-to-run noise)."""
    good = [r["summary"] for r in runs if r.get("status") == "ok" and r.get("summary", {}).get("frames")]
    out, spread = {}, {}
    for measure in frames.MEASURES:
        values = [value(s, measure) for s in good if value(s, measure) is not None]
        if values:
            out[measure] = frames.median(values)
            spread[measure] = max(values) - min(values) if len(values) > 1 else None
    return out, spread


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("host", nargs="?", default="deck@steamdeck.local", help="SSH destination of the Deck")
    parser.add_argument("--directory", default="Games/ezfs-flights", help="the directory of these flights on the Deck, relative to its home")
    parser.add_argument("--routes", default=str(HERE / "routes.json"), help="the routes file")
    parser.add_argument("--only", default="", help="fly only these routes, by name, separated by commas")
    parser.add_argument("--repeats", type=int, default=2, help="flights of each route; two or more measure the run-to-run noise")
    parser.add_argument("--raw", default=os.path.expanduser("~/.local/state/ezfs/deck-flights"), help="where the frame logs and Deck logs are kept")
    parser.add_argument("--dry-run", action="store_true", help="check the Deck and stop")
    parser.add_argument("--hold", default="", help="address options added to each route's query, as `scale=0.75&detail=0.7&reach=1.2`; a held run's report goes to perf/deck-flights/held/ and not to the trend")
    parser.add_argument("--record", action="store_true", help="keep a session record of each flight in records/ beside the program")
    parser.add_argument("--find-window", choices=["runner", "child", "alternate"], default="child",
                        help="how fly.sh finds the window to mark as a game: by the program's process (the default), "
                             "by timeout's, which finds none, or each in turn (runner first); an alternate run's report goes to perf/deck-flights/side/ and not to the trend")
    parser.add_argument("--samples", action="store_true", help="write the GPU, power, fan and temperature once each second (sample.sh) and give their means")
    parser.add_argument("--panel-shot", type=float, help="write gamescope's focus state and a screenshot of the panel this many seconds into each flight")
    parser.add_argument("--shader-stats", action="store_true", help="have the Deck's driver write the registers and code size of each shader it compiles to stderr.log (fly.sh); the compile then takes longer, so a flight with it times nothing")
    parser.add_argument("--registers", choices=["check", "record"],
                        help="fly once with --shader-stats and check each pixel shader's registers against registers.json, "
                             "or record them there; the run then saves no report and adds no trend line")
    parser.add_argument("--upload", action="store_true", help="with --record, also send the records to the server that the Deck's record.toml names")
    args = parser.parse_args()
    if args.upload and not args.record:
        parser.error("--upload needs --record")
    if args.registers:
        args.shader_stats, args.repeats = True, 1
    if args.directory.strip("/") in ("Games/ezfs", "Games", "") or args.directory.startswith(("/", "..")):
        parser.error("use a directory of its own under the Deck's home, not the installed game's")
    checkout = os.environ.get("BUILD_WORKSPACE_DIRECTORY")
    if not checkout:
        parser.error("run with bazelisk run //deck/flights:run")
    plan = json.loads(Path(args.routes).read_text())
    only = set(filter(None, args.only.split(",")))
    routes = [
        {**r, "query": f"?{plan['common']}&{r['query']}" + (f"&{args.hold.lstrip('&')}" if args.hold else ""), "warm": plan["warm"]}
        for r in plan["routes"] if not only or r["name"] in only
    ]
    stamp = datetime.datetime.now(datetime.timezone.utc).strftime("%Y%m%dT%H%M%SZ")
    perf = Path(checkout) / "perf/deck-flights"
    perf.mkdir(parents=True, exist_ok=True)
    # A held level is not the controller's, and a comparison of conditions is not the default's measure: their
    # reports are kept apart, and the trend and the fit do not read them. Nor do they read those of a Deck on a dock.
    side = args.find_window == "alternate"
    build = build_id(checkout, program_path())
    began = time.monotonic()

    def refuse(reason, state=None):
        print(f"deck flights: not measured: {reason}", file=sys.stderr)
        line = {"time": stamp, "build": build, "status": "refused", "reason": reason, "state": state}
        with open(perf / "trend.jsonl", "a") as trend:
            trend.write(json.dumps(line) + "\n")
        sys.exit(3)

    # The scripts first: check.sh is needed for the check.
    try:
        ssh(args.host, f"mkdir -p {shlex.quote(args.directory)}", timeout=20)
    except subprocess.TimeoutExpired:
        refuse("unreachable: no answer (off, asleep, or not on the network)")
    for name in SCRIPTS:
        done = ssh(args.host, f"cat > {shlex.quote(args.directory)}/{name}", input=(HERE / name).read_text(), timeout=30)
        if done.returncode:
            refuse(f"unreachable: {done.stderr.strip()}")
    state, error = check(args.host, args.directory)
    if error:
        refuse(error)
    reason = unfit(state)
    if reason:
        refuse(reason, state)
    print(f"deck flights: the Deck is fit: {state}", file=sys.stderr)
    docked = not state.get("connector", "").startswith("eDP")
    reports = perf / "held" if args.hold else perf / "side" if side else perf / "docked" if docked else perf
    if args.dry_run:
        return
    print(f"deck flights: copying the program and site to {args.host}:{args.directory}", file=sys.stderr)
    deploy.sync(args.host, args.directory, jobs=4)
    copied = time.monotonic()

    raw = Path(args.raw) / stamp
    results = {r["name"]: [] for r in routes}
    for repeat in range(args.repeats):
        for route in routes:
            state, error = check(args.host, args.directory)
            reason = error or unfit(state)
            if reason:
                print(f"deck flights: stopped before {route['name']}: {reason}", file=sys.stderr)
                results[route["name"]].append({"status": f"not flown: {reason}", "repeat": repeat})
                continue
            print(f"deck flights: {route['name']}, flight {repeat + 1} of {args.repeats}", file=sys.stderr)
            case = ("runner", "child")[repeat % 2] if side else args.find_window
            record = fly(args.host, args.directory, route, plan["size"], plan["seconds"], raw / f"{route['name']}-{repeat + 1}", args.record, args.upload, case, args.panel_shot, args.samples, args.shader_stats)
            record["repeat"] = repeat
            record["before"] = state
            record["shown"] = frames.shown(state, record.get("device") or {}, record.pop("levels", []))
            results[route["name"]].append(record)
            summary = record.get("summary", {})
            print(f"  {case} {record['status']}: p50 {summary.get('p50_ms')} ms, p95 {summary.get('p95_ms')} ms, held {summary.get('held')}", file=sys.stderr)
            print(f"  {frames.shown_line(record['shown'])}", file=sys.stderr)

    if args.registers:
        # Each flight compiles every draw of the program; a flight that did not compile them fails the check.
        logs = [raw / f"{route['name']}-1" / "stderr.log" for route in routes]
        text = "".join(log.read_text(errors="replace") for log in logs if log.exists())
        sys.exit(0 if registers.check(text, args.registers == "record", Path(checkout) / "deck/flights/registers.json") else 1)

    # A run in which no flight gave frames measured nothing: it says so, saves no report, and adds no trend line.
    flown = [r for rr in results.values() for r in rr if r.get("status") == "ok" and r.get("summary", {}).get("frames")]
    if not flown:
        said = sorted({r.get("status", "no status") for rr in results.values() for r in rr})
        sys.exit(f"deck flights: no flight gave frames ({'; '.join(said)}); see {raw}")

    report = {
        "kind": "deck-flights",
        "time": stamp,
        "build": build,
        "host": args.host,
        "hold": args.hold or None,
        "recorded": args.record,
        "uploaded": args.upload,
        "find_window": args.find_window,
        "docked": docked,
        "seconds": {"copy": round(copied - began), "all": round(time.monotonic() - began)},
        "routes": [],
    }
    for route in routes:
        runs = results[route["name"]]
        combined, spread = combine(runs)
        cases = {case: dict(zip(("median", "spread"), combine([r for r in runs if r.get("find_window") == case]))) for case in ("runner", "child")} if side else None
        report["routes"].append({**route, "runs": runs, "median": combined, "spread": spread, **({"by_window": cases} if side else {})})
    report["device"] = next((r["device"] for rr in results.values() for r in rr if r.get("device")), None)
    report["pass_times"] = any(r.get("summary", {}).get("passes") for rr in results.values() for r in rr)
    reports.mkdir(parents=True, exist_ok=True)
    path = reports / f"{stamp}-{build['commit'][:12]}.json"
    path.write_text(json.dumps(report, separators=(",", ":")) + "\n")
    with open(perf / "trend.jsonl", "a") as trend:
        for route in report["routes"] if not (side or args.hold or docked) else []:
            trend.write(json.dumps({"time": stamp, "build": build, "status": "measured", "recorded": args.record, "find_window": args.find_window, "route": route["name"], "median": route["median"], "spread": route["spread"], "runs": [r.get("status") for r in route["runs"]]}) + "\n")
    print(f"deck flights: report {path}; {report['seconds']['all']} s in all", file=sys.stderr)


if __name__ == "__main__":
    main()
