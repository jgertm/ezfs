"""The machine's queue (`tools/bazel`), with a made-up Bazel.

Two checkouts and one place. The Bazel here is a script that works
(spins on some cores) and waits (sleeps, as a build does for the GPU
worker) by a plan, and notes when it began and ended.
"""

import concurrent.futures
import os
import pathlib
import shutil
import subprocess
import sys
import tempfile
import time
import unittest

WRAPPER = pathlib.Path(os.environ.get("WRAPPER", pathlib.Path(__file__).resolve().parents[1] / "bazel"))

FAKE = r"""#!/usr/bin/env bash
# Steps: `work:<cores>:<seconds>` or `wait:<seconds>`. As Bazel's
# client does, it says its server's pid in its output base (here its
# own), unless told to be `FAKE_UNSEEN`. It notes how many
# `--local_resources=cpu=` options it got and the last of them, which
# is the one Bazel goes by.
[[ -n ${FAKE_UNSEEN:-} ]] || { mkdir -p "${1#--output_base=}/server"; echo $$ >"${1#--output_base=}/server/server.pid.txt"; }
echo "began $(date +%s.%N)" >>"$FAKE_NOTES"
echo "cores $(printf '%s\n' "$@" | grep -c '^--local_resources=cpu=')" >>"$FAKE_NOTES"
echo "last $(printf '%s\n' "$@" | grep '^--local_resources=cpu=' | tail -1 | cut -d= -f3)" >>"$FAKE_NOTES"
for step in $FAKE_PLAN; do
  IFS=: read -r what a b <<<"$step"
  if [[ $what == wait ]]; then
    sleep "$a"
  else
    for _ in $(seq "$a"); do
      timeout "$b" bash -c 'while :; do :; done' &
    done
    wait
  fi
done
echo "ended $(date +%s.%N)" >>"$FAKE_NOTES"
"""


