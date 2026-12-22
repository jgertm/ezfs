#!/usr/bin/python3
"""Runs a command on the Deck while nobody uses it.

Waits until the Deck is idle, then starts the command. If the Deck
becomes busy, kills the command at once, waits, and starts it again from
the beginning. Exits with the status of the command.

`worker.py` writes the state to a file: `idle`, or `busy: ` and the
reason. No file means busy. The rule `run_on_deck` (defs.bzl) puts this
program in front of the command of each action.
"""

import argparse
import os
import signal
import subprocess
import sys
import time

LOOK = 0.1  # s between looks at the state


def state(path):
    try:
        with open(path) as f:
            return f.read().strip() or "busy: no state"
    except OSError:
        return "busy: no state"


def wait_until_idle(path):
    said = None
    while (now := state(path)) != "idle":
        if now != said:
            print(f"when_idle: waits, {now}", file=sys.stderr, flush=True)
            said = now
        time.sleep(LOOK)


def kill(process):
    """Kills the command and every process of its group."""
    try:
        os.killpg(process.pid, signal.SIGKILL)
    except ProcessLookupError:
        pass
    return process.wait()


def run(path, command):
    while True:
        wait_until_idle(path)
        process = subprocess.Popen(command, start_new_session=True)
        try:
            while process.poll() is None and (now := state(path)) == "idle":
                time.sleep(LOOK)
        except BaseException:
            kill(process)
            raise
        if process.returncode is not None:
            # As a shell gives it: 128 and the signal.
            return process.returncode if process.returncode >= 0 else 128 - process.returncode
        kill(process)
        print(f"when_idle: stopped the command, {now}", file=sys.stderr, flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--state", default="/home/worker/state/state", help="the file that worker.py writes")
    parser.add_argument("command", nargs="+", help="the command, after --")
    args = parser.parse_args()
    # An action that is cancelled stops its command too.
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(143))
    sys.exit(run(args.state, args.command))


if __name__ == "__main__":
    main()
