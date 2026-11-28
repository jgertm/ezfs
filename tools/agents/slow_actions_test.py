"""Profiles made up for the purpose, held to a budget by slow_actions."""

import contextlib
import gzip
import io
import json
import pathlib
import tempfile
import sys
import unittest

# The script beside this one, by hand or in Bazel's runfiles.
sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import slow_actions  # noqa: E402

BUDGET = {"seconds": 45, "allowed": []}


def profile(directory, name, seconds, load, actions, remote=False):
    """A profile with one action of `seconds`, the machine at `load` and
    `actions` of the build's local actions running all the while."""
    events = [{"ph": "X", "cat": "action processing", "name": name, "ts": 0, "dur": seconds * 1e6, "tid": 1}]
    for t in range(0, seconds + 1):
        events.append({"ph": "C", "name": "System load average", "ts": t * 1e6, "args": {"load": load}})
        events.append({"ph": "C", "name": "action count (local)", "ts": t * 1e6, "args": {"action": actions}})
    if remote:
        events.append({"ph": "X", "cat": "Remote execution process wall time", "name": "x", "ts": 1e6, "dur": 1e6, "tid": 1})
    path = pathlib.Path(directory) / f"{name}.profile.gz"
    with gzip.open(path, "wt") as file:
        json.dump({"traceEvents": events}, file)
    return path


def hold(*paths):
    out = io.StringIO()
    with contextlib.redirect_stdout(out):
        failed = slow_actions.held(list(paths), BUDGET, 40)
    return failed, out.getvalue()


class Shared(unittest.TestCase):
    def test_over_on_a_quiet_machine_fails(self):
        with tempfile.TemporaryDirectory() as d:
            failed, said = hold(profile(d, "alone", 60, load=30, actions=1))
        self.assertEqual(failed, 1, said)

    def test_over_beside_others_on_a_loaded_machine_passes(self):
        # 60 s at a load of 160 on 40 cores is 30 s alone.
        with tempfile.TemporaryDirectory() as d:
            failed, said = hold(profile(d, "crowded", 60, load=160, actions=8))
        self.assertEqual(failed, 0, said)
        self.assertIn("30 s alone", said)

    def test_a_runaway_is_not_excused_by_its_own_load(self):
        # Its own threads make the load; one other action beside it: at
        # most half of its time is put down to sharing.
        with tempfile.TemporaryDirectory() as d:
            failed, said = hold(profile(d, "runaway", 200, load=400, actions=2))
        self.assertEqual(failed, 1, said)
        self.assertIn("100 s alone", said)

    def test_too_slow_even_alone_fails(self):
        with tempfile.TemporaryDirectory() as d:
            failed, said = hold(profile(d, "slow", 200, load=80, actions=6))
        self.assertEqual(failed, 1, said)

    def test_the_load_here_does_not_excuse_work_on_the_worker(self):
        with tempfile.TemporaryDirectory() as d:
            failed, said = hold(profile(d, "remote", 60, load=160, actions=8, remote=True))
        self.assertEqual(failed, 1, said)


if __name__ == "__main__":
    unittest.main()