class Queue(unittest.TestCase):
    def setUp(self):
        self.dir = pathlib.Path(tempfile.mkdtemp(dir=os.environ.get("TEST_TMPDIR")))
        self.fake = self.dir / "fake-bazel"
        self.fake.write_text(FAKE)
        self.fake.chmod(0o755)
        self.addCleanup(shutil.rmtree, self.dir, ignore_errors=True)

    def build(self, checkout, plan, options=(), **more):
        """Starts a build of a checkout: its process and where its notes go."""
        tools = self.dir / checkout / "tools"
        tools.mkdir(parents=True)
        shutil.copy(WRAPPER, tools / "bazel")
        notes = self.dir / f"{checkout}.notes"
        env = dict(os.environ, BAZEL_REAL=str(self.fake), FAKE_PLAN=plan, FAKE_NOTES=str(notes), HOME=str(self.dir), XDG_STATE_HOME=str(self.dir / "state"),
                   EZFS_QUEUE_IDLE="2", EZFS_QUEUE_QUIET="30", EZFS_QUEUE_BUSY="50", EZFS_QUEUE_HEAVY="150", EZFS_QUEUE_PATIENCE="2")
        env.update({"EZFS_BUILD_SLOTS": "1", **more})
        env.pop("EZFS_NO_QUEUE", None)
        process = subprocess.Popen(["bash", str(tools / "bazel"), f"--output_base={self.dir / checkout / 'base'}", "build", "--renderer=software", *options, "//..."], env=env, stderr=subprocess.PIPE, text=True)
        return process, notes

    def ended(self, build):
        """A build's exit status, what the queue said of it, and when its Bazel began and ended."""
        process, notes = build
        _, said = process.communicate(timeout=120)
        times = self.noted(notes)
        return process.returncode, said, float(times["began"]), float(times["ended"])

    @staticmethod
    def noted(notes):
        """What a build's Bazel noted, by its first word."""
        return dict((line.split() + [""])[:2] for line in notes.read_text().splitlines())

    def account(self, checkout):
        """The queue's own line of a checkout's build, as a dict."""
        lines = (self.dir / "state/ezfs/queue/log").read_text().splitlines()
        line = next(line for line in lines if line.split()[1] == checkout)
        return {key: int(value) for key, value in (word.split("=") for word in line.split()[3:])}

    def test_a_build_that_only_waits_gives_its_place_to_the_next(self):
        first = self.build("one", "work:1:2 wait:12")
        time.sleep(1)
        second = self.build("two", "work:1:1")
        status, said, _, first_ended = self.ended(first)
        status_two, _, second_began, _ = self.ended(second)
        self.assertEqual((status, status_two), (0, 0))
        self.assertIn("its place goes to the next build", said)
        self.assertLess(second_began, first_ended, "the second build began while the first waited")
        self.assertEqual(self.account("one")["gave"], 1)
        self.assertEqual(self.account("two")["gave"], 0)

    def test_a_build_that_is_not_seen_whole_keeps_its_place(self):
        # Without its server's pid the build's actions are not counted:
        # what looks like waiting may be work.
        first = self.build("one", "work:1:1 wait:6", FAKE_UNSEEN="1")
        time.sleep(1)
        second = self.build("two", "work:1:1")
        status, said, _, first_ended = self.ended(first)
        status_two, _, second_began, _ = self.ended(second)
        self.assertEqual((status, status_two), (0, 0))
        self.assertNotIn("its place goes to the next build", said)
        self.assertGreater(second_began, first_ended, "the second build waited for the first")
        self.assertEqual(self.account("one")["gave"], 0)

    def test_work_again_takes_a_place_again_and_heavy_work_is_stopped_for_it(self):
        # One works, waits, and then works on three cores; meanwhile
        # two has the place and keeps it.
        first = self.build("one", "work:1:2 wait:4 work:3:8")
        time.sleep(1)
        second = self.build("two", "work:1:16")
        status, said, _, first_ended = self.ended(first)
        status_two, said_two, _, second_ended = self.ended(second)
        self.assertEqual((status, status_two), (0, 0))
        self.assertIn("its place goes to the next build", said)
        self.assertIn("processes are stopped until", said)
        self.assertIn("work here again: a place after", said)
        self.assertNotIn("its place goes to the next build", said_two, "the second build works, and keeps its place")
        self.assertGreater(first_ended, second_ended, f"the first build went on once the second had ended; the first said: {said}; the second said: {said_two}")
        account = self.account("one")
        self.assertEqual(account["gave"], 1)
        self.assertGreater(account["stopped"], 0)
        self.assertFalse(list((self.dir / "state/ezfs/queue").glob("stopped.*")), "nothing is left stopped")

    def test_a_build_that_starts_beside_another_counts_on_half_the_cores(self):
        # Two places. One starts alone and keeps every core when two
        # comes; two has its half still when one has ended. Three starts
        # beside two with a number of its own, which stands.
        first = self.build("one", "work:1:4", EZFS_BUILD_SLOTS="2")
        time.sleep(1.5)
        second = self.build("two", "work:1:8", EZFS_BUILD_SLOTS="2")
        status, said, _, first_ended = self.ended(first)
        third = self.build("three", "work:1:1", options=["--local_resources=cpu=7"], EZFS_BUILD_SLOTS="2")
        status_three, _, third_began, _ = self.ended(third)
        status_two, said_two, second_began, second_ended = self.ended(second)
        self.assertEqual((status, status_two, status_three), (0, 0, 0))
        self.assertLess(second_began, first_ended, "the second build began beside the first")
        self.assertLess(third_began, second_ended, "the third build began beside the second")
        self.assertEqual(self.noted(first[1])["cores"], "0")
        self.assertNotIn("counts on", said)
        self.assertEqual((self.noted(second[1])["cores"], self.noted(second[1])["last"]), ("1", "HOST_CPUS*.5"))
        self.assertIn("another build has a place: this one counts on HOST_CPUS*.5 cores", said_two)
        self.assertEqual(self.noted(third[1])["last"], "7")
        self.assertEqual([self.account(checkout)["shared"] for checkout in ("one", "two", "three")], [0, 1, 1])


if __name__ == "__main__":
    # The cases side by side: each has a queue of its own, and most of
    # a case is waiting.
    cases = list(unittest.defaultTestLoader.loadTestsFromTestCase(Queue))
    with concurrent.futures.ThreadPoolExecutor(len(cases)) as pool:
        results = list(pool.map(lambda case: unittest.TextTestRunner(verbosity=2).run(case), cases))
    sys.exit(0 if all(result.wasSuccessful() for result in results) else 1)
