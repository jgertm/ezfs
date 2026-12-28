"""Say which display the Deck shows its picture on, as key=value lines (check.sh).

`display`: On if a display that is connected and enabled is awake, else Off. Then of that display
`connector`: its name in the kernel, as eDP-1, the Deck's own panel, or DP-1 on a dock; `resolution`: the
first mode that it offers, which gamescope takes; `screen`: the size that gamescope gives a game with a full
screen; `refresh`: its rate now, Hz. A dock turns the Deck's own panel off: it is then connected and not enabled.
It changes nothing and does not ask the displays again what they are.
"""

import argparse
import re
import subprocess
from pathlib import Path


def read(path):
    try:
        return path.read_text().strip()
    except OSError:
        return ""


def awake(drm):
    """The connectors in `drm` (/sys/class/drm) that show a picture: connected, enabled and on."""
    found = [d for d in sorted(drm.glob("card*-*"))
             if [read(d / name) for name in ("status", "enabled", "dpms")] == ["connected", "enabled", "On"]]
    return [(d.name.split("-", 1)[1], (read(d / "modes").splitlines() or ["unknown"])[0]) for d in found]


def screen(xrandr):
    """The size and the rate that `xrandr --current` marks as in use, or Nones."""
    line = next((line.split() for line in xrandr.splitlines() if "*" in line), None)
    return (line[0], next(word for word in line if "*" in word).strip("*+")) if line else (None, None)


def feedback(xprop):
    """The display's rate as gamescope says it (native/src/gamescope.rs), or None."""
    found = re.search(r"GAMESCOPE_DISPLAY_REFRESH_RATE_FEEDBACK\(CARDINAL\) = (\d+)", xprop)
    return found.group(1) if found else None


def lines(connectors, xrandr, xprop):
    size, rate = screen(xrandr)
    return {
        "display": "On" if connectors else "Off",
        "connector": "+".join(name for name, _ in connectors),
        "resolution": "+".join(mode for _, mode in connectors),
        "screen": size or "",
        "refresh": feedback(xprop) or rate or "",
    }


def output(*command):
    try:
        return subprocess.run(command, capture_output=True, text=True, timeout=10).stdout
    except (OSError, subprocess.TimeoutExpired):
        return ""


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--drm", type=Path, default=Path("/sys/class/drm"), help="the kernel's directory of displays")
    args = parser.parse_args()
    said = lines(awake(args.drm), output("xrandr", "--current"), output("xprop", "-root", "GAMESCOPE_DISPLAY_REFRESH_RATE_FEEDBACK"))
    for key, value in said.items():
        print(f"{key}={value}")


if __name__ == "__main__":
    main()
