"""The comparisons of a pull request from the job matrix to the tick, with a
made-up `bb` and a made-up GitHub."""

import http.server
import json
import os
import pathlib
import re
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
  download) cp report.json "${2#--output_file=}" ;;
esac
"""


class Api(http.server.BaseHTTPRequestHandler):
    """GitHub's comments, artifacts and statuses, in `server`."""

    def answer(self):
        size = int(self.headers.get("Content-Length") or 0)
        sent = json.loads(self.rfile.read(size)) if size else None
        path = self.path.removeprefix("/repos/o/r")
        github, code, reply = self.server, 200, {}
        if self.command == "GET":
            reply = github.comments if path.endswith("&page=1") else []
        elif path.startswith("/statuses/"):
            github.statuses[path.rpartition("/")[2]] = (sent["state"], sent["description"])
        elif path.startswith("/pulls/7/artifacts/"):
            name = path.rpartition("/")[2].replace("%20", " ")
            if self.command == "DELETE":
                del github.artifacts[name]
                code = 204
            else:
                github.artifacts[name] = sent
                reply = {"number": len(github.artifacts)}
        elif self.command == "POST":
            reply = {"id": 5, "user": {"type": "Bot"}, "html_url": "the-comment", **sent}
            github.comments.append(reply)
        else:
            next(c for c in github.comments if path.endswith(f"/{c['id']}")).update(sent)
        self.send_response(code)
        self.end_headers()
        if code != 204:
            self.wfile.write(json.dumps(reply).encode())

    do_GET = do_POST = do_PUT = do_PATCH = do_DELETE = answer

    def log_message(self, *_):
        pass


def report(changed=(), new=(), pages=()):
    return {"changed": list(changed), "new": list(new), "removed": [], "same": 3, "pages": list(pages)}


