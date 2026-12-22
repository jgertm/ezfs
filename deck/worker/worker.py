#!/usr/bin/python3
"""The Steam Deck as a remote execution worker of BuildBuddy.

Runs BuildBuddy's executor in a sandbox, and watches whether somebody
uses the Deck. The executor stays connected while the Deck is awake.
An action waits in `when_idle.py` while the state file says `busy`.

SteamOS has Python, bubblewrap and systemd: this program uses only them
and the standard library. The service deck-worker.service starts it.
"""

import argparse
import os
import select
import signal
import struct
import subprocess
import sys
import time
from pathlib import Path

LOOK = 0.25  # s between looks at the power and the programs
LOOK_IN_GAME = 2.0  # s, the same while a game runs, which needs the CPU more
QUIET = 60.0  # s without input before the Deck is idle
RESCAN = 5.0  # s between looks for new input devices

# struct input_event on x86-64: time (two longs), type, code, value.
EVENT = struct.Struct("llHHi")
EV_KEY, EV_REL, EV_ABS = 1, 2, 3
# INPUT_PROP_ACCELEROMETER, linux/input-event-codes.h.
ACCELEROMETER = 6

# A report of the Deck's controls: `steam_do_deck_input_event` and the
# comment before it in the kernel's drivers/hid/hid-steam.c. Type 9 in
# byte 2; the buttons from byte 8, with the touch of the pads and the
# sticks; four stick axes from byte 48. Steam reads the controls in this
# form, so the event devices are silent when Steam has them.
DECK_STATE = 9
BUTTONS = struct.Struct("<Q")
STICKS = struct.Struct("<4h")
# A stick at rest reads up to 1,102 of 32,767 on the user's Deck.
STICK_MOVED = 6000

# Where the sandbox has the directories that the actions use.
INSIDE = Path("/home/worker")


def report_is_input(report):
    """Whether a raw report of the Deck's controls shows a hand on them."""
    if len(report) != 64 or report[2] != DECK_STATE:
        return False
    return BUTTONS.unpack_from(report, 8)[0] != 0 or any(abs(v) > STICK_MOVED for v in STICKS.unpack_from(report, 48))


