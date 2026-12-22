#!/usr/bin/env python3
"""Runs the comparisons in GitHub Actions (README.md, "In a pull request").

`find` lists the comparisons of a change and of main for the job matrix,
`compare` makes the report of one, `publish` gives the reports to the pull
request, `approve` counts the tick of the reviewer, and `prime` makes the
comparisons of main for the caches.

Bazel runs on a BuildBuddy runner (`bb remote`). Only the standard library
is used: GitHub's runner has no more.
"""

import argparse
import collections
import json
import os
import pathlib
import re
import shlex
import subprocess
import sys
import time
import urllib.error
import urllib.parse
import urllib.request

BAZEL = "--config=rbe --config=ci"
# An action for the Deck fails with this if the Deck sleeps or is off.
AWAY = 'No registered executors in pool "deck"'
# The commit status that a merge requires.
STATUS = "comparisons"
# How the comment is found, with what the next run must know about it.
MARK = re.compile(r"<!-- comparisons (\{.*\}) -->")
# Colors, which the runner's log has also at the start of a script's line.
ESCAPES = re.compile(r"\x1b\[[0-9;?]*[A-Za-z]")
TICK = "I reviewed the reports"
TICKED = re.compile(r"^- \[[xX]\] " + TICK, re.MULTILINE)


# BuildBuddy


def remote(script, commit, timeout):
    """Runs a script with Bazel on a BuildBuddy runner: its status and log."""
    command = [
        "bb",
        "remote",
        f"--run_from_commit={commit}",
        "--disable_retry",
        f"--timeout={int(timeout)}s",
        f"--container_image={os.environ['RUNNER_IMAGE']}",
        "--runner_exec_properties=EstimatedCPU=4",
        "--runner_exec_properties=EstimatedMemory=16GB",
        "--runner_exec_properties=EstimatedFreeDiskBytes=80GB",
        f"--script={script}",
    ]
    lines = []
    process = subprocess.Popen(command, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, errors="replace")
    try:
        for line in process.stdout:
            print(line, end="", flush=True)
            lines.append(ESCAPES.sub("", line))
        return process.wait(), "".join(lines)
    except KeyboardInterrupt:
        # A cancelled job stops its runner too.
        process.terminate()
        process.wait()
        raise


def deck_is_there():
    """Asks BuildBuddy to run nothing on the Deck: it refuses if no worker is there."""
    properties = ["OSFamily=Linux", "Pool=deck", "use-self-hosted-executors=true", "workload-isolation-type=none"]
    result = subprocess.run(
        ["bb", "execute", "--remote_timeout=60s", f"--remote_header=x-buildbuddy-api-key={os.environ['BUILDBUDDY_API_KEY']}"] + [f"--exec_properties={p}" for p in properties] + ["--", "/usr/bin/true"],
        capture_output=True,
        text=True,
    )
    if result.returncode and AWAY not in result.stderr + result.stdout:
        sys.exit(f"ci.py: BuildBuddy does not say whether the Deck is there: {result.stderr}")
    return result.returncode == 0


def on_the_deck(script, commit, hours, pause=float(os.environ.get("DECK_PAUSE", 60))):
    """Runs a script whose actions may need the Deck, and gives its log.

    A build that found no worker waits for one and goes on: what is drawn
    is in the cache. Every other failure ends the job.
    """
    deadline = time.monotonic() + hours * 3600
    while time.monotonic() < deadline:
        status, log = remote(script, commit, max(60, deadline - time.monotonic()))
        if status == 0:
            return log
        if AWAY not in log:
            sys.exit(status)
        print("The Steam Deck is asleep or off. The job waits for it.", flush=True)
        while time.monotonic() < deadline and not deck_is_there():
            time.sleep(pause)
    sys.exit(f"::error::The Steam Deck did not draw all within {hours:g} hours. Wake it, and run this job again.")


# The scripts for the runner. They start in a checkout of the change.

FIND = """
set -euo pipefail
list() {{
  found=$(bazel query --config=ci 'attr(tags, "\\bcomparison\\b", //...)')
  sed "s/^/COMPARISON $1 /" <<<"$found"
  echo "COMPARISONS $1 $(grep -c // <<<"$found" || true)"
}}
git fetch --quiet --depth=1 origin {main}
change=$(git rev-parse HEAD)
list change
git checkout --quiet {main}
list main
git checkout --quiet "$change"
"""

COMPARE = """
set -euo pipefail
files=$(mktemp -d)
rm -rf comparisons/main
if {on_main}; then
  git fetch --quiet --depth=1 origin {main}
  change=$(git rev-parse HEAD)
  git checkout --quiet {main}
  bazel build {bazel} {target}
  bazel cquery {bazel} --output=files {target} | while read -r file; do
    to=$files/${{file#bazel-out/*/bin/}}
    mkdir -p "$(dirname "$to")"
    cp -rL "$file" "$to"
  done
  git checkout --quiet "$change"
fi
mv "$files" comparisons/main
bazel build {bazel} {compared} //comparisons:report
report=bazel-bin/comparisons/report.json
echo "REPORT $(sha256sum $report | cut -d' ' -f1)/$(stat -Lc %s $report)"
"""