class Comparisons(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.dir = pathlib.Path(directory.name)
        (self.dir / "bb").write_text(BB)
        (self.dir / "bb").chmod(0o755)
        self.github = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Api)
        self.github.comments = [{"id": 1, "user": {"type": "User"}, "body": "- [x] I reviewed the reports"}]
        self.github.artifacts, self.github.statuses = {}, {}
        threading.Thread(target=self.github.serve_forever, daemon=True).start()
        self.addCleanup(self.github.server_close)
        self.addCleanup(self.github.shutdown)
        self.env = os.environ | {
            "PATH": f"{self.dir}:{os.environ['PATH']}",
            "STATE": str(self.dir),
            "BUILDBUDDY_API_KEY": "key",
            "RUNNER_IMAGE": "docker://image",
            "GITHUB_TOKEN": "token",
            "GITHUB_API_URL": f"http://127.0.0.1:{self.github.server_address[1]}",
            "DECK_PAUSE": "0",
        }

    def ci(self, *args):
        return subprocess.run([sys.executable, str(CI), *map(str, args)], env=self.env, capture_output=True, text=True)

    def publish(self, head, reports, matrix=("weather", "pc21")):
        directory = self.dir / f"reports-{head}"
        directory.mkdir()
        for name, made in reports.items():
            (directory / f"{name}.json").write_text(json.dumps(made))
        result = self.ci("publish", "--repository=o/r", "--pull=7", f"--head={head}", f"--reports={directory}", "--matrix", json.dumps([{"name": name} for name in matrix]) if matrix else "")
        self.assertEqual(result.returncode, 0, result.stderr)

    def tick(self, mark):
        comment = self.github.comments[-1]
        comment["body"] = re.sub(r"- \[.\]", f"- [{mark}]", comment["body"])
        result = self.ci("approve", "--repository=o/r", "--pull=7")
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_find_lists_the_comparisons_of_both_sides(self):
        # The runner starts a script's first line with a color.
        log = (
            "\x1b[mCOMPARISON change //a/pc21:pc21_comparison\nCOMPARISON change //gallery:weather_comparison\nCOMPARISONS change 2\nnoise\n"
            "\x1b[0;32mCOMPARISON main //gallery:weather_comparison\nCOMPARISON main //gallery:old_comparison\nCOMPARISONS main 2\n"
        )
        (self.dir / "log").write_text(log)
        result = self.ci("find", "--commit=c", "--main=m", f"--output={self.dir / 'output'}")
        self.assertEqual(result.returncode, 0, result.stderr)
        matrix = json.loads((self.dir / "output").read_text().removeprefix("matrix="))
        self.assertEqual(
            [(e["name"], e["target"], e["change"], e["main"]) for e in matrix],
            [("pc21", "//a/pc21:pc21_comparison", True, False), ("old", "//gallery:old_comparison", False, True), ("weather", "//gallery:weather_comparison", True, True)],
        )

        # A line that is lost fails the job.
        (self.dir / "log").write_text(log.replace("COMPARISON main //gallery:old", "lost"))
        self.assertIn("Read 1 comparisons of main", self.ci("find", "--commit=c", "--main=m", f"--output={self.dir / 'output'}").stderr)

    def compare(self, *sides):
        (self.dir / "log").write_text(f"built\n\x1b[mREPORT {'a' * 64}/12\n")
        (self.dir / "report.json").write_text(json.dumps(report(changed=["x.png"], pages=["p"])))
        return self.ci("compare", "--commit=c", "--main=m", "--target=//g:weather_comparison", *sides, f"--out={self.dir / 'out/weather.json'}")

    def test_compare_waits_for_the_deck_and_goes_on(self):
        (self.dir / "away").touch()
        result = self.compare("--on-main", "--on-change")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual((self.dir / "calls").read_text().split(), ["remote", "execute", "execute", "remote", "download"])
        self.assertEqual(json.loads((self.dir / "out/weather.json").read_text())["changed"], ["x.png"])

    def test_compare_does_not_try_a_failure_again(self):
        (self.dir / "broken").touch()
        self.assertEqual(self.compare("--on-main", "--on-change").returncode, 1)
        self.assertEqual((self.dir / "calls").read_text().split(), ["remote"])

    def test_compare_builds_only_the_sides_that_have_the_target(self):
        self.compare("--on-change")
        self.assertIn("if false; then", (self.dir / "script").read_text())
        self.compare("--on-main")
        self.assertNotIn("--//comparisons:compared", (self.dir / "script").read_text())

    def test_a_tick_covers_the_pull_request(self):
        # Nothing differs: no comment.
        self.publish("one", {"weather": report(), "pc21": report()})
        self.assertEqual(self.github.statuses["one"], ("success", "Nothing differs from main"))
        self.assertEqual((len(self.github.comments), self.github.artifacts), (1, {}))

        # A long report has pages. A merge waits for the tick.
        self.publish("two", {"weather": report(changed=["a.png"], new=["b.png"], pages=["p", "q"]), "pc21": report()})
        self.assertEqual(self.github.statuses["two"][0], "pending")
        self.assertEqual(sorted(self.github.artifacts), ["weather 1 of 2", "weather 2 of 2"])
        self.assertEqual(self.github.artifacts["weather 1 of 2"], {"type": "embedded_html", "body": "p", "commit_oid": "two"})
        body = self.github.comments[-1]["body"]
        self.assertIn("/o/r/pull/7/artifacts/1)", body)
        self.assertIn(" | 1 | 1 | 0 | 3 |", body)
        self.assertIn("- [ ] I reviewed", body)

        # The tick can be taken back.
        self.tick("x")
        self.assertEqual(self.github.statuses["two"], ("success", "Reviewed"))
        self.tick(" ")
        self.assertEqual(self.github.statuses["two"][0], "pending")
        self.tick("x")

        # It counts for a later commit, whose reports replace the old.
        self.publish("three", {"weather": report(), "pc21": report(changed=["a.png"], pages=["r"])})
        self.assertEqual(self.github.statuses["three"], ("success", "Reviewed"))
        self.assertEqual(sorted(self.github.artifacts), ["pc21"])
        self.assertEqual(len(self.github.comments), 2)
        self.assertIn("- [x] I reviewed", self.github.comments[-1]["body"])

        # What was not drawn blocks, also with the tick.
        self.publish("four", {"weather": report()})
        self.assertEqual(self.github.statuses["four"], ("failure", "Not compared: pc21"))
        self.publish("five", {}, matrix=())
        self.assertEqual(self.github.statuses["five"], ("failure", "Not compared: all"))

    def test_a_tick_that_is_not_counted_yet_stays_and_does_not_count(self):
        differs = {"weather": report(changed=["a.png"], pages=["p"]), "pc21": report()}
        self.publish("one", differs)
        comment = self.github.comments[-1]
        comment["body"] = comment["body"].replace("- [ ]", "- [x]")
        self.publish("two", differs)
        self.assertEqual(self.github.statuses["two"][0], "pending")
        self.tick("x")
        self.assertEqual(self.github.statuses["two"], ("success", "Reviewed"))


if __name__ == "__main__":
    unittest.main()