def events_are_input(data):
    """Whether events of an event device have a key, a movement or an axis."""
    return any(kind in (EV_KEY, EV_REL, EV_ABS) for _, _, kind, _, _ in EVENT.iter_unpack(data[: len(data) // EVENT.size * EVENT.size]))


def verdict(*, power, game, program, quiet):
    """The state of the Deck, as the state file has it."""
    if not power:
        return "busy: on battery power"
    if game:
        return "busy: a game runs"
    if program:
        return f"busy: {program} runs"
    if quiet < QUIET:
        return "busy: the controls are in use"
    return "idle"


class Inputs:
    """The input devices that the user may read. They are not taken from Steam."""

    def __init__(self):
        self.files = {}
        self.scanned = float("-inf")

    @staticmethod
    def devices():
        """Each device to watch, with what says whether its data is input."""
        for node in sorted(Path("/dev/input").glob("event*")):
            device = Path("/sys/class/input") / node.name / "device"
            try:
                properties = int((device / "properties").read_text().split()[-1], 16)
                name = (device / "name").read_text().strip()
            except (OSError, ValueError, IndexError):
                continue
            if not properties >> ACCELEROMETER & 1 and name != "Lid Switch":
                yield node, events_are_input
        for node in sorted(Path("/dev").glob("hidraw*")):
            try:
                about = (Path("/sys/class/hidraw") / node.name / "device/uevent").read_text()
            except OSError:
                continue
            if "Valve" in about:
                yield node, report_is_input
            elif "FTS3528" in about:
                # The touchscreen, which sends a report only for a touch.
                yield node, bool

    def scan(self, now):
        if now - self.scanned < RESCAN:
            return
        self.scanned = now
        open_nodes = {node for node, _ in self.files.values()}
        for node, is_input in self.devices():
            if node not in open_nodes and os.access(node, os.R_OK):
                try:
                    self.files[os.open(node, os.O_RDONLY | os.O_NONBLOCK)] = (node, is_input)
                except OSError as e:
                    print(f"worker: {node}: {e}", flush=True)

    def used(self):
        """Reads all that has arrived. Whether any of it is input."""
        used = False
        for fd in select.select(list(self.files), [], [], 0)[0]:
            _, is_input = self.files[fd]
            try:
                while data := os.read(fd, EVENT.size * 64):
                    used |= is_input(data)
            except BlockingIOError:
                pass
            except OSError:
                # The device has gone.
                os.close(fd)
                del self.files[fd]
        return used


def on_power():
    """Whether the Deck has external power."""
    try:
        return Path("/sys/class/power_supply/ACAD/online").read_text().strip() == "1"
    except OSError:
        return False


def programs(own):
    """Whether Steam runs a game, and the name of an ezfs program that is not the worker's.

    `own` is the control group of the worker, which has the actions too.
    """
    game, program = False, None
    for process in Path("/proc").glob("[0-9]*"):
        try:
            command = (process / "cmdline").read_bytes().split(b"\0")
            if Path(os.fsdecode(command[0])).name == "reaper" and b"SteamLaunch" in command:
                game = True
            name = Path(os.fsdecode(command[0])).name
            if name.startswith("ezfs-native") and own not in (process / "cgroup").read_text():
                program = name
        except (OSError, IndexError):
            continue
    return game, program


def write_state(path, state):
    """Replaces the state file in one step."""
    new = path.with_suffix(".new")
    new.write_text(state + "\n")
    os.replace(new, path)


def sandbox(root):
    """The executor in bubblewrap.

    The system is read-only. /home and the user's runtime directory are
    empty but for the worker's own directories: an action does not see
    Steam, the games or the installed ezfs. /dev has the GPU. The user is
    root only inside, which mounting the lazy inputs (FUSE) needs.
    """
    return [
        "bwrap", "--unshare-user", "--uid", "0", "--gid", "0", "--cap-add", "CAP_SYS_ADMIN",
        "--unshare-pid", "--unshare-ipc", "--die-with-parent",
        "--ro-bind", "/", "/", "--dev-bind", "/dev", "/dev", "--proc", "/proc",
        "--tmpfs", "/tmp", "--tmpfs", "/home", "--tmpfs", "/run/user", "--tmpfs", "/run/media", "--tmpfs", "/run/dbus",
        "--ro-bind", str(root / "bin"), str(INSIDE / "bin"),
        "--ro-bind", str(root / "state"), str(INSIDE / "state"),
        "--ro-bind", str(root / "executor.yaml"), str(INSIDE / "executor.yaml"),
        "--bind", str(root / "work"), str(INSIDE / "work"),
        "--bind", str(root / "shaders"), str(INSIDE / "shaders"),
        str(INSIDE / "bin/executor"), f"--config_file={INSIDE / 'executor.yaml'}",
    ]  # fmt: skip


def serve(root):
    for name in ("state", "work", "shaders"):
        (root / name).mkdir(exist_ok=True)
    path = root / "state/state"
    # Busy until the controls have been quiet.
    said = "busy: the worker starts"
    write_state(path, said)
    own = Path("/proc/self/cgroup").read_text().strip().rsplit(":", 1)[-1]
    executor = subprocess.Popen(sandbox(root))
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(0))
    inputs = Inputs()
    last_input = time.monotonic()
    try:
        while executor.poll() is None:
            now = time.monotonic()
            inputs.scan(now)
            if inputs.used():
                last_input = now
            game, program = programs(own)
            state = verdict(power=on_power(), game=game, program=program, quiet=now - last_input)
            if state != said:
                print(f"worker: {state}", flush=True)
                write_state(path, state)
                said = state
            time.sleep(LOOK_IN_GAME if game else LOOK)
        sys.exit(f"worker: the executor stopped with status {executor.returncode}")
    finally:
        write_state(path, "busy: the worker is stopped")
        executor.kill()


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parent.parent, help="the worker's directory")
    serve(parser.parse_args().root)


if __name__ == "__main__":
    main()
