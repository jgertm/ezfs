"""The comparisons of a pull request from the build to the status, with a
made-up `bb` and a made-up GitHub."""

import http.server
import json
import os
import pathlib
import subprocess
import sys
import tempfile
import threading
import unittest

CI = pathlib.Path(__file__).resolve().parent / "ci.py"

# `bb remote` fails for want of the Deck while the file `away` exists, and
# `bb execute` finds it at the second question.
BB = """#!/usr/bin/env bash
cd "$STATE"
echo "$1" >>calls
case $1 in
  remote)
    printf '%s\\n' "$@" >script
    if [[ -e broken ]]; then echo 'ERROR: it does not compile'; exit 1; fi
    if [[ -e away ]]; then echo 'ERROR: No registered executors in pool "deck" with os "linux"'; exit 1; fi
    cat log ;;
  execute)
    if [[ -e away ]]; then rm away; echo 'rpc error: No registered executors in pool "deck" with os "linux"' >&2; exit 1; fi ;;
  download) echo "$3" >>digests; cp report.json "${2#--output_file=}" ;;
esac
"""


class Api(http.server.BaseHTTPRequestHandler):
    """GitHub's artifacts, labels and statuses, in `server`."""

    def answer(self):
        size = int(self.headers.get("Content-Length") or 0)
        sent = json.loads(self.rfile.read(size)) if size else None
        path = self.path.removeprefix("/repos/o/r")
        github, code, reply = self.server, 200, {}
        if path.startswith("/issues/7/labels"):
            name = path.removeprefix("/issues/7/labels").removeprefix("/").replace("%20", " ")
            if self.command == "POST":
                github.labels += sent["labels"]
            elif self.command == "DELETE":
                github.labels.remove(name)
            reply = [{"name": label} for label in github.labels]
        elif self.command == "GET":
            reply = [{"name": name} for name in github.artifacts] if path.endswith("&page=1") else []
        elif path.startswith("/statuses/"):
            github.statuses[path.rpartition("/")[2]] = (sent["state"], sent["description"], sent["target_url"])
        elif path.startswith("/pulls/7/artifacts/"):
            name = path.rpartition("/")[2].replace("%20", " ")
            if self.command == "DELETE":
                del github.artifacts[name]
                code = 204
            else:
                github.artifacts[name] = sent
                reply = {"number": len(github.artifacts)}
        self.send_response(code)
        self.end_headers()
        if code != 204:
            self.wfile.write(json.dumps(reply).encode())

    do_GET = do_POST = do_PUT = do_PATCH = do_DELETE = answer

    def log_message(self, *_):
        pass


def report(changed=(), new=(), pages=(), not_visible=()):
    # A tenth of the first file differs, a hundredth of the second, and so on.
    changed = [{"name": name, "part": 0.5, "difference": 0.1**n} for n, name in enumerate(changed, 1)]
    return {"label": "//a:b", "changed": changed, "not_visible": [{"name": name, "part": 1.0, "difference": 0.00001, "color": 1.0 / n} for n, name in enumerate(not_visible, 1)], "new": list(new), "removed": [], "same": 3, "pages": list(pages)}


