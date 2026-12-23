"""What the timer of main has different, copied by the program itself."""

import pathlib
import subprocess
import sys
import tempfile
import unittest

PROGRAM = pathlib.Path(__file__).resolve().parent / "differing.py"


class Differing(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.dir = pathlib.Path(directory.name)
        for side in ["main", "now"]:
            self.write(side, "comparisons/time_cells", "program")
            self.write(side, "render/a.wgsl", "same")
        # Bazel's runfiles are links, of files and of directories.
        self.write("elsewhere", "land.tar", "land")
        for side in ["main", "now"]:
            (self.dir / side / "web").symlink_to(self.dir / "elsewhere")

    def write(self, side, path, text):
        file = self.dir / side / path
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_text(text)

    def copied(self):
        out = self.dir / "out"
        subprocess.run([sys.executable, PROGRAM, f"--main={self.dir / 'main'}", f"--now={self.dir / 'now'}", "--program=comparisons/time_cells", f"--out={out}"], check=True)
        return {str(file.relative_to(out)): file.read_text() for file in out.rglob("*") if file.is_file()}

    def test_equal_timers_copy_nothing(self):
        self.assertEqual(self.copied(), {})
        self.assertFalse((self.dir / "out").exists())

    def test_the_files_of_main_and_its_program_are_copied(self):
        self.write("now", "render/a.wgsl", "diff")
        self.write("main", "render/old.wgsl", "old")
        self.write("now", "render/new.wgsl", "new")
        self.assertEqual(self.copied(), {"time_cells": "program", "render/a.wgsl": "same", "render/old.wgsl": "old"})

    def test_a_new_file_alone_is_a_difference(self):
        self.write("now", "render/new.wgsl", "new")
        self.assertEqual(self.copied(), {"time_cells": "program"})


if __name__ == "__main__":
    unittest.main()
