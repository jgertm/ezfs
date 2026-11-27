#!/usr/bin/env python3
"""Writes the dashboard of the agents at work: one static HTML page.

Each agent keeps a file of its tasks, `<dir>/<branch>.md`:

    # What the agent is doing, in a few words
    status: working            (or: done, blocked)
    - [x] a task that is done
    - [ ] a task that is not

and runs this after changing it. The page lists the agents that are not
done first, each with its count of tasks done, and opens to show them.
"""

import argparse
import html
import pathlib
import re
import time

DIR = pathlib.Path.home() / ".local/state/flightsim/agents"
TASK = re.compile(r"^\s*[-*]\s*\[( |x|X)\]\s*(.+)$")


def read(path):
    title, status, tasks = path.stem, "working", []
    for line in path.read_text(errors="replace").splitlines():
        task = TASK.match(line)
        if task:
            tasks.append((task.group(1) != " ", task.group(2).strip()))
        elif line.startswith("# "):
            title = line[2:].strip()
        elif line.lower().startswith("status:"):
            status = line.split(":", 1)[1].strip().lower() or status
    return {"branch": path.stem, "title": title, "status": status, "tasks": tasks, "changed": path.stat().st_mtime}


def ago(seconds):
    minutes = int(seconds // 60)
    if minutes < 1:
        return "just now"
    if minutes < 60:
        return f"{minutes} min ago"
    return f"{minutes // 60} h {minutes % 60} min ago"


def card(agent, now):
    done = sum(1 for is_done, _ in agent["tasks"] if is_done)
    total = len(agent["tasks"])
    share = 100 * done // total if total else 0
    tasks = "".join(
        f'<li class="{"done" if is_done else "todo"}">{html.escape(text)}</li>' for is_done, text in agent["tasks"]
    )
    return f"""<details class="{html.escape(agent["status"])}">
<summary><span class="title">{html.escape(agent["title"])}</span>
<span class="count">{done} of {total} done</span>
<span class="bar"><span style="width:{share}%"></span></span>
<span class="meta">{html.escape(agent["status"])} · {html.escape(agent["branch"])} · updated {ago(now - agent["changed"])}</span></summary>
<ul>{tasks or "<li class='todo'>No tasks listed yet.</li>"}</ul>
</details>"""


PAGE = """<!doctype html>
<html lang="en"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta http-equiv="refresh" content="60">
<title>Flightsim agents</title>
<style>
:root {{ --bg:#f6f6f3; --card:#fff; --text:#1c1c1a; --dim:#6b6b66; --line:#deded8; --go:#2f7d4f; --stop:#b3541e; }}
@media (prefers-color-scheme: dark) {{
  :root {{ --bg:#161614; --card:#20201d; --text:#ecece6; --dim:#9a9a92; --line:#33332f; --go:#5fbf85; --stop:#e08a55; }}
}}
body {{ background:var(--bg); color:var(--text); font:15px/1.45 system-ui,sans-serif; margin:0; padding:24px 16px; }}
main {{ max-width:760px; margin:0 auto; }}
h1 {{ font-size:20px; margin:0 0 4px; }}
h2 {{ font-size:13px; text-transform:uppercase; letter-spacing:.06em; color:var(--dim); margin:28px 0 8px; }}
p.stamp {{ color:var(--dim); margin:0; font-size:13px; }}
details {{ background:var(--card); border:1px solid var(--line); border-radius:8px; margin:8px 0; padding:12px 14px; }}
summary {{ cursor:pointer; display:grid; grid-template-columns:1fr auto; gap:4px 12px; align-items:baseline; }}
.title {{ font-weight:600; }}
.count {{ font-variant-numeric:tabular-nums; color:var(--dim); }}
.bar {{ grid-column:1 / -1; height:6px; background:var(--line); border-radius:3px; overflow:hidden; }}
.bar span {{ display:block; height:100%; background:var(--go); }}
.blocked .bar span {{ background:var(--stop); }}
.meta {{ grid-column:1 / -1; font-size:12px; color:var(--dim); }}
ul {{ margin:12px 0 2px; padding:0; list-style:none; }}
li {{ padding:3px 0 3px 24px; position:relative; }}
li::before {{ position:absolute; left:2px; }}
li.done::before {{ content:"✓"; color:var(--go); }}
li.todo::before {{ content:"○"; color:var(--dim); }}
li.done {{ color:var(--dim); }}
</style></head><body><main>
<h1>Flightsim agents</h1>
<p class="stamp">{stamp}</p>
<h2>At work ({n_active})</h2>
{active}
<h2>Finished ({n_done})</h2>
{finished}
</main></body></html>
"""


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--dir", type=pathlib.Path, default=DIR, help="where the agents' task files are")
    parser.add_argument("--out", type=pathlib.Path, help="the page to write (default: <dir>/dashboard.html)")
    parser.add_argument("--keep-hours", type=float, default=24.0, help="how long a finished agent stays listed")
    args = parser.parse_args()

    now = time.time()
    agents = sorted((read(path) for path in args.dir.glob("*.md")), key=lambda agent: -agent["changed"])
    active = [agent for agent in agents if agent["status"] != "done"]
    finished = [agent for agent in agents if agent["status"] == "done" and now - agent["changed"] < args.keep_hours * 3600]
    none = '<p class="stamp">None.</p>'
    page = PAGE.format(
        stamp=time.strftime("Written %Y-%m-%d %H:%M UTC", time.gmtime(now)),
        n_active=len(active),
        n_done=len(finished),
        active="\n".join(card(agent, now) for agent in active) or none,
        finished="\n".join(card(agent, now) for agent in finished) or none,
    )
    out = args.out or args.dir / "dashboard.html"
    scratch = out.with_suffix(".tmp")
    scratch.write_text(page)
    scratch.replace(out)


if __name__ == "__main__":
    main()
