"""The worker without a Deck: a command under when_idle.py from end to end, and what counts as input."""

import struct
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path

from deck.worker import worker

WHEN_IDLE = Path(__file__).absolute().with_name("when_idle.py")


def wait_for(what, seconds=20):
    end = time.monotonic() + seconds
    while not what():
        if time.monotonic() > end:
            raise AssertionError("waited in vain")
        time.sleep(0.02)


class WhenIdle(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.dir = Path(directory.name)
        self.state = self.dir / "state"

    def start(self, script):
        process = subprocess.Popen([sys.executable, WHEN_IDLE, "--state", self.state, "--", "sh", "-c", script], cwd=self.dir)
        self.addCleanup(process.wait)
        self.addCleanup(process.terminate)
        return process

    def lines(self, name):
        try:
            return (self.dir / name).read_text().split()
        except FileNotFoundError:
            return []

    def test_a_command_waits_is_stopped_and_starts_again(self):
        # A child of the command too: it must not live on in a game.
        process = self.start("echo $$ >> started; sleep 60 & echo $! >> children; test -e finish || wait; kill $!; echo done >> ended")
        time.sleep(0.5)
        self.assertEqual(self.lines("started"), [], "no state file: busy")
        worker.write_state(self.state, "busy: a game runs")
        time.sleep(0.5)
        self.assertEqual(self.lines("started"), [])

        worker.write_state(self.state, "idle")
        wait_for(lambda: len(self.lines("children")) == 1)
        worker.write_state(self.state, "busy: the controls are in use")
        for pid in self.lines("started") + self.lines("children"):
            wait_for(lambda: not running(pid))
        self.assertIsNone(process.poll())
        self.assertEqual(self.lines("ended"), [])

        (self.dir / "finish").touch()
        worker.write_state(self.state, "idle")
        self.assertEqual(process.wait(20), 0)
        self.assertEqual((len(self.lines("started")), self.lines("ended")), (2, ["done"]))

    def test_the_status_is_the_command_s(self):
        worker.write_state(self.state, "idle")
        self.assertEqual(self.start("exit 7").wait(20), 7)
        self.assertEqual(self.start("kill -9 $$").wait(20), 137)

    def test_a_cancelled_action_stops_its_command(self):
        worker.write_state(self.state, "idle")
        process = self.start("echo $$ > started; sleep 60")
        wait_for(lambda: self.lines("started"))
        process.terminate()
        process.wait(20)
        wait_for(lambda: not running(self.lines("started")[0]))


def running(pid):
    try:
        return Path(f"/proc/{pid}/stat").read_text().rsplit(")", 1)[1].split()[0] != "Z"
    except FileNotFoundError:
        return False


# A report of the user's Deck at rest, 2026-12-21, but for the serial
# counter: the motion sensors move, a stick reads up to 1,102.
AT_REST = bytes.fromhex(
    "0100094076adbe0100000000000000000000000000000000bafe1c399d1d0000"
    "00000000da6c6a42ebfd0ff5000000001f0033047501ac0000000000e0ff0e00"
)


class Input(unittest.TestCase):
    def with_bytes(self, offset, data):
        return AT_REST[:offset] + data + AT_REST[offset + len(data) :]

    def test_a_deck_at_rest_is_quiet(self):
        self.assertFalse(worker.report_is_input(AT_REST))

    def test_a_button_a_touch_and_a_stick_are_input(self):
        # hid-steam.c: A is bit 7 of byte 8; the touch of the right stick is bit 7 of byte 13.
        self.assertTrue(worker.report_is_input(self.with_bytes(8, b"\x80")))
        self.assertTrue(worker.report_is_input(self.with_bytes(13, b"\x80")))
        self.assertTrue(worker.report_is_input(self.with_bytes(48, struct.pack("<h", -20000))))

    def test_other_reports_are_not(self):
        self.assertFalse(worker.report_is_input(b""))
        self.assertFalse(worker.report_is_input(b"\xff" * 64))

    def test_events(self):
        event = lambda kind: worker.EVENT.pack(0, 0, kind, 1, 1)
        self.assertTrue(worker.events_are_input(event(0) + event(1)))
        self.assertFalse(worker.events_are_input(event(0) + event(4)))

    def test_the_deck_is_idle_only_on_power_without_a_game_and_quiet(self):
        idle = dict(power=True, game=False, program=None, quiet=61)
        self.assertEqual(worker.verdict(**idle), "idle")
        for change in (dict(power=False), dict(game=True), dict(program="ezfs-native"), dict(quiet=59)):
            self.assertTrue(worker.verdict(**idle | change).startswith("busy: "), change)


if __name__ == "__main__":
    unittest.main()
