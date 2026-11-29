"""Budget checks on Bazel trace events, including interrupted builds."""

import contextlib
import gzip
import io
import json
import pathlib
import sys
import tempfile
import unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import slow_actions

BUDGET = {"seconds": 45, "allowed": []}


def interval(category, name, start, seconds, thread=1):
    return {"ph": "X", "cat": category, "name": name, "ts": start * 1e6, "dur": seconds * 1e6, "tid": thread}


def check(events, success=False):
    with tempfile.TemporaryDirectory() as directory:
        path = pathlib.Path(directory) / "run.profile.gz"
        with gzip.open(path, "wt") as file:
            json.dump({"traceEvents": events}, file)
        if success:
            path.with_suffix(".ok").touch()
        output = io.StringIO()
        with contextlib.redirect_stdout(output):
            status = slow_actions.held([path], BUDGET)
        return status, output.getvalue()


class Budget(unittest.TestCase):
    def test_cancelled_intervals_are_excluded_but_previous_work_counts(self):
        events = [interval("action processing", "finished", 0, 60),
                  interval("complete action execution", "actuallyCompleteAction", 59, .001),
                  interval("action processing", "cancelled", 60, 90),
                  interval("action processing", "also cancelled", 0, 90, thread=2)]
        status, said = check(events)
        self.assertEqual(status, 1, said)
        self.assertIn("finished", said)
        self.assertNotIn("cancelled", said)
        self.assertIn("2 intervals", said)

    def test_successful_slim_profile_counts_elapsed_time_at_any_load(self):
        events = [interval("action processing", "crowded", 0, 60),
                  {"ph": "C", "name": "System load average", "ts": 10, "args": {"load": 160}},
                  {"ph": "C", "name": "action count (local)", "ts": 10, "args": {"actions": 8}}]
        status, said = check(events, success=True)
        self.assertEqual(status, 1, said)
        self.assertIn("60 s", said)
        self.assertIn("crowded", said)

    def test_actual_waits_remain_excluded(self):
        events = [interval("action processing", "remote", 0, 100),
                  interval("Remote execution file fetching", "fetch", 1, 60)]
        status, said = check(events, success=True)
        self.assertEqual(status, 0, said)


if __name__ == "__main__":
    unittest.main()
