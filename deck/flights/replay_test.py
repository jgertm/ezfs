"""The replay command reads a time as the pilot says it (replay.py)."""

import datetime
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).absolute().parent))

import replay  # noqa: E402


class TimedFlights(unittest.TestCase):
    """A timed flight keeps no session record unless asked, and never sends one: timings stay comparable."""

    def test_no_record_by_default(self):
        command = replay.run.fly_command("Games/ezfs-flights", {"name": "r", "query": "?a"}, "1280x800", 60, False)
        self.assertEqual(command[-1], "--no-record")
        self.assertNotIn("--record-dir", command)

    def test_a_record_stays_on_the_deck(self):
        command = replay.run.fly_command("Games/ezfs-flights", {"name": "r", "query": "?a"}, "1280x800", 60, True)
        self.assertIn("--no-upload", command)
        self.assertEqual(command[command.index("--record-dir") + 1], "Games/ezfs-flights/records")
        self.assertNotIn("--no-record", command)

    def test_the_window_is_found_by_the_program_unless_asked(self):
        route = {"name": "r", "query": "?a"}
        self.assertEqual(replay.run.fly_command("D", route, "1280x800", 60, False)[:3], ["env", "EZFS_FIND_WINDOW=child", "bash"])
        self.assertEqual(replay.run.fly_command("D", route, "1280x800", 60, False, find_window="runner")[:3], ["env", "EZFS_FIND_WINDOW=runner", "bash"])
        command = replay.run.fly_command("D", route, "1280x800", 60, False, find_window="child", panel_shot=45)
        self.assertEqual(command[:4], ["env", "EZFS_FIND_WINDOW=child", "EZFS_PANEL_SHOT=45", "bash"])
        self.assertIn("EZFS_SAMPLE=1", replay.run.fly_command("D", route, "1280x800", 60, False, sample=True))

    def test_samples_give_means_after_the_warm_up(self):
        text = "seconds,busy_percent,power_mw,fan_rpm,temperature_mc,steam_gpu_ms,ours_gpu_ms\n" \
               "0.5,0,4000,1000,50000,100.0,\n" \
               "20.5,90,9000,3000,60000,200.0,0.0\n" \
               "30.5,80,11000,3200,62000,300.0,500.0\n"
        got = replay.run.samples(text, 20)
        self.assertEqual(got["busy_percent"], 85.0)
        self.assertEqual(got["power_w"], 10.0)
        self.assertEqual(got["fan_rpm_start"], 1000.0)
        self.assertEqual(got["steam_gpu_ms_per_s"], 10.0)
        self.assertEqual(got["ours_gpu_ms_per_s"], 50.0)

    def test_upload_only_when_asked(self):
        command = replay.run.fly_command("Games/ezfs-flights", {"name": "r", "query": "?a"}, "1280x800", 60, True, upload=True)
        self.assertNotIn("--no-upload", command)
        self.assertIn("--record-dir", command)
        with self.assertRaises(ValueError):
            replay.run.recorder("Games/ezfs-flights", False, upload=True)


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
