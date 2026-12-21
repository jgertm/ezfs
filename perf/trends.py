"""Draw the performance trends as one static HTML page, commit by commit (README.md, "Trends").

The page reads only files that tools write:

- the gallery's scene records, gallery/reference/gpu/<scene>.json, in every commit that changed them;
- the device benchmark reports, perf/*.json, in every commit that changed them;
- the cost map's aggregates, perf/costmap/trend.jsonl;
- the timed Deck flights, perf/deck-flights/trend.jsonl, and the Deck's cost model, perf/deck-flights/model.json.

It marks a measure whose latest value is worse than the rolling baseline by
more than the noise. The page needs no server.
"""

import argparse
import json
import os
import statistics
import subprocess
from pathlib import Path

# The earlier points the baseline is the median of.
BASELINE = 5
# Counts are exact: a change is flagged above this share of the baseline.
COUNT_LIMIT = 0.02
# Timings are flagged above this many times their run-to-run noise.
NOISE_TIMES = 2.0
RECORDS = "gallery/reference/gpu"
RECORD_MEASURES = ["triangles", "draw_calls", "memory_mib", "fragment_operations", "shadow_triangles", "shadow_draw_calls"]


def git(checkout, *args, input=None):
    return subprocess.run(["git", "-C", checkout, *args], capture_output=True, text=True, input=input, check=True).stdout


def history(checkout, pattern):
    """The commits that changed files matching `pattern`, oldest first: (hash, time, subject, files)."""
    out = git(checkout, "log", "--reverse", "--format=\x01%H\x02%ct\x02%s", "--name-only", "--", pattern)
    commits = []
    for block in out.split("\x01")[1:]:
        head, _, names = block.partition("\n")
        commit, ctime, subject = head.split("\x02", 2)
        commits.append((commit, int(ctime), subject, [n for n in names.splitlines() if n.strip()]))
    return commits


def blobs(checkout, wanted):
    """The contents of `commit:path` for each pair, read in one batch."""
    if not wanted:
        return []
    proc = subprocess.run(["git", "-C", checkout, "cat-file", "--batch"], input="".join(f"{c}:{p}\n" for c, p in wanted).encode(), capture_output=True, check=True)
    data, out, at = proc.stdout, [], 0
    for _ in wanted:
        line_end = data.index(b"\n", at)
        header = data[at:line_end].split()
        if header[-1] == b"missing":
            out.append(None)
            at = line_end + 1
            continue
        size = int(header[2])
        out.append(data[line_end + 1:line_end + 1 + size].decode(errors="replace"))
        at = line_end + 1 + size + 1
    return out


def deck_gpu_ms(model, record):
    """The Deck's GPU time for a scene record, ms, by the cost model (costmap/src/model.rs)."""
    if not model:
        return None
    features = {
        "one": 1.0,
        "mpx": record.get("width", 0) * record.get("height", 0) / 1e6,
        "mtri": record.get("triangles", 0) / 1e6,
        "kdraw": record.get("draw_calls", 0) / 1e3,
        "mshadow": record.get("shadow_triangles", 0) / 1e6,
    }
    gpu = model["gpu"]
    return sum(c * features.get(t, 0.0) for t, c in zip(gpu["terms"], gpu["coef"]))


def gallery(checkout, model):
    """Each commit that changed a record: the records as they then were, summed, by median and by the worst scene."""
    commits = history(checkout, f"{RECORDS}/*.json")
    wanted = [(c, f) for c, _, _, files in commits for f in files if f.startswith(RECORDS) and f.endswith(".json")]
    texts = dict(zip(wanted, blobs(checkout, wanted)))
    state, points = {}, []
    for commit, ctime, subject, files in commits:
        for f in files:
            text = texts.get((commit, f))
            scene = Path(f).stem
            if text is None:
                state.pop(scene, None)
                continue
            try:
                state[scene] = json.loads(text)
            except json.JSONDecodeError:
                continue
        scenes = {}
        for scene, record in state.items():
            values = {m: record.get(m) for m in RECORD_MEASURES if isinstance(record.get(m), (int, float))}
            ms = deck_gpu_ms(model, record)
            if ms is not None:
                values["deck_gpu_ms"] = round(ms, 3)
            scenes[scene] = values
        points.append({"commit": commit, "time": ctime, "subject": subject, "scenes": scenes})
    return points


def devices(checkout):
    """Each version of each device report in perf/: the median GPU time over its scenes."""
    commits = history(checkout, "perf/*.json")
    wanted = [(c, f) for c, _, _, files in commits for f in files if f.startswith("perf/") and f.count("/") == 1 and f.endswith(".json")]
    texts = dict(zip(wanted, blobs(checkout, wanted)))
    series = {}
    for commit, ctime, subject, files in commits:
        for f in files:
            text = texts.get((commit, f))
            if not text:
                continue
            try:
                report = json.loads(text)
            except json.JSONDecodeError:
                continue
            times = [run["result"]["gpu_ms"]["median"] for run in report.get("runs", []) if isinstance(run.get("result", {}).get("gpu_ms"), dict)]
            if times:
                series.setdefault(Path(f).stem, []).append({"commit": commit, "time": ctime, "subject": subject, "median_gpu_ms": statistics.median(times), "scenes": len(times)})
    return series


