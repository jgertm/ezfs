"""The worker without a Deck: a command under when_idle.py from end to end, and what counts as input."""

import json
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


class Commands(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.dir = Path(directory.name)
        self.state = self.dir / "state"

    def lines(self, name):
        try:
            return (self.dir / name).read_text().split()
        except FileNotFoundError:
            return []


class WhenIdle(Commands):
    def start(self, script):
        process = subprocess.Popen([sys.executable, WHEN_IDLE, "--state", self.state, "--", "sh", "-c", script], cwd=self.dir)
        self.addCleanup(process.wait)
        self.addCleanup(process.terminate)
        return process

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


# A server: writes its process to `started`, and answers an action with
# the status that is its first argument once the file `go` is there.
SERVER = """
import json, os, sys, time
print(os.getpid(), file=open("started", "a"))
for line in sys.stdin:
    action = json.loads(line)
    print("got", action[1], file=open("got", "a"))
    while not os.path.exists("go"):
        time.sleep(0.02)
    if action[0] == "die":
        sys.exit("dead")
    print("did", action[1], file=sys.stderr, flush=True)
    print(action[0], flush=True)
"""


class PersistentWorker(Commands):
    def serve(self):
        command = [sys.executable, WHEN_IDLE, "--state", self.state, "--", sys.executable, "-c", SERVER, "--persistent_worker"]
        process = subprocess.Popen(command, cwd=self.dir, stdin=subprocess.PIPE, stdout=subprocess.PIPE)
        for clean in (process.stdout.close, process.stdin.close, process.wait, process.kill):
            self.addCleanup(clean)
        return process

    def ask(self, process, *arguments, site="1", files=("site",)):
        inputs = [{"path": path, "digest": site} for path in files] + [{"path": "a.params", "digest": arguments[1]}]
        process.stdin.write(json.dumps({"inputs": inputs, "arguments": arguments}).encode() + b"\n")
        process.stdin.flush()

    def answer(self, process):
        got = json.loads(process.stdout.readline())
        return got["exitCode"], got["output"]

    def test_one_server_does_the_actions_until_its_inputs_change(self):
        (self.dir / "go").touch()
        worker.write_state(self.state, "idle")
        process = self.serve()
        for arguments, answer in ((("0", "a"), (0, "did a\n")), (("3", "b"), (3, "did b\n"))):
            self.ask(process, *arguments)
            self.assertEqual(self.answer(process), answer)
        self.assertEqual(len(self.lines("started")), 1)
        self.ask(process, "0", "c", site="2")
        self.assertEqual(self.answer(process), (0, "did c\n"))
        self.assertEqual(len(self.lines("started")), 2)
        # A server that dies is an action that fails, and the next is well.
        self.ask(process, "die", "d", site="2")
        status, output = self.answer(process)
        self.assertEqual(status, 1)
        self.assertIn("dead\nwhen_idle: the server ended with status 1", output)
        self.ask(process, "0", "e", site="2")
        self.assertEqual(self.answer(process), (0, "did e\n"))
        # BuildBuddy ends a worker by the end of its requests.
        process.stdin.close()
        self.assertEqual(process.wait(20), 0)
        self.assertFalse(any(map(running, self.lines("started"))))

    def test_an_input_that_is_gone_is_removed(self):
        for name in ("go", "site", "old", "output"):
            (self.dir / name).touch()
        worker.write_state(self.state, "idle")
        process = self.serve()
        self.ask(process, "0", "a", files=("site", "old"))
        self.answer(process)
        self.assertTrue((self.dir / "old").exists())
        self.ask(process, "0", "b", files=("site",))
        self.answer(process)
        self.assertEqual([(self.dir / name).exists() for name in ("site", "old", "output")], [True, False, True])

    def test_a_busy_deck_stops_the_server_in_an_action_and_between(self):
        worker.write_state(self.state, "idle")
        process = self.serve()
        self.ask(process, "0", "a")
        wait_for(lambda: self.lines("got"))
        worker.write_state(self.state, "busy: a game runs")
        wait_for(lambda: not running(self.lines("started")[0]))
        (self.dir / "go").touch()
        time.sleep(0.5)
        self.assertEqual(len(self.lines("started")), 1)
        worker.write_state(self.state, "idle")
        self.assertEqual(self.answer(process), (0, "did a\n"))
        self.assertEqual(self.lines("got"), ["got", "a"] * 2)
        # It waits for an action with the GPU's memory: a game needs that.
        self.assertTrue(running(self.lines("started")[1]))
        worker.write_state(self.state, "busy: a game runs")
        wait_for(lambda: not running(self.lines("started")[1]))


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
