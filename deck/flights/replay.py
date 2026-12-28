"""Replay a window of a flight from its session record (record/README.md).

Give a time, local unless it has a zone, and a window around it. The command finds the session that covers
the window, prints what the window shows, and cuts the record to the output directory. It then replays the
window: on the Deck with the session's own build (the default), or on SwiftShader with
this checkout's build, or not at all (`--on summary`).
"""

import argparse
import datetime
import json
import os
import shlex
import shutil
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).absolute().parent
sys.path.insert(0, str(HERE))
sys.path.insert(0, str(HERE.parent.parent))

import frames  # noqa: E402
import run  # noqa: E402
from native import deploy  # noqa: E402

STATE = Path(os.path.expanduser("~/.local/state/ezfs"))
# Where //server keeps the records that devices send, and where --fetch copies the Deck's.
RECORDS = [STATE / "records", STATE / "deck-records"]
# Where the Deck keeps its records and the builds that its sessions used (native/src/record.rs).
DECK_RECORDS = ".local/share/ezfs/records/"
DECK_BUILDS = ".local/share/ezfs/builds"
SCRIPTS = ("check.sh", "display.py", "input_watch.py", "replay.sh")


def parse_time(text, now=None):
    """POSIX ms of `text`: ISO 8601 with or without a zone (local without), a time of today, or POSIX ms."""
    text = text.strip()
    if text.isdigit():
        return float(text)
    now = now or datetime.datetime.now().astimezone()
    try:
        moment = datetime.datetime.fromisoformat(text.replace("Z", "+00:00"))
    except ValueError:
        moment = datetime.datetime.combine(now.date(), datetime.time.fromisoformat(text))
    if moment.tzinfo is None:
        moment = moment.astimezone()
    return moment.timestamp() * 1000.0


def seconds(text):
    """Seconds of `10`, `10s`, or `2m`."""
    text = text.strip()
    return float(text[:-1]) * 60 if text.endswith("m") else float(text.rstrip("s"))


def replay_args(args):
    """The native program's arguments for the replay, beside --replay, --from and --to."""
    out = []
    if args.stills:
        out += ["--stills", ",".join(str(int(parse_time(t))) for t in args.stills.split(","))]
    if args.clip_every:
        out += ["--clip-every", str(args.clip_every)]
    if args.video:
        out += ["--video", "window.mp4"]
    if args.level:
        out += ["--replay-level", args.level]
    if args.live:
        out += ["--live"]
    if args.size:
        out += ["--size", args.size]
    if args.query:
        out += ["--replay-query", args.query]
    return out


def fetch(host, source, into):
    """Copies the Deck's session records in `source` to `into`; reads only on the Deck."""
    into.mkdir(parents=True, exist_ok=True)
    done = subprocess.run(["rsync", "-rt", "--exclude=*.part", "--exclude=*.sent", "-e", " ".join(run.SSH), f"{host}:{source.rstrip('/')}/", f"{into}/"])
    if done.returncode:
        sys.exit(f"replay: the Deck's records were not copied (rsync exit {done.returncode})")


def on_deck(args, out, window):
    host, directory = args.host, args.directory.strip("/")
    if directory in ("Games/ezfs", "Games/ezfs-flights", "Games", "") or directory.startswith(("/", "..")):
        sys.exit("replay: use a directory of its own on the Deck, not the installed game's or the timed flights'")
    run.ssh(host, f"mkdir -p {shlex.quote(directory)}", timeout=20)
    for name in SCRIPTS:
        done = run.ssh(host, f"cat > {shlex.quote(directory)}/{name}", input=(HERE / name).read_text(), timeout=30)
        if done.returncode:
            sys.exit(f"replay: the Deck is unreachable: {done.stderr.strip()}")
    state, error = run.check(host, directory)
    reason = error or run.unfit(state)
    if reason:
        sys.exit(f"replay: not on the Deck now: {reason}")
    if args.program:
        program = args.program
    elif args.build == "session":
        release = window.get("release")
        if not release:
            sys.exit("replay: the session names no release (not the installed game): use --build checkout")
        program = f"{DECK_BUILDS}/{release}/ezfs-native"
        kept = run.ssh(host, f"test -e {shlex.quote(DECK_BUILDS)}/{shlex.quote(release)}/.complete", timeout=20)
        if kept.returncode:
            sys.exit(f"replay: build gone: the Deck no longer keeps release {release}, the session's build. "
                     "The program deletes a kept build that passes the builds' cap, oldest first (native/src/record.rs, BUILDS_CAP); "
                     "its native.log says when. The record is still here. Replay it with this checkout's build, "
                     "which is not the session's: --on software, or --build checkout on the Deck")
    else:
        print(f"replay: copying this checkout's program and site to {host}:{directory}/build", file=sys.stderr)
        deploy.sync(host, f"{directory}/build", jobs=4)
        program = f"{directory}/build/ezfs-native"
    session = window["session"]
    remote = f"{directory}/{session}"
    run.ssh(host, f"rm -rf {shlex.quote(remote)} && mkdir -p {shlex.quote(remote)}", timeout=20)
    subprocess.run(["scp", "-q", "-r", "-o", "BatchMode=yes", str(out / "record"), f"{host}:{remote}/record"], check=True)
    command = ["bash", f"{directory}/replay.sh", program, f"{remote}/record", str(int(window["from"])), str(int(window["to"])), *replay_args(args)]
    print(f"replay: on the Deck: {' '.join(command)}", file=sys.stderr)
    done = run.ssh(host, " ".join(shlex.quote(c) for c in command), timeout=1600)
    subprocess.run(["scp", "-q", "-r", "-o", "BatchMode=yes", f"{host}:{remote}/out", str(out / "deck")], check=False)
    print(f"replay: exit {done.returncode}; the Deck's frames.csv, replay.json and pictures are in {out / 'deck'}", file=sys.stderr)
    print(f"replay: {result(state, out / 'deck')}", file=sys.stderr)
    return done.returncode


