"""The device lines of a real Deck log (2026-12-12), in the file's form and in standard error's form."""

import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).absolute().parent))

import frames  # noqa: E402

LOG = """2026-12-12T03:06:40Z 0.000 start: release ezfs-flights, opt opt-level 3, wayland false, XDG_SESSION_TYPE=tty
2026-12-12T03:06:43Z 2.664 gpu: AMD Custom GPU 0932 (RADV VANGOGH) on vulkan, radv Mesa 26.2.0-devel (git-5c65d4fc31), 1280x800, Fifo
2026-12-12T03:06:43Z 2.664 display: 89.89 Hz
2026-12-12T03:06:43Z 2.803 level: scale 1.0000 of 0.5000 to 1.0000, detail full, 60 frames/s of 60 Hz, not measured, pixels' share 0.85, Start
2026-12-12T03:06:45Z 4.100 display: 60.00 Hz
2026-12-12T03:08:10Z 90.006 end
"""


class Device(unittest.TestCase):
    def test_the_log_file(self):
        got = frames.device(LOG)
        self.assertEqual(got["gpu"], "AMD Custom GPU 0932 (RADV VANGOGH) on vulkan, radv Mesa 26.2.0-devel (git-5c65d4fc31), 1280x800, Fifo")
        self.assertEqual(got["display"], "60.00 Hz")

    def test_standard_error(self):
        got = frames.device("ezfs: gpu: X on vulkan\nezfs: display: 90.00 Hz\n")
        self.assertEqual(got, {"gpu": "X on vulkan", "display": "90.00 Hz", "window": None})

    def test_no_lines(self):
        self.assertEqual(frames.device(""), {"gpu": None, "display": None, "window": None})


if __name__ == "__main__":
    unittest.main()
