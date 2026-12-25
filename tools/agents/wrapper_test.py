"""`tools/bazel` with a made-up Bazel: what it passes on and leaves behind."""

import os
import pathlib
import signal
import subprocess
import tempfile
import time
import unittest

WRAPPER = os.path.abspath(os.environ["WRAPPER"])

# Says its arguments, writes the profile it is asked for, and ends as
# its last argument says.
BAZEL = """#!/usr/bin/env bash
echo "$@"
for arg in "$@"; do
  [[ $arg != --profile=* ]] || : >"${arg#--profile=}"
done
case ${!#} in
  //:fails) exit 3 ;;
  //:waits) trap 'exit 8' TERM; touch "$HOME/waits"; while :; do sleep 0.05; done ;;
esac
"""


class Wrapper(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.home = pathlib.Path(directory.name)
        bazel = self.home / "bazel"
        bazel.write_text(BAZEL)
        bazel.chmod(0o755)
        self.env = {"PATH": os.environ["PATH"], "HOME": str(self.home), "BAZEL_REAL": str(bazel)}

    def start(self, *args):
        return subprocess.Popen([WRAPPER, *args], env=self.env, stdout=subprocess.PIPE, text=True)

    def run_it(self, *args):
        process = self.start(*args)
        return process.communicate()[0].split(), process.returncode

    def left(self, suffix):
        return list((self.home / ".local/state/ezfs/profiles").glob(f"*.profile.{suffix}"))

    def test_a_build_leaves_a_profile_marked_complete(self):
        said, status = self.run_it("--batch", "build", "-k", "//:works")
        [profile] = self.left("gz")
        name = str(profile).removesuffix(".profile.gz")
        logs = [f"--execution_log_compact_file={name}.exec.binpb.zst", f"--remote_grpc_log={name}.grpc.log"]
        self.assertEqual((said, status), (["--batch", "build", f"--profile={profile}", *logs, "-k", "//:works"], 0))
        self.assertEqual([path.stem for path in self.left("ok")], [profile.stem])

    def test_a_failure_keeps_its_status_and_is_not_marked(self):
        self.assertEqual(self.run_it("test", "//:fails")[1], 3)
        self.assertEqual((len(self.left("gz")), self.left("ok")), (1, []))

    def test_a_run_leaves_a_profile_and_a_query_none(self):
        self.assertEqual(self.run_it("query", "//..."), (["query", "//..."], 0))
        self.assertEqual(self.left("gz"), [])
        self.assertEqual(self.run_it("run", "//:works")[1], 0)
        self.assertEqual(len(self.left("gz")), 1)

    def test_macos_bash_can_read_the_scripts(self):
        # Its bash 3.2 stops at an empty array under `set -u`.
        for script in [WRAPPER, os.path.abspath(os.environ["IBAZEL"])]:
            for array in ["startup", "args"]:
                bare = pathlib.Path(script).read_text().replace(f'${{{array}[@]+"${{{array}[@]}}"}}', "")
                self.assertNotIn(f"${{{array}[@]", bare, script)

    def test_a_signal_stops_the_build(self):
        process = self.start("build", "//:waits")
        while not (self.home / "waits").exists():
            time.sleep(0.02)
        process.send_signal(signal.SIGTERM)
        process.communicate(timeout=20)
        self.assertEqual(process.returncode, 8)


if __name__ == "__main__":
    unittest.main()
