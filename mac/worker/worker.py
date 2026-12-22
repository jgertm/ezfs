#!/usr/bin/python3
"""The Mac as a remote execution worker of BuildBuddy.

Runs BuildBuddy's executor in a sandbox, and watches whether somebody uses
the Mac. An action waits in `when_idle.py` (deck/worker/) while the state
file says `busy`.

macOS has Python 3.9 with its command line tools: this program uses only
them and the standard library. The launch agent ezfs.mac-worker.plist
starts it.
"""

import argparse
import ctypes
import os
import signal
import subprocess
import sys
import time
from pathlib import Path

LOOK = 0.25  # s between looks at the input
LOOK_POWER = 5.0  # s between looks at the power and the display
QUIET = 60.0  # s without input before the Mac is idle
STOP = 10.0  # s that the executor has to stop

# CGEventTypes.h and CGEventSource.h of the macOS SDK.
HID_SYSTEM_STATE = 1  # kCGEventSourceStateHIDSystemState
ANY_INPUT = 0xFFFFFFFF  # kCGAnyInputEventType


def quiet_time():
    """Gives the function that tells how long nobody used an input device, s."""
    graphics = ctypes.CDLL("/System/Library/Frameworks/ApplicationServices.framework/ApplicationServices")
    since = graphics.CGEventSourceSecondsSinceLastEventType
    since.argtypes, since.restype = [ctypes.c_int32, ctypes.c_uint32], ctypes.c_double
    return lambda: since(HID_SYSTEM_STATE, ANY_INPUT)


def on_power(batt):
    """Whether `pmset -g batt` tells of external power."""
    return "'AC Power'" in batt


def display_held(assertions):
    """Whether `pmset -g assertions` tells of a program that keeps the display on, as a video or a call does.

    `caffeinate` in a shell does it too, for hours: it does not say that
    somebody looks.
    """
    return any(" PreventUserIdleDisplaySleep named: " in line and "(caffeinate): " not in line for line in assertions.splitlines())


def verdict(*, power, display, quiet):
    """The state of the Mac, as the state file has it."""
    if not power:
        return "busy: on battery power"
    if display:
        return "busy: a program keeps the display on"
    if quiet < QUIET:
        return "busy: the Mac is in use"
    return "idle"


def pmset(what):
    return subprocess.run(["/usr/bin/pmset", "-g", what], capture_output=True, text=True, check=True).stdout


def write_state(path, state):
    """Replaces the state file in one step."""
    new = path.with_suffix(".new")
    new.write_text(state + "\n")
    os.replace(new, path)


def environment(root):
    """The executor's: its key, and a home of its own."""
    key = dict(line.split("=", 1) for line in (root / "key.env").read_text().splitlines())
    return {"HOME": str(root / "work/home"), "PATH": "/usr/bin:/bin:/usr/sbin:/sbin", **key}


def stop_commands(root):
    """Stops the commands of an executor that has ended: they are not its children."""
    subprocess.run(["/usr/bin/pkill", "-TERM", "-f", str(root / "bin/when_idle.py")], check=False)


def serve(root):
    for name in ("state", "work/home"):
        (root / name).mkdir(parents=True, exist_ok=True)
    path = root / "state/state"
    said = "busy: the worker starts"
    write_state(path, said)
    stop_commands(root)
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(0))
    quiet = quiet_time()
    executor = subprocess.Popen(
        ["/usr/bin/sandbox-exec", "-D", f"ROOT={root}", "-f", root / "sandbox.sb", root / "bin/executor", f"--config_file={root / 'executor.yaml'}"],
        env=environment(root),
        cwd=root / "work",
    )
    looked = float("-inf")
    try:
        while executor.poll() is None:
            if time.monotonic() - looked >= LOOK_POWER:
                power, display = on_power(pmset("batt")), display_held(pmset("assertions"))
                looked = time.monotonic()
            state = verdict(power=power, display=display, quiet=quiet())
            if state != said:
                print(f"worker: {state}", flush=True)
                write_state(path, state)
                said = state
            time.sleep(LOOK)
        sys.exit(f"worker: the executor stopped with status {executor.returncode}")
    finally:
        write_state(path, "busy: the worker is stopped")
        executor.terminate()
        try:
            executor.wait(STOP)
        except subprocess.TimeoutExpired:
            executor.kill()
        stop_commands(root)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parent.parent, help="the worker's directory")
    serve(parser.parse_args().root)


if __name__ == "__main__":
    main()
