"""Where a build's time went, from a profile made up for the purpose."""

import gzip
import json
import pathlib
import sys
import tempfile
import unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import build_time


def counts(second, actions, local):
    at = second * 1e6
    return [{"ph": "C", "name": "action count", "ts": at, "args": {"action": actions}},
            {"ph": "C", "name": "action count (local)", "ts": at, "args": {"local action": local}}]


class Times(unittest.TestCase):
    def test_a_build_waits_runs_here_and_then_waits_for_the_remote(self):
        # Called at 12:00:00 and started 90 s later: 2 s of actions
        # here, 3 s with only the remote's, 1 s of neither.
        events = sum([counts(0, 0, 0), counts(1, 4, 2), counts(2, 4, 1), counts(3, 2, 0), counts(4, 2, 0), counts(5, 1, 0)], [])
        events += [{"ph": "X", "cat": "Remote execution queuing time", "name": "queue", "ts": 2e6, "dur": 2e6},
                   {"ph": "X", "cat": "Remote execution process wall time", "name": "run", "ts": 4e6, "dur": 2e6}]
        with tempfile.TemporaryDirectory() as directory:
            path = pathlib.Path(directory) / "20261207T120000-t3-ab-cd-test-123.profile.gz"
            with gzip.open(path, "wt") as file:
                json.dump({"otherData": {"profile_start_ts": 1796644890000}, "traceEvents": events}, file)
            build = build_time.read(path)
            self.assertIsNone(build_time.read(pathlib.Path(directory) / "20261207T120000-t3-ab-cd-run-123.profile.gz"))
        self.assertEqual((build["checkout"], build["day"]), ("t3-ab-cd", "20261207"))
        self.assertEqual((build["waiting"], build["here"], build["remote"], build["wall"]), (90.0, 2.0, 3.0, 6.0))
        self.assertEqual((build["remote queued"], build["remote ran"]), (2.0, 2.0))
        lines = build_time.table([build])
        self.assertEqual(lines[1].split(), ["20261207", "1", "94%", "3%", "2%", "1%", "0.0", "1.0"])


if __name__ == "__main__":
    unittest.main()
