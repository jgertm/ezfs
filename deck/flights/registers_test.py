"""The register table of a stderr.log in RADV's form, and its check against recorded values (registers.py)."""

import json
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).absolute().parent))

import registers  # noqa: E402


def stats(stage, vgprs, pre, groups):
    return f"""
{stage}:
*** SHADER STATS ***
Driver pipeline hash: 1
SGPRs: 108
VGPRs: {vgprs}
Subgroups per SIMD: {groups}
Pre-Sched VGPRs: {pre}
********************
"""


LOG = "".join([
    stats("Compute Shader", 16, 4, 16),  # not labelled: not read
    "ezfs pipeline: terrain | DAY_ONLY\n",
    stats("Vertex Shader", 24, 20, 32),  # the draw's vertex shader: not read
    stats("Pixel Shader", 128, 109, 8),
    "ezfs pipeline made: terrain | DAY_ONLY\n",
    stats("Pixel Shader", 96, 90, 10),  # not labelled: not read
    "ezfs pipeline: sky | \n",
    stats("Pixel Shader", 32, 30, 32),
    "ezfs pipeline made: sky | \n",
])


class Registers(unittest.TestCase):
    def test_read(self):
        self.assertEqual(registers.read(LOG), {
            "terrain | DAY_ONLY": {"vgprs": 128, "pre_sched": 109, "groups": 8},
            "sky | ": {"vgprs": 32, "pre_sched": 30, "groups": 32},
        })

    def test_a_mixed_log_is_refused(self):
        # Two threads that make pipelines at the same time, in the orders that their lines can have.
        def start(name):
            return f"ezfs pipeline: {name} | \n"

        def made(name):
            return f"ezfs pipeline made: {name} | \n"

        land, sky = stats("Pixel Shader", 128, 109, 8), stats("Pixel Shader", 32, 30, 32)
        half = land.index("VGPRs")
        for name, log in {
            "crossed": [start("land"), start("sky"), sky, land, made("sky"), made("land")],
            "nested": [start("land"), start("sky"), sky, made("sky"), land, made("land")],
            "another's end": [start("land"), land, made("sky")],
            "another's shader": [start("land"), sky, land, made("land")],
            "a line in a block": [start("land"), land[:half], start("sky"), land[half:], made("land")],
            "a block in a block": [start("land"), land[:half], sky, land[half:], made("land")],
            "no end": [start("land"), land],
            "an end alone": [land, made("land")],
        }.items():
            with self.subTest(name), tempfile.TemporaryDirectory() as folder:
                text = "".join(log)
                self.assertRaises(registers.Mixed, registers.read, text)
                recorded = Path(folder) / "registers.json"
                self.assertFalse(registers.check(text, record=True, recorded=recorded))
                self.assertFalse(recorded.exists())

    def test_limit(self):
        # The table of README.md, "Read the shader registers".
        table = {32: 32, 24: 40, 20: 48, 18: 56, 16: 64, 14: 72, 12: 80, 10: 96, 8: 128, 6: 168, 4: 256}
        self.assertEqual({groups: registers.limit(groups) for groups in table}, table)

    def test_check(self):
        table = registers.read(LOG)
        with tempfile.TemporaryDirectory() as folder:
            recorded = Path(folder) / "registers.json"
            self.assertTrue(registers.check(LOG, record=True, recorded=recorded))
            self.assertEqual(json.loads(recorded.read_text()), table)
            self.assertTrue(registers.check(LOG, recorded=recorded))
            # terrain: 109 of 128 before scheduling. Up to 124 keeps 4 free.
            self.assertTrue(registers.check(LOG.replace("Pre-Sched VGPRs: 109", "Pre-Sched VGPRs: 124"), recorded=recorded))
            self.assertFalse(registers.check(LOG.replace("Pre-Sched VGPRs: 109", "Pre-Sched VGPRs: 125"), recorded=recorded))
            after = LOG.replace("VGPRs: 128\nSubgroups", "VGPRs: 136\nSubgroups")
            self.assertFalse(registers.check(after, recorded=recorded))
            fewer = LOG.replace("Subgroups per SIMD: 8", "Subgroups per SIMD: 6")
            self.assertFalse(registers.check(fewer, recorded=recorded))
            missing = LOG.replace("ezfs pipeline: sky | \n", "").replace("ezfs pipeline made: sky | \n", "")
            self.assertFalse(registers.check(missing, recorded=recorded))
            less = LOG.replace("Pre-Sched VGPRs: 109", "Pre-Sched VGPRs: 100")
            self.assertTrue(registers.check(less, recorded=recorded))

    def test_a_shader_at_its_limit_keeps_what_it_had(self):
        # sky: 30 of 32 before scheduling, 2 free when recorded: it may not lose them.
        with tempfile.TemporaryDirectory() as folder:
            recorded = Path(folder) / "registers.json"
            self.assertTrue(registers.check(LOG, record=True, recorded=recorded))
            self.assertTrue(registers.check(LOG.replace("Pre-Sched VGPRs: 30", "Pre-Sched VGPRs: 29"), recorded=recorded))
            self.assertFalse(registers.check(LOG.replace("Pre-Sched VGPRs: 30", "Pre-Sched VGPRs: 31"), recorded=recorded))


if __name__ == "__main__":
    unittest.main()
