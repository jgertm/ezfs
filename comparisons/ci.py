#!/usr/bin/env python3
"""Runs the comparisons in GitHub Actions (README.md, "In a pull request").

`generate` makes all comparisons for a change and for main, and a report of
each, `publish` gives the reports to the pull request, `approve` counts the
tick of the reviewer, and `prime` makes the comparisons of main for the
caches.

Bazel runs on a BuildBuddy runner (`bb remote`). Only the standard library
is used: GitHub's runner has no more.
"""

import argparse
import json
import os
import pathlib
import re
import statistics
import subprocess
import sys
import time
import urllib.error
import urllib.parse
import urllib.request

# With a line on the progress now and then: the drawing takes minutes.
BAZEL = "--config=rbe --config=ci --show_progress --show_progress_rate_limit=20"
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
    # BuildBuddy keeps a warm runner for each set of these properties. They
    # are those of the other jobs (presubmit.yml, postsubmit.yml): a runner
    # of its own starts empty, and first downloads 23 GB of sources.
    command = [
        "bb",
        "remote",
        f"--run_from_commit={commit}",
        "--disable_retry",
        f"--timeout={int(timeout)}s",
        f"--container_image={os.environ['RUNNER_IMAGE']}",
        "--runner_exec_properties=EstimatedCPU=8",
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
# comparisons/main/ is a package that the script writes: the files of main
# and a report for each comparison (defs.bzl). A report has the name of its
# comparison's label with dots: GitHub's artifacts take no slash or colon.

GENERATE = r"""
set -euo pipefail
work=$(mktemp -d)
rm -rf comparisons/main
list() {{ bazel query --config=ci 'attr(tags, "\bcomparison\b", //...)'; }}
name() {{ sed 's|^[/:]*||; s|[/:]|.|g' <<<"$1"; }}
git fetch --quiet --depth=1 origin {main}
change=$(git rev-parse HEAD)
list > "$work/of_change"
git checkout --quiet {main}
list > "$work/of_main"
mkdir "$work/main"
if [[ -s $work/of_main ]]; then
  bazel build {bazel} $(<"$work/of_main")
fi
for target in $(<"$work/of_main"); do
  for file in $(bazel cquery {bazel} --output=files "$target"); do
    to=$work/main/$(name "$target")/${{file#bazel-out/*/bin/}}
    mkdir -p "$(dirname "$to")"
    cp -rL "$file" "$to"
  done
done
git checkout --quiet "$change"
reports=$(cat "$work/of_change" "$work/of_main" | sort -u)
{{
  echo 'load("//comparisons:defs.bzl", "report")'
  for target in $reports; do
    after=None
    ! grep -qxF "$target" "$work/of_change" || after="'$target'"
    name=$(name "$target")
    echo "report(name = '$name', before = glob(['$name/**'], allow_empty = True), after = $after)"
  done
}} > "$work/main/BUILD.bazel"
mv "$work/main" comparisons/main
bazel build {bazel} //comparisons/main:all
for target in $reports; do
  report=bazel-bin/comparisons/main/$(name "$target").json
  echo "REPORT $target $(name "$target") $(sha256sum "$report" | cut -d' ' -f1)/$(stat -Lc %s "$report")"
done
echo "REPORTS $(wc -w <<<"$reports")"
"""

PRIME = r"""
set -euo pipefail
bazel build {bazel} //... $(bazel query --config=ci 'attr(tags, "\bcomparison\b", //...)')
"""


def generate(args):
    log = on_the_deck(GENERATE.format(main=args.main, bazel=BAZEL), args.commit, args.hours)
    reports = re.findall(r"^REPORT (\S+) (\S+) ([0-9a-f]{64}/\d+)$", log, re.MULTILINE)
    made = re.search(r"^REPORTS (\d+)$", log, re.MULTILINE)
    if not reports or not made or int(made[1]) != len(reports):
        sys.exit(f"::error::Read {len(reports)} reports from the log, which lists {made[1] if made else 'no number'}.")
    args.out.mkdir(parents=True, exist_ok=True)
    for label, name, digest in reports:
        out = args.out / f"{name}.json"
        subprocess.run(["bb", "download", f"--output_file={out}", f"/blobs/{digest}"], check=True)
        report = json.loads(out.read_text()) | {"label": label}
        out.write_text(json.dumps(report))
        print(f"{label}: " + ", ".join(f"{n} {what}" for what, n in counts(report).items()))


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


def percent(part):
    return "< 0.01 %" if 0 < part < 0.0001 else f"{part * 100:.2f} %"


def amounts(report):
    """How much the changed files of a report changed, for the table."""
    changed = report["changed"]
    if not changed:
        return ["", "", ""]
    # The report has them in the order of the difference.
    largest = changed[0]
    return [percent(statistics.median(c[key] for c in changed)) for key in ("part", "difference")] + [f"{percent(largest['difference'])} `{largest['name']}`"]


def flights(report):
    """A line on the speed of each flight and heat map that changed."""
    return [
        f"- `{file['name']}`: {f['before']:.1f} fps on `main`, now **{f['after']:.1f} fps** ({(f['after'] / f['before'] - 1) * 100:+.1f} %). "
        f"99 % of the {f.get('of', 'frames')} took less than {f['slow_before']:.1f} ms, now {f['slow_after']:.1f} ms."
        + "".join(f" {name}: {before:.1f} fps, now **{after:.1f} fps**." for name, before, after in f.get("looks", []))
        for file in report["changed"]
        if (f := file.get("flight"))
    ]


def verdict(state):
    """The commit status for a comment's state."""
    if state["failed"]:
        return "failure", "The comparisons were not made"
    if not state["differs"]:
        return "success", "Nothing differs from main"
    if state["approved"]:
        return "success", "Reviewed"
    return "pending", f"Open the reports, then tick “{TICK}”"


def body(state, rows, speeds, ticked):
    """The comment: a table with a row for each comparison that differs, and
    the speeds of the flights."""
    lines = ["<!-- comparisons " + json.dumps(state) + " -->", "### Comparisons", ""]
    if rows:
        lines += [
            "| Report | Changed | New | Removed | Same | Pixels changed (median) | Difference (median) | Largest difference |",
            "|---|--:|--:|--:|--:|--:|--:|---|",
            *rows,
            "",
            "The statistics are of the changed files. The difference is the mean over all pixels: 100 % is from black to white.",
            "",
        ]
        if speeds:
            lines += ["Speed on the Steam Deck:", "", *speeds, ""]
    elif not state["failed"]:
        lines += ["Nothing differs from `main`.", ""]
    if state["failed"]:
        lines += ["The comparisons were not made. Read the log of the job `generate-comparisons`, and run it again.", ""]
    if rows:
        lines += [f"- [{'x' if ticked else ' '}] {TICK}"]
    return "\n".join(lines)


def publish(args):
    github = GitHub(args.repository)
    reports = {path.stem: json.loads(path.read_text()) for path in sorted(args.reports.glob("*.json"))}
    failed = not reports

    artifacts, rows = [], []
    for name, report in reports.items():
        if not report["pages"]:
            continue
        links = []
        for n, page in enumerate(report["pages"], 1):
            artifact = name if len(report["pages"]) == 1 else f"{name} {n} of {len(report['pages'])}"
            made = github.call("PUT", f"/pulls/{args.pull}/artifacts/{urllib.parse.quote(artifact)}", {"type": "embedded_html", "body": page, "commit_oid": args.head})
            artifacts.append(artifact)
            shown = f"`{report['label']}`" + artifact.removeprefix(name)
            links.append(f"[{shown}]({github.page}/pull/{args.pull}/artifacts/{made['number']})")
        rows.append(f"| {'<br>'.join(links)} | " + " | ".join([*map(str, counts(report).values()), *amounts(report)]) + " |")

    speeds = [line for report in reports.values() for line in flights(report)]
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
        github.call("PATCH", f"/issues/comments/{comment['id']}", {"body": body(state, rows, speeds, state["approved"] or TICKED.search(comment["body"]))})
    elif rows or failed:
        url = github.call("POST", f"/issues/{args.pull}/comments", {"body": body(state, rows, speeds, False)})["html_url"]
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

    def on_github(sub):
        sub.add_argument("--repository", required=True, help="owner/name")
        sub.add_argument("--pull", required=True, type=int, help="the pull request's number")

    sub = command(generate, "make all comparisons and their reports")
    sub.add_argument("--commit", required=True, help="the commit to build: the merge of the pull request into main")
    sub.add_argument("--main", required=True, help="the commit of main that it is compared with")
    sub.add_argument("--hours", type=float, default=5, help="how long to wait for the Steam Deck")
    sub.add_argument("--out", required=True, type=pathlib.Path, help="the directory for the reports, <name>.json")

    sub = command(prime, "make the comparisons of a commit, for the caches")
    sub.add_argument("--commit", required=True)
    sub.add_argument("--hours", type=float, default=5, help="how long to wait for the Steam Deck")

    sub = command(publish, "give the reports to the pull request, and set its status")
    on_github(sub)
    sub.add_argument("--head", required=True, help="the pull request's own last commit")
    sub.add_argument("--reports", required=True, type=pathlib.Path, help="the directory of `generate`, empty or missing if it failed")

    on_github(command(approve, "count the reviewer's tick"))
    args = parser.parse_args()
    args.run(args)


if __name__ == "__main__":
    main()