def result(state, deck):
    """What the Deck showed the replay on and the size it was drawn at, in words; also written to
    `shown.json` beside the results in `deck`."""
    log = deck / "native.log"
    times = next((path for path in (deck / "timing/flight.csv", deck / "timing/frames.csv") if path.exists()), None)
    # A replay at recorded levels names its own interval beside the recorded one.
    rows = [{**row, "interval_ms": row.get("interval_ms", row.get("replay_interval_ms"))} for row in frames.rows(times.read_text())] if times else []
    shown = frames.shown(state, frames.device(log.read_text(errors="replace") if log.exists() else ""), rows)
    if deck.exists():
        (deck / "shown.json").write_text(json.dumps(shown) + "\n")
    return frames.shown_line(shown)


def on_bazel(args, out, checkout):
    """Puts the cut record where //native:replay_window reads it, and gives the command to run it."""
    target = checkout / "native/replays/window"
    shutil.rmtree(target, ignore_errors=True)
    shutil.copytree(out / "record", target)
    command = ["bazelisk", "test", "//native:replay_window", "--nocache_test_results", f"--test_env=REPLAY_ARGS={json.dumps(replay_args(args))}"]
    print("replay: run this, then read bazel-testlogs/native/replay_window/test.outputs/:", file=sys.stderr)
    print(" ".join(shlex.quote(c) for c in command))
    return 0


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("at", help="the time: 2026-12-13T14:05:30 (local), 14:05:30 (today, local), ...Z or +01:00 (that zone), or POSIX ms")
    parser.add_argument("--window", default="10s", help="the window before and after the time: 10s, 1m")
    parser.add_argument("--before", help="the window before the time, in place of --window")
    parser.add_argument("--after", help="the window after the time, in place of --window")
    parser.add_argument("--on", choices=["deck", "software", "summary"], default="deck",
                        help="where to replay: the Deck with the session's build; SwiftShader with this checkout's build; nowhere")
    parser.add_argument("--records", action="append", help="a directory of session records; by default the server's and the Deck's copies")
    parser.add_argument("--fetch", action="store_true", help="copy the Deck's records first (reads only)")
    parser.add_argument("--stills", help="times to write a still at, separated by commas, as the time")
    parser.add_argument("--clip-every", type=int, help="write every Nth frame of the window as a clip")
    parser.add_argument("--video", action="store_true", help="with --on deck: write a video of the window, window.mp4")
    parser.add_argument("--level", help="hold this level, not the recorded ones: SCALE,RUNG,RATE,REACH")
    parser.add_argument("--live", action="store_true", help="with --on deck: fly the recorded inputs at the Deck's own pace, at the levels its controller chooses (native/src/live.rs)")
    parser.add_argument("--size", help="with --on deck: draw at WIDTHxHEIGHT, and not at the display's own size: 1280x800 on a dock compares with the Deck in the hand")
    parser.add_argument("--query", help="add these words to the recorded address, for a debug view")
    parser.add_argument("--build", choices=["session", "checkout"], default="session", help="on the Deck: the session's own build, or this checkout's")
    parser.add_argument("--program", help="on the Deck: this program, relative to its home, as Games/ezfs-flights/ezfs-native for a timed flight's record")
    parser.add_argument("--deck-records", default=DECK_RECORDS, help="with --fetch: the Deck's records directory, relative to its home; Games/ezfs-flights/records for the timed flights'")
    parser.add_argument("--host", default="deck@steamdeck.local", help="SSH destination of the Deck")
    parser.add_argument("--directory", default="Games/ezfs-replays", help="the replays' directory on the Deck, relative to its home")
    parser.add_argument("--out", help="where the cut record and the results go; by default ~/.local/state/ezfs/replays/<time>")
    args = parser.parse_args()
    if args.video and args.on != "deck":
        parser.error("--video needs --on deck")
    if args.live and (args.on == "software" or args.stills or args.clip_every or args.video or args.level):
        parser.error("--live is a flight on the Deck at its own levels: no pictures, no --level")
    checkout = os.environ.get("BUILD_WORKSPACE_DIRECTORY")
    if not checkout:
        parser.error("run with bazelisk run //deck/flights:replay")
    at = parse_time(args.at)
    before, after = seconds(args.before or args.window), seconds(args.after or args.window)
    window = (at - before * 1000.0, at + after * 1000.0)
    stamp = datetime.datetime.now(datetime.timezone.utc).strftime("%Y%m%dT%H%M%SZ")
    out = Path(args.out or STATE / "replays" / stamp).absolute()
    shutil.rmtree(out / "record", ignore_errors=True)
    out.mkdir(parents=True, exist_ok=True)
    records = [Path(r) for r in args.records] if args.records else RECORDS
    if args.fetch:
        fetch(args.host, args.deck_records, STATE / "deck-records" / args.host.split("@")[-1].split(".")[0])
    tool = HERE.parent.parent / "record/window"
    found = subprocess.run([str(tool), "--from", str(int(window[0])), "--to", str(int(window[1])), "--cut", str(out / "record"),
                            *[a for r in records for a in ("--records", str(r))]])
    if found.returncode:
        sys.exit(found.returncode)
    info = json.loads((out / "record/window.json").read_text())
    if args.on == "summary":
        return 0
    if args.on == "deck":
        return on_deck(args, out, info)
    return on_bazel(args, out, Path(checkout))


if __name__ == "__main__":
    sys.exit(main())
