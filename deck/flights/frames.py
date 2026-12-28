"""Summaries of a frame log (`ezfs-native --frame-log`): pure functions of plain data.

A row is one frame drawn: the time, the interval since the frame before,
the fidelity's level and load, where the aircraft was, and the GPU time
of each pass of the latest frame timed. native/src/window.rs writes it.
"""

import csv
import io
import re
import statistics

# A frame is missed where it comes later than this many frames of the held rate.
MISSED = 1.5
# The length of a segment of the track, s: run.py pairs each with counts (costmap fit).
SEGMENT = 5.0
# The level's fields, in the order the trend shows them.
LEVEL = ("rate", "scale", "rung", "reach")
# The measures of a route that the trend follows, and which way is worse.
MEASURES = {
    "p50_ms": +1, "p95_ms": +1, "p99_ms": +1, "missed_share": +1,
    "rate": -1, "scale": -1, "rung": +1, "reach": -1, "gpu_ms": +1, "cpu_ms": +1,
}


def number(text):
    try:
        return float(text)
    except (TypeError, ValueError):
        return None


def passes(text):
    """`name:ms;name:ms` as a dict."""
    pairs = (item.split(":", 1) for item in (text or "").split(";") if ":" in item)
    return {name: float(ms) for name, ms in pairs}


def rows(text):
    """The rows of a frame log, with numbers as numbers."""
    def row(raw):
        out = {key: number(value) for key, value in raw.items() if key not in ("why", "passes")}
        out["why"] = raw.get("why") or ""
        out["passes"] = passes(raw.get("passes"))
        return out
    return [row(raw) for raw in csv.DictReader(io.StringIO(text))]


def quantile(values, q):
    values = sorted(values)
    if not values:
        return None
    at = q * (len(values) - 1)
    low = int(at)
    high = min(low + 1, len(values) - 1)
    return values[low] + (values[high] - values[low]) * (at - low)


def weighted_median(pairs):
    """The median of (value, weight) pairs."""
    pairs = sorted((v, w) for v, w in pairs if v is not None and w > 0)
    total = sum(w for _, w in pairs)
    seen = 0.0
    for value, weight in pairs:
        seen += weight
        if seen >= total / 2:
            return value
    return None


def median(values):
    values = [v for v in values if v is not None]
    return statistics.median(values) if values else None


def measured(frames, warm):
    """The frames after the first `warm` seconds."""
    return [f for f in frames if f["seconds"] is not None and f["seconds"] >= warm and f["interval_ms"]]


def summary(frames):
    """Frame times, missed frames, and the level held, of measured frames."""
    if not frames:
        return {"frames": 0}
    intervals = [f["interval_ms"] for f in frames]
    missed = [f for f in frames if f["rate"] and f["interval_ms"] > MISSED * 1000.0 / f["rate"]]
    seconds = sum(intervals) / 1000.0
    held = {key: weighted_median((f[key], f["interval_ms"]) for f in frames) for key in LEVEL}
    shares = {}
    for f in frames:
        key = "/".join(f"{f[k]:g}" if f[k] is not None else "-" for k in LEVEL)
        shares[key] = shares.get(key, 0.0) + f["interval_ms"] / 1000.0
    names = sorted({name for f in frames for name in f["passes"]})
    return {
        "frames": len(frames),
        "seconds": round(seconds, 2),
        "fps": round(len(frames) / seconds, 2),
        "p50_ms": round(quantile(intervals, 0.5), 2),
        "p95_ms": round(quantile(intervals, 0.95), 2),
        "p99_ms": round(quantile(intervals, 0.99), 2),
        "missed": len(missed),
        "missed_share": round(len(missed) / len(frames), 4),
        "held": held,
        "levels": {key: round(value / seconds, 3) for key, value in sorted(shares.items(), key=lambda kv: -kv[1])[:6]},
        "cpu_ms": median(f["cpu_ms"] for f in frames),
        "gpu_ms": median(f["gpu_ms"] for f in frames),
        "passes": {name: round(median(f["passes"].get(name) for f in frames), 3) for name in names},
        "last": {key: frames[-1][key] for key in LEVEL},
    }


