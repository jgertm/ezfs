"""The keeper's kit times its page: unpacked and run as on a rented host,
but with Chrome on its software Vulkan, since this machine has no GPU.

The times are not a GPU's, and nothing is held to them. The test holds
that the kit is whole (the page settles from what the kit carries alone)
and that its last line is the one the keeper reads.
"""

import os
import pathlib
import re
import subprocess
import tarfile
import tempfile
import unittest


class Kit(unittest.TestCase):
    def test_the_kit_times_its_page(self):
        where = pathlib.Path(tempfile.mkdtemp(dir=os.environ.get("TEST_TMPDIR")))
        with tarfile.open(os.environ["KIT"]) as kit:
            kit.extractall(where, filter="tar")
        # Two runs, three minutes each at most: the software renderer
        # takes about a minute over the first.
        ran = subprocess.run(["sh", str(where / "probe.sh"), "2", "180"], env=dict(os.environ, EZFS_KIT_SOFTWARE="1", HOME=str(where)), capture_output=True, text=True, timeout=420)
        said = ran.stdout.strip().splitlines()
        logs = "\n".join(f"{log.name}: {log.read_text(errors='replace')[-2000:]}" for log in sorted(where.glob("*.log")))
        self.assertEqual(ran.returncode, 0, f"{ran.stdout}{ran.stderr}\n{logs}")
        self.assertEqual(len(said), 3, ran.stdout)
        line = re.fullmatch(r"page: cold (\d+) ms, warm (\d+) ms, on (.+)", said[-1])
        self.assertTrue(line, said[-1])
        self.assertIn("swiftshader", line.group(3).lower())


if __name__ == "__main__":
    unittest.main()
