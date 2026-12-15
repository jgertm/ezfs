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
    stats("Pixel Shader", 96, 90, 10),  # a second pixel shader before the next label: not read
    "ezfs pipeline: sky | \n",
    stats("Pixel Shader", 32, 30, 32),
])


class Registers(unittest.TestCase):
    def test_read(self):
        self.assertEqual(registers.read(LOG), {
            "terrain | DAY_ONLY": {"vgprs": 128, "pre_sched": 109, "groups": 8},
            "sky | ": {"vgprs": 32, "pre_sched": 30, "groups": 32},
        })

    def test_check(self):
        table = registers.read(LOG)
        with tempfile.TemporaryDirectory() as folder:
            recorded = Path(folder) / "registers.json"
            self.assertTrue(registers.check(LOG, record=True, recorded=recorded))
            self.assertEqual(json.loads(recorded.read_text()), table)
            self.assertTrue(registers.check(LOG, recorded=recorded))
            more = LOG.replace("Pre-Sched VGPRs: 109", "Pre-Sched VGPRs: 110")
            self.assertFalse(registers.check(more, recorded=recorded))
            fewer = LOG.replace("Subgroups per SIMD: 8", "Subgroups per SIMD: 6")
            self.assertFalse(registers.check(fewer, recorded=recorded))
            missing = LOG.replace("ezfs pipeline: sky | \n", "")
            self.assertFalse(registers.check(missing, recorded=recorded))
            less = LOG.replace("Pre-Sched VGPRs: 109", "Pre-Sched VGPRs: 100")
            self.assertTrue(registers.check(less, recorded=recorded))


if __name__ == "__main__":
    unittest.main()