PRIME = """
set -euo pipefail
bazel build {bazel} //... $(bazel query --config=ci 'attr(tags, "\\bcomparison\\b", //...)')
"""


def find(args):
    status, log = remote(FIND.format(main=args.main), args.commit, 3600)
    if status:
        sys.exit(status)
    sides = collections.defaultdict(set)
    for side, target in re.findall(r"^COMPARISON (change|main) (//\S+)$", log, re.MULTILINE):
        sides[target].add(side)
    for side in ("change", "main"):
        listed = re.search(rf"^COMPARISONS {side} (\d+)$", log, re.MULTILINE)
        read = sum(side in of for of in sides.values())
        if not listed or int(listed[1]) != read:
            sys.exit(f"::error::Read {read} comparisons of {side} from the log, which lists {listed[1] if listed else 'no number'}.")
    if not sides:
        sys.exit("::error::No target has the tag `comparison`.")
    matrix = [{"target": target, "name": name, "change": "change" in sides[target], "main": "main" in sides[target]} for name, target in names(sides).items()]
    with open(args.output, "a") as output:
        output.write(f"matrix={json.dumps(matrix)}\n")


def names(targets):
    """A name to read for each target: `weather` for //gallery:weather_comparison."""
    result = {}
    for target in sorted(targets):
        name = target.rpartition(":")[2].rpartition("/")[2].removesuffix("_comparison")
        if name in result:
            sys.exit(f"::error::{target} and {result[name]} are both called `{name}`.")
        result[name] = target
    return result


def compare(args):
    script = COMPARE.format(
        main=args.main,
        bazel=BAZEL,
        target=shlex.quote(args.target),
        on_main="true" if args.on_main else "false",
        compared=shlex.quote(f"--//comparisons:compared={args.target}") if args.on_change else "",
    )
    log = on_the_deck(script, args.commit, args.hours)
    digest = re.search(r"^REPORT ([0-9a-f]{64}/\d+)$", log, re.MULTILINE)
    if not digest:
        sys.exit("::error::The build says no report.")
    args.out.parent.mkdir(parents=True, exist_ok=True)
    subprocess.run(["bb", "download", f"--output_file={args.out}", f"/blobs/{digest[1]}"], check=True)
    report = json.loads(args.out.read_text())
    print(f"{args.target}: " + ", ".join(f"{n} {what}" for what, n in counts(report).items()))


def prime(args):
    on_the_deck(PRIME.format(bazel=BAZEL), args.commit, args.hours)


# GitHub


class GitHub:
    def __init__(self, repository):
        self.url = f"{os.environ.get('GITHUB_API_URL', 'https://api.github.com')}/repos/{repository}"
        self.page = f"{os.environ.get('GITHUB_SERVER_URL', 'https://github.com')}/{repository}"

    def call(self, method, path, body=None):
        request = urllib.request.Request(
            self.url + path,
            method=method,
            data=None if body is None else json.dumps(body).encode(),
            headers={"Authorization": f"Bearer {os.environ['GITHUB_TOKEN']}", "Accept": "application/vnd.github+json", "Content-Type": "application/json"},
        )
        try:
            with urllib.request.urlopen(request) as response:
                text = response.read()
                return json.loads(text) if text else None
        except urllib.error.HTTPError as error:
            sys.exit(f"::error::{method} {path}: {error.code} {error.read().decode(errors='replace')[:500]}")

    def comment(self, pull):
        """The comment of the comparisons on a pull request, or None."""
        page = 1
        while comments := self.call("GET", f"/issues/{pull}/comments?per_page=100&page={page}"):
            for comment in comments:
                if comment["user"]["type"] == "Bot" and MARK.search(comment["body"]):
                    return comment
            page += 1

    def status(self, commit, state, description, url):
        self.call("POST", f"/statuses/{commit}", {"context": STATUS, "state": state, "description": description[:140], "target_url": url})


def counts(report):
    return {what: len(report[what]) for what in ("changed", "new", "removed")} | {"same": report["same"]}


def verdict(state):
    """The commit status for a comment's state."""
    if state["failed"]:
        return "failure", "Not compared: " + ", ".join(state["failed"])
    if not state["differs"]:
        return "success", "Nothing differs from main"
    if state["approved"]:
        return "success", "Reviewed"
    return "pending", f"Open the reports, then tick “{TICK}”"


def body(state, rows, ticked):
    """The comment: a table with a row for each comparison that differs."""
    lines = ["<!-- comparisons " + json.dumps(state) + " -->", "### Comparisons", ""]
    if rows:
        lines += ["| Report | Changed | New | Removed | Same |", "|---|--:|--:|--:|--:|", *rows, ""]
    elif not state["failed"]:
        lines += ["Nothing differs from `main`.", ""]
    if state["failed"]:
        lines += ["Not compared: " + ", ".join(state["failed"]) + ". Read the log of the job, and run it again.", ""]
    if rows:
        lines += [f"- [{'x' if ticked else ' '}] {TICK}"]
    return "\n".join(lines)