def segments(frames, length=SEGMENT):
    """The measured frames in pieces of `length` seconds: where the aircraft was and what a frame took."""
    pieces = {}
    for f in frames:
        pieces.setdefault(int(f["seconds"] // length), []).append(f)
    out = []
    for n, piece in sorted(pieces.items()):
        place = [f for f in piece if f["lat"] is not None]
        if not place:
            continue
        names = sorted({name for f in piece for name in f["passes"]})
        out.append({
            "from": n * length,
            "lat": median(f["lat"] for f in place),
            "lon": median(f["lon"] for f in place),
            "height_ft": median(f["height_ft"] for f in place),
            "heading": median(f["heading"] for f in place),
            **{key: weighted_median((f[key], f["interval_ms"]) for f in piece) for key in LEVEL},
            "interval_ms": median(f["interval_ms"] for f in piece),
            "cpu_ms": median(f["cpu_ms"] for f in piece),
            "gpu_ms": median(f["gpu_ms"] for f in piece),
            "passes": {name: median(f["passes"].get(name) for f in piece) for name in names},
        })
    return out


def device(log):
    """The GPU line, the last display line and the last size of the window of a native log (native/src/log.rs).

    A line of the log file is `<UTC time> <seconds since the start> <event>`. Standard error has `ezfs: <event>`.
    The program writes a new display line when the monitor's rate changes. The last line is the rate at the end.
    """
    events = []
    for line in log.splitlines():
        if line.startswith("ezfs: "):
            events.append(line[len("ezfs: "):])
        else:
            parts = line.split(" ", 2)
            if len(parts) == 3:
                events.append(parts[2])
    gpu = [e[len("gpu: "):] for e in events if e.startswith("gpu: ")]
    display = [e[len("display: "):] for e in events if e.startswith("display: ")]
    window = [e[len("window: "):] for e in events if re.fullmatch(r"window: \d+x\d+", e)]
    return {"gpu": gpu[0] if gpu else None, "display": display[-1] if display else None, "window": window[-1] if window else None}


def shown(state, device, frames):
    """What a flight was shown on and the size it was drawn at, so that a docked Deck's numbers are not taken for
    those of one in the hand. `state` is check.sh's, `device` is `device`'s, `frames` are `rows`'s. The rate is the
    one in the flight where the log has it: gamescope may change the panel's rate for a game. `scale` is the least,
    the mean over the time, and the most; the drawn size is the window's times the mean."""
    rate = re.match(r"[\d.]+", device.get("display") or "")
    connector, window = state.get("connector"), device.get("window")
    timed = [(f["scale"], f["interval_ms"]) for f in frames if f.get("scale") and f.get("interval_ms")]
    mean = sum(s * t for s, t in timed) / sum(t for _, t in timed) if timed else None
    return {
        "docked": not connector.startswith("eDP") if connector else None,
        "connector": connector or None,
        "resolution": state.get("resolution") or None,
        "refresh": rate.group(0) if rate else state.get("refresh") or None,
        "window": window,
        "scale": [round(v, 3) for v in (min(s for s, _ in timed), mean, max(s for s, _ in timed))] if timed else None,
        "drawn": "x".join(str(round(int(side) * mean)) for side in window.split("x")) if window and timed else None,
    }


def shown_line(shown):
    """`shown` in words."""
    known = {key: value or "unknown" for key, value in shown.items()}
    where = {True: "docked: ", False: "handheld: ", None: ""}[shown["docked"]]
    scale = " on average (scale {1:.3f}, from {0:.3f} to {2:.3f})".format(*shown["scale"]) if shown["scale"] else ""
    return f"{where}display {known['connector']}, {known['resolution']} at {known['refresh']} Hz; window {known['window']}; drawn at {known['drawn']}{scale}"