class Comparisons(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.dir = pathlib.Path(directory.name)
        (self.dir / "bb").write_text(BB)
        (self.dir / "bb").chmod(0o755)
        self.github = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Api)
        self.github.artifacts, self.github.statuses, self.github.labels = {}, {}, ["bug"]
        threading.Thread(target=self.github.serve_forever, daemon=True).start()
        self.addCleanup(self.github.server_close)
        self.addCleanup(self.github.shutdown)
        self.env = os.environ | {
            "PATH": f"{self.dir}:{os.environ['PATH']}",
            "STATE": str(self.dir),
            "BUILDBUDDY_API_KEY": "key",
            "RUNNER_IMAGE": "docker://image",
            "GITHUB_TOKEN": "token",
            "GITHUB_RUN_ID": "9",
            "GITHUB_API_URL": f"http://127.0.0.1:{self.github.server_address[1]}",
            "DECK_PAUSE": "0",
        }

    def ci(self, *args):
        return subprocess.run([sys.executable, str(CI), *map(str, args)], env=self.env, capture_output=True, text=True)

    def publish(self, head, reports):
        """Publishes the reports, and gives the job's summary."""
        directory = self.dir / f"reports-{head}"
        directory.mkdir()
        for name, made in reports.items():
            (directory / f"{name}.json").write_text(json.dumps(made))
        summary = self.dir / f"summary-{head}"
        self.env["GITHUB_STEP_SUMMARY"] = str(summary)
        result = self.ci("publish", "--repository=o/r", "--pull=7", f"--head={head}", f"--reports={directory}")
        self.assertEqual(result.returncode, 0, result.stderr)
        return summary.read_text()

    def generate(self, log):
        (self.dir / "log").write_text(log)
        (self.dir / "report.json").write_text(json.dumps(report(changed=["x.png"], pages=["p"])))
        return self.ci("generate", "--commit=c", "--main=m", f"--out={self.dir / 'out'}")

    def calls(self):
        return (self.dir / "calls").read_text().split()

    # The runner starts a script's first line with a color.
    LOG = f"built\n\x1b[mREPORT //a/pc21:pc21 a.pc21.pc21 {'a' * 64}/12\nREPORT //g:weather g.weather {'b' * 64}/13\nREPORTS 2\n"

    def test_generate_waits_for_the_deck_and_goes_on(self):
        (self.dir / "away").touch()
        result = self.generate(self.LOG)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.calls(), ["remote", "execute", "execute", "remote", "download", "download"])
        self.assertEqual((self.dir / "digests").read_text().split(), [f"/blobs/{'a' * 64}/12", f"/blobs/{'b' * 64}/13"])
        self.assertEqual(sorted(path.name for path in (self.dir / "out").iterdir()), ["a.pc21.pc21.json", "g.weather.json"])
        self.assertEqual(json.loads((self.dir / "out/g.weather.json").read_text())["label"], "//g:weather")

    def test_generate_does_not_try_a_failure_again(self):
        (self.dir / "broken").touch()
        self.assertEqual(self.generate(self.LOG).returncode, 1)
        self.assertEqual(self.calls(), ["remote"])

    def test_a_report_that_the_log_lost_fails_the_job(self):
        result = self.generate(self.LOG.replace("REPORT //a", "lost"))
        self.assertIn("Read 1 reports from the log, which lists 2", result.stderr)

    def test_the_reports_follow_the_last_commit(self):
        self.assertIn("Nothing differs", self.publish("one", {"weather": report(), "pc21": report()}))
        self.assertEqual(self.github.statuses["one"], ("success", "Nothing differs from main", "https://github.com/o/r/actions/runs/9"))
        self.assertEqual(self.github.artifacts, {})
        self.assertEqual(self.github.labels, ["bug"])

        # A long report has pages. A difference does not block the merge.
        summary = self.publish("two", {"weather": report(changed=["a.png", "c.png", "d.png"], new=["b.png"], pages=["p", "q"]), "pc21": report()})
        self.assertEqual(self.github.statuses["two"][:2], ("success", "1 of 2 comparisons differ from main"))
        self.assertEqual(sorted(self.github.artifacts), ["weather 1 of 2", "weather 2 of 2"])
        self.assertEqual(self.github.labels, ["bug", "review comparisons"])
        self.assertEqual(self.github.artifacts["weather 1 of 2"], {"type": "embedded_html", "body": "p", "commit_oid": "two"})
        self.assertIn("[`//a:b` 1 of 2](", summary)
        self.assertIn("/o/r/pull/7/artifacts/1)", summary)
        self.assertIn(" | 3 | 1 | 0 | 0 | 3 | 50.00 % | 1.00 % | 10.00 % `a.png` |", summary)

        # The reports of a later commit replace the old.
        self.publish("three", {"weather": report(), "pc21": report(changed=["a.png"], pages=["r"])})
        self.assertEqual(sorted(self.github.artifacts), ["pc21"])
        self.assertEqual(self.github.labels, ["bug", "review comparisons"])

        # A run that made none leaves the old, and fails.
        self.assertIn("were not made", self.publish("four", {}))
        self.assertEqual(self.github.statuses["four"][:2], ("failure", "The comparisons were not made"))
        self.assertEqual(sorted(self.github.artifacts), ["pc21"])
        self.assertEqual(self.github.labels, ["bug", "review comparisons"])

        # With no difference left, there is nothing to review.
        self.publish("five", {"weather": report(), "pc21": report()})
        self.assertEqual(self.github.artifacts, {})
        self.assertEqual(self.github.labels, ["bug"])

    def test_a_difference_that_nobody_can_see_is_only_counted(self):
        summary = self.publish("one", {"weather": report(not_visible=["a.png", "b.png"]), "pc21": report()})
        self.assertIn("| `//a:b` | 0 | 0 | 0 | 2, max. ΔE 1.00 `a.png` | 3 |  |  |  |", summary)
        self.assertEqual(self.github.statuses["one"][:2], ("success", "No visible difference from main"))
        self.assertEqual(self.github.artifacts, {})
        self.assertEqual(self.github.labels, ["bug"])

        # Beside one that a person can see, it does not count.
        self.publish("two", {"weather": report(not_visible=["a.png"]), "pc21": report(changed=["c.png"], not_visible=["b.png"], pages=["p"])})
        self.assertEqual(self.github.statuses["two"][:2], ("success", "1 of 2 comparisons differ from main"))
        self.assertEqual(sorted(self.github.artifacts), ["pc21"])
        self.assertEqual(self.github.labels, ["bug", "review comparisons"])

        # A new file is a difference.
        self.publish("three", {"weather": report(new=["a.png"], pages=["p"]), "pc21": report()})
        self.assertEqual(self.github.statuses["three"][:2], ("success", "1 of 2 comparisons differ from main"))

    def test_the_summary_tells_the_speed_of_a_flight(self):
        made = report(changed=["a.mp4", "b.png"], pages=["p"])
        made["changed"][0]["flight"] = {"before": 50.0, "after": 40.0, "slow_before": 21.0, "slow_after": 30.0}
        summary = self.publish("one", {"flights": made})
        self.assertIn("- `a.mp4`: 50.0 fps on `main`, now **40.0 fps** (-20.0 %). 99 % of the frames took less than 21.0 ms, now 30.0 ms.", summary)

    def test_the_summary_tells_the_speed_of_a_heat_map(self):
        made = report(changed=["region.heatmap.json"], pages=["p"])
        made["changed"][0]["flight"] = {"before": 50.0, "after": 40.0, "slow_before": 21.0, "slow_after": 30.0, "of": "cells", "looks": [["pc21 alone, chase", 200.0, 125.0]]}
        summary = self.publish("one", {"heatmap": made})
        self.assertIn("99 % of the cells took less than 21.0 ms, now 30.0 ms. pc21 alone, chase: 200.0 fps, now **125.0 fps**.", summary)


if __name__ == "__main__":
    unittest.main()
