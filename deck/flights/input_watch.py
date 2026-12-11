"""Count the input events of the Deck's controls for a time, without taking them.

Prints `input_keys=N` and `input_moves=N`: buttons and keys pressed or let
go, and stick, trigger, or pad movements. Motion sensors are not read.
The program reads the event devices that the user may read. It does not grab them.
"""

import argparse
import os
import select
import struct
import time
from pathlib import Path

# struct input_event on x86-64: time (two longs), type, code, value.
EVENT = struct.Struct("llHHi")
EV_KEY, EV_ABS = 1, 3
# INPUT_PROP_ACCELEROMETER, linux/input-event-codes.h.
ACCELEROMETER = 6


def watched():
    """The event devices of controls: readable, with keys or axes, not motion sensors."""
    for node in sorted(Path("/dev/input").glob("event*")):
        device = Path("/sys/class/input") / node.name / "device"
        try:
            properties = int((device / "properties").read_text().split()[-1], 16)
            name = (device / "name").read_text().strip()
        except (OSError, ValueError, IndexError):
            continue
        if properties >> ACCELEROMETER & 1 or name in ("Power Button", "Lid Switch") or not os.access(node, os.R_OK):
            continue
        yield node


def count(seconds):
    files = [os.open(node, os.O_RDONLY | os.O_NONBLOCK) for node in watched()]
    keys = moves = 0
    end = time.monotonic() + seconds
    while (left := end - time.monotonic()) > 0:
        ready, _, _ = select.select(files, [], [], left)
        for fd in ready:
            try:
                data = os.read(fd, EVENT.size * 64)
            except BlockingIOError:
                continue
            for offset in range(0, len(data) - EVENT.size + 1, EVENT.size):
                _, _, kind, _, _ = EVENT.unpack_from(data, offset)
                keys += kind == EV_KEY
                moves += kind == EV_ABS
    for fd in files:
        os.close(fd)
    return keys, moves


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("seconds", type=float)
    args = parser.parse_args()
    keys, moves = count(args.seconds)
    print(f"input_keys={keys}")
    print(f"input_moves={moves}")


if __name__ == "__main__":
    main()
