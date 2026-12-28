"""The display that the Deck shows its picture on, from the files and lines of a Deck in the hand and of one on a dock
(2026-12-28), and what a result says of it."""

import json
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).absolute().parent))

import display  # noqa: E402
import frames  # noqa: E402
import replay  # noqa: E402
import run  # noqa: E402

PANEL = {"status": "connected", "enabled": "enabled", "dpms": "On", "modes": "800x1280"}
PANEL_OFF = {**PANEL, "enabled": "disabled", "dpms": "Off"}
TELEVISION = {"status": "connected", "enabled": "enabled", "dpms": "On", "modes": "3840x2160\n4096x2160\n1920x1080"}
NOTHING = {"status": "disconnected", "enabled": "disabled", "dpms": "Off", "modes": ""}
WRITEBACK = {"status": "unknown", "enabled": "disabled", "dpms": "On", "modes": ""}
XRANDR = "gamescope connected {0}+0+0 (normal left inverted right x axis y axis) 0mm x 0mm\n   {0}     {1}*+\n"
XPROP = "GAMESCOPE_DISPLAY_REFRESH_RATE_FEEDBACK(CARDINAL) = {}\n"
LOG = """2026-12-28T17:26:08Z 2.340 gpu: AMD Custom GPU 0932 (RADV VANGOGH) on vulkan, radv Mesa 26.2.0-devel (git-794b26a23d), 800x600, AutoVsync
2026-12-28T17:26:08Z 2.341 display: 60.00 Hz, the panel's as gamescope says; the monitor says 59.96 Hz
2026-12-28T17:26:08Z 2.341 window: shown
2026-12-28T17:26:08Z 2.341 window: {}
"""
FIT = {"ac": "1", "games": "0", "focused": "769"}


def state(panel, external, size, rate, feedback):
    with tempfile.TemporaryDirectory() as root:
        for name, files in {"card0-eDP-1": panel, "card0-DP-1": external, "card0-Writeback-1": WRITEBACK}.items():
            (Path(root) / name).mkdir()
            for file, text in files.items():
                (Path(root) / name / file).write_text(text + "\n")
        (Path(root) / "card0").mkdir()
        return {**FIT, **display.lines(display.awake(Path(root)), XRANDR.format(size, rate), XPROP.format(feedback))}


HAND = state(PANEL, NOTHING, "1280x800", "89.89", 90)
DOCK = state(PANEL_OFF, TELEVISION, "1920x1080", "59.96", 60)


class Display(unittest.TestCase):
    def test_in_the_hand(self):
        self.assertEqual({k: HAND[k] for k in ("display", "connector", "resolution", "screen", "refresh")},
                         {"display": "On", "connector": "eDP-1", "resolution": "800x1280", "screen": "1280x800", "refresh": "90"})

    def test_on_a_dock(self):
        self.assertEqual({k: DOCK[k] for k in ("display", "connector", "resolution", "screen", "refresh")},
                         {"display": "On", "connector": "DP-1", "resolution": "3840x2160", "screen": "1920x1080", "refresh": "60"})

    def test_a_deck_is_fit_with_either_and_not_asleep(self):
        self.assertIsNone(run.unfit(HAND))
        self.assertIsNone(run.unfit(DOCK))
        asleep = state(PANEL_OFF, NOTHING, "1280x800", "89.89", 90)
        self.assertIn("display asleep", run.unfit(asleep))
        self.assertIn("display asleep", run.unfit(state(PANEL_OFF, {**TELEVISION, "dpms": "Off"}, "1920x1080", "59.96", 60)))

    def test_without_an_x_server(self):
        self.assertEqual(display.lines([("eDP-1", "800x1280")], "", ""),
                         {"display": "On", "connector": "eDP-1", "resolution": "800x1280", "screen": "", "refresh": ""})


class Result(unittest.TestCase):
    """The line that each result carries: the display, and the size that the picture was drawn at."""

    def test_on_a_dock_at_full_screen(self):
        rows = [{"scale": 1.0, "interval_ms": 100.0}, {"scale": 0.75, "interval_ms": 900.0}]
        got = frames.shown(DOCK, frames.device(LOG.format("1920x1080")), rows)
        self.assertEqual(got, {"docked": True, "connector": "DP-1", "resolution": "3840x2160", "refresh": "60.00", "window": "1920x1080",
                               "scale": [0.75, 0.775, 1.0], "drawn": "1488x837"})
        self.assertEqual(frames.shown_line(got), "docked: display DP-1, 3840x2160 at 60.00 Hz; window 1920x1080; drawn at 1488x837 on average (scale 0.775, from 0.750 to 1.000)")

    def test_in_the_hand(self):
        # The panel's rate in the flight, not the one before it.
        got = frames.shown(HAND, frames.device(LOG.format("1280x800")), [{"scale": 1.0, "interval_ms": 16.7}])
        self.assertTrue(frames.shown_line(got).startswith("handheld: display eDP-1, 800x1280 at 60.00 Hz; window 1280x800; drawn at 1280x800"))

    def test_what_is_not_known_is_said(self):
        self.assertEqual(frames.shown_line(frames.shown({}, frames.device(""), [])),
                         "display unknown, unknown at unknown Hz; window unknown; drawn at unknown")

    def test_a_replay_says_it_from_its_files(self):
        for name, head, row in (("flight.csv", "seconds,interval_ms,scale", "1.0,16.7,0.8125"),
                                ("frames.csv", "recorded_interval_ms,replay_interval_ms,scale", "20.0,16.7,0.8125")):
            with tempfile.TemporaryDirectory() as root:
                deck = Path(root)
                (deck / "timing").mkdir()
                (deck / "native.log").write_text(LOG.format("1280x800"))
                (deck / "timing" / name).write_text(f"{head}\n{row}\n")
                said = replay.result(DOCK, deck)
                self.assertIn("window 1280x800; drawn at 1040x650 on average", said)
                self.assertEqual(json.loads((deck / "shown.json").read_text())["connector"], "DP-1")


if __name__ == "__main__":
    unittest.main()