def lines(path):
    path = Path(path)
    return [json.loads(line) for line in path.read_text().splitlines() if line.strip()] if path.exists() else []


def subjects(checkout, commits):
    """The commit time and subject of each commit, where the checkout has it."""
    out = {}
    for commit in set(commits):
        try:
            ctime, subject = git(checkout, "log", "-1", "--format=%ct\x02%s", commit).strip().split("\x02", 1)
            out[commit] = (int(ctime), subject)
        except subprocess.CalledProcessError:
            out[commit] = (0, "not in this checkout")
    return out


def flag(values, worse, noise=None):
    """Whether the last value is worse than the median of the ones before it by more than the noise."""
    values = [v for v in values if v is not None]
    if len(values) < 2:
        return None
    base = statistics.median(values[-1 - BASELINE:-1])
    limit = NOISE_TIMES * noise if noise else COUNT_LIMIT * abs(base)
    change = (values[-1] - base) * worse
    return {"baseline": base, "latest": values[-1], "limit": limit} if change > limit else None


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    checkout = os.environ.get("BUILD_WORKSPACE_DIRECTORY", ".")
    parser.add_argument("--checkout", default=checkout, help="the checkout whose history is read")
    parser.add_argument("--out", default=os.path.expanduser("~/.local/state/ezfs/cost-map/trends.html"), help="the page to write")
    args = parser.parse_args()
    root = Path(args.checkout)
    model_path = root / "perf/deck-flights/model.json"
    model = json.loads(model_path.read_text()) if model_path.exists() else None

    scenes = gallery(args.checkout, model)
    costmap = lines(root / "perf/costmap/trend.jsonl")
    deck = lines(root / "perf/deck-flights/trend.jsonl")
    known = subjects(args.checkout, [l["commit"] for l in costmap] + [l["build"]["commit"] for l in deck if l.get("build")])
    for l in costmap:
        l["ctime"], l["subject"] = known[l["commit"]]
    for l in deck:
        if l.get("build"):
            l["ctime"], l["subject"] = known[l["build"]["commit"]]

    flags = []
    if scenes:
        for measure in RECORD_MEASURES + ["deck_gpu_ms"]:
            for name, pick in (("median", lambda v: statistics.median(v)), ("worst", max)):
                found = flag([pick(v) if (v := [r[measure] for r in p["scenes"].values() if r.get(measure) is not None]) else None for p in scenes], +1)
                if found:
                    flags.append({"where": f"gallery, all scenes ({name})", "measure": measure, **found})
        for scene in scenes[-1]["scenes"]:
            for measure in RECORD_MEASURES + ["deck_gpu_ms"]:
                found = flag([p["scenes"].get(scene, {}).get(measure) for p in scenes], +1)
                if found:
                    flags.append({"where": f"gallery {scene}", "measure": measure, "scene": True, **found})
    for key in sorted({k for l in costmap for k in l.get("maps", {})}):
        worse = -1 if key.split("@")[0] in ("deck/fps", "deck/scale", "deck/reach") else +1
        for stat in ("mean", "p95", "worst"):
            found = flag([l["maps"].get(key, {}).get(stat) for l in costmap], worse)
            if found:
                flags.append({"where": f"cost map {key}", "measure": stat, **found})
    measured = [l for l in deck if l.get("status") == "measured"]
    for route in sorted({l["route"] for l in measured}):
        runs = [l for l in measured if l["route"] == route]
        for measure, worse in (("p50_ms", 1), ("p95_ms", 1), ("p99_ms", 1), ("rate", -1), ("scale", -1), ("reach", -1), ("rung", 1)):
            spreads = [l["spread"].get(measure) for l in runs if l.get("spread", {}).get(measure) is not None]
            noise = statistics.median(spreads) if spreads else None
            found = flag([l["median"].get(measure) for l in runs], worse, noise=max(noise or 0.0, 1e-9) if spreads else None)
            if found:
                flags.append({"where": f"Deck {route}", "measure": measure, **found})

    data = {
        "gallery": scenes,
        "measures": RECORD_MEASURES + (["deck_gpu_ms"] if model else []),
        "costmap": costmap,
        "deck": deck,
        "devices": devices(args.checkout),
        "flags": flags,
        "model": bool(model),
    }
    template = (Path(__file__).absolute().parent / "trends.html").read_text()
    page = template.replace("/*DATA*/null", json.dumps(data, separators=(",", ":")))
    Path(args.out).parent.mkdir(parents=True, exist_ok=True)
    Path(args.out).write_text(page)
    print(f"trends: {args.out}; {len(scenes)} gallery commits, {len(costmap)} cost maps, {len(measured)} Deck route runs; {len(flags)} flagged")


if __name__ == "__main__":
    main()
