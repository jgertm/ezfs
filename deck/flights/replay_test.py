"""The replay command reads a time as the pilot says it (replay.py)."""

import datetime
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).absolute().parent))

import replay  # noqa: E402


class Times(unittest.TestCase):
    def test_zones(self):
        self.assertEqual(replay.parse_time("2026-12-13T10:15:00Z"), 1_797_156_900_000.0)
        self.assertEqual(replay.parse_time("2026-12-13T11:15:00+01:00"), 1_797_156_900_000.0)
        self.assertEqual(replay.parse_time("1797156900000"), 1_797_156_900_000.0)

    def test_local(self):
        local = datetime.datetime(2026, 12, 13, 10, 15).astimezone()
        self.assertEqual(replay.parse_time("2026-12-13T10:15:00"), local.timestamp() * 1000)
        self.assertEqual(replay.parse_time("10:15", now=local), local.timestamp() * 1000)

    def test_window(self):
        self.assertEqual((replay.seconds("10"), replay.seconds("10s"), replay.seconds("2m")), (10.0, 10.0, 120.0))


if __name__ == "__main__":
    unittest.main()