def publish(args):
    github = GitHub(args.repository)
    matrix = json.loads(args.matrix) if args.matrix else []
    reports = {entry["name"]: args.reports / f"{entry['name']}.json" for entry in matrix}
    reports = {name: json.loads(path.read_text()) if path.exists() else None for name, path in reports.items()}
    # Without a list nothing was compared.
    failed = [name for name, report in reports.items() if report is None] or ([] if matrix else ["all"])

    artifacts, rows = [], []
    for name, report in reports.items():
        if not report or not report["pages"]:
            continue
        links = []
        for n, page in enumerate(report["pages"], 1):
            artifact = name if len(report["pages"]) == 1 else f"{name} {n} of {len(report['pages'])}"
            made = github.call("PUT", f"/pulls/{args.pull}/artifacts/{urllib.parse.quote(artifact)}", {"type": "embedded_html", "body": page, "commit_oid": args.head})
            artifacts.append(artifact)
            links.append(f"[{artifact}]({github.page}/pull/{args.pull}/artifacts/{made['number']})")
        rows.append(f"| {'<br>'.join(links)} | " + " | ".join(str(n) for n in counts(report).values()) + " |")

    comment = github.comment(args.pull)
    old = json.loads(MARK.search(comment["body"])[1]) if comment else {"artifacts": [], "approved": False}
    # A tick counts for the pull request, also for later commits.
    state = {"head": args.head, "artifacts": artifacts, "differs": bool(rows), "failed": failed, "approved": old["approved"]}
    if not failed:
        for artifact in set(old["artifacts"]) - set(artifacts):
            github.call("DELETE", f"/pulls/{args.pull}/artifacts/{urllib.parse.quote(artifact)}")
    else:
        state["artifacts"] = sorted(set(old["artifacts"]) | set(artifacts))
    url = f"{github.page}/pull/{args.pull}"
    if comment:
        url = comment["html_url"]
        # A tick that `approve` has not counted yet stays for it.
        github.call("PATCH", f"/issues/comments/{comment['id']}", {"body": body(state, rows, state["approved"] or TICKED.search(comment["body"]))})
    elif rows or failed:
        url = github.call("POST", f"/issues/{args.pull}/comments", {"body": body(state, rows, False)})["html_url"]
    github.status(args.head, *verdict(state), url)


def approve(args):
    """Counts the tick, or its removal, that the reviewer made in the comment."""
    github = GitHub(args.repository)
    comment = github.comment(args.pull)
    if not comment:
        sys.exit("::error::The pull request has no comment of the comparisons.")
    text = comment["body"]
    state = json.loads(MARK.search(text)[1])
    approved = bool(TICKED.search(text))
    if approved == state["approved"]:
        return
    state["approved"] = approved
    mark = "<!-- comparisons " + json.dumps(state) + " -->"
    github.call("PATCH", f"/issues/comments/{comment['id']}", {"body": MARK.sub(lambda _: mark, text)})
    # A newer commit gets its status when it is compared.
    github.status(state["head"], *verdict(state), comment["html_url"])


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(required=True, metavar="command")

    def command(run, about):
        sub = commands.add_parser(run.__name__, help=about)
        sub.set_defaults(run=run)
        return sub

    def commits(sub):
        sub.add_argument("--commit", required=True, help="the commit to build: the merge of the pull request into main")
        sub.add_argument("--main", required=True, help="the commit of main that it is compared with")

    def on_github(sub):
        sub.add_argument("--repository", required=True, help="owner/name")
        sub.add_argument("--pull", required=True, type=int, help="the pull request's number")

    sub = command(find, "list the comparisons, for the job matrix")
    commits(sub)
    sub.add_argument("--output", required=True, help="the file for the job's outputs, $GITHUB_OUTPUT")

    sub = command(compare, "make the report of one comparison")
    commits(sub)
    sub.add_argument("--target", required=True, help="its label")
    sub.add_argument("--on-main", action="store_true", help="main has the target")
    sub.add_argument("--on-change", action="store_true", help="the change has the target")
    sub.add_argument("--hours", type=float, default=5, help="how long to wait for the Steam Deck")
    sub.add_argument("--out", required=True, type=pathlib.Path, help="the report to write")

    sub = command(prime, "make the comparisons of a commit, for the caches")
    sub.add_argument("--commit", required=True)
    sub.add_argument("--hours", type=float, default=5, help="how long to wait for the Steam Deck")

    sub = command(publish, "give the reports to the pull request, and set its status")
    on_github(sub)
    sub.add_argument("--head", required=True, help="the pull request's own last commit")
    sub.add_argument("--matrix", required=True, help="what `find` listed, empty if it failed")
    sub.add_argument("--reports", required=True, type=pathlib.Path, help="the directory with <name>.json of each comparison")

    on_github(command(approve, "count the reviewer's tick"))
    args = parser.parse_args()
    args.run(args)


if __name__ == "__main__":
    main()
