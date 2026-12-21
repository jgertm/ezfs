"""A treemap of a Bazel disk cache: what takes its space, and how a build used it.

    python3 tools/ci/cache_treemap.py --cache DIR --log EXEC_LOG --since MARK --out treemap.html

The execution log (`--execution_log_json_file`) names the action that made
each output, by digest. The mark is a file touched before the build: Bazel
sets the time of each entry that it reads or writes, so an entry older than
the mark was not used. See tools/ci/README.md.
"""

import argparse
import html
import json
import os
from collections import defaultdict

READ = "read"
WRITTEN = "written"
UNKNOWN = "unknown"
UNUSED = "unused"

# Labels and colours (light, dark): the dataviz reference palette, slots
# 1, 2 and 3, and a neutral for what the build did not use.
STATUSES = [
    (READ, "Read from the cache", "#257de0", "#338ced"),
    (WRITTEN, "Written by this build", "#f47230", "#e76624"),
    (UNKNOWN, "Used, no action in the log", "#00b894", "#00a888"),
    (UNUSED, "Not used: removed after a complete build", "#c2c2c2", "#474747"),
]


def spawns(chunks):
    """The SpawnExec objects of an execution log, given as text chunks.
    Bazel writes them one after another, each pretty-printed over many
    lines."""
    decoder = json.JSONDecoder()
    buffer = ""
    for chunk in chunks:
        buffer += chunk
        at = 0
        while True:
            while at < len(buffer) and buffer[at].isspace():
                at += 1
            try:
                spawn, at = decoder.raw_decode(buffer, at)
            except json.JSONDecodeError:
                break
            yield spawn
        buffer = buffer[at:]
    if buffer.strip():
        raise ValueError(f"the execution log ends inside an object: {buffer[:80]!r}")


def seconds(duration):
    """Seconds of a protobuf Duration in JSON, such as "1.5s"."""
    return float(duration[:-1]) if duration else 0.0


def read_log(chunks):
    """From the execution log: digest -> {target, mnemonic, path, hit}, and
    target -> [seconds, actions, cache hits]. The first action to name a
    digest keeps it. The time of a cache hit is the time to fetch it."""
    found = {}
    times = defaultdict(lambda: [0.0, 0, 0])
    for spawn in spawns(chunks):
        target = spawn.get("targetLabel", "")
        hit = bool(spawn.get("cacheHit"))
        time = times[target or "(no target)"]
        time[0] += seconds(spawn.get("metrics", {}).get("totalTime") or spawn.get("walltime"))
        time[1] += 1
        time[2] += hit
        for output in spawn.get("actualOutputs", []):
            digest = output.get("digest", {}).get("hash")
            if digest and digest not in found:
                found[digest] = {
                    "target": target,
                    "mnemonic": spawn.get("mnemonic", ""),
                    "path": output.get("path", ""),
                    "hit": hit,
                }
    return found, dict(times)


def entries(cache, since):
    """The files of the disk cache: {kind, digest, size, used}."""
    found = []
    for kind in ("cas", "ac"):
        for root, _, files in os.walk(os.path.join(cache, kind)):
            for name in files:
                stat = os.stat(os.path.join(root, name))
                found.append({"kind": kind, "digest": name, "size": stat.st_size, "used": stat.st_mtime > since})
    return found


def package(label):
    """The package of a target label: `//a/b` for `//a/b:c`. Every external
    repository is one group."""
    if not label:
        return "(no target)"
    if label.startswith("@"):
        return "(external repositories)"
    return label.split(":", 1)[0]


def classify(entry, made):
    """An entry's status, package, target and mnemonic."""
    if entry["kind"] == "ac":
        group = ("(action cache)", "action results", "AC")
    else:
        output = made.get(entry["digest"])
        group = (package(output["target"]), output["target"] or "(no target)", output["mnemonic"]) if output else ("(no action)", "outputs no action named", "")
    if not entry["used"]:
        status = UNUSED
    elif entry["kind"] == "ac":
        status = UNKNOWN
    elif entry["digest"] not in made:
        status = UNKNOWN
    else:
        status = READ if made[entry["digest"]]["hit"] else WRITTEN
    return (status, *group)


def tree(cache_entries, made):
    """Package -> target -> [(mnemonic, status, bytes, files, largest path)]."""
    leaves = defaultdict(lambda: {"bytes": 0, "files": 0, "largest": (0, "")})
    for entry in cache_entries:
        status, pkg, target, mnemonic = classify(entry, made)
        leaf = leaves[(pkg, target, mnemonic, status)]
        leaf["bytes"] += entry["size"]
        leaf["files"] += 1
        path = made.get(entry["digest"], {}).get("path", "")
        if entry["size"] > leaf["largest"][0]:
            leaf["largest"] = (entry["size"], path)
    packages = defaultdict(lambda: defaultdict(list))
    for (pkg, target, mnemonic, status), leaf in leaves.items():
        packages[pkg][target].append([mnemonic, status, leaf["bytes"], leaf["files"], leaf["largest"][1]])
    return {pkg: dict(targets) for pkg, targets in packages.items()}


def totals(packages):
    """Bytes and files by status."""
    found = {status: [0, 0] for status, *_ in STATUSES}
    for targets in packages.values():
        for leaves in targets.values():
            for _, status, size, files, _ in leaves:
                found[status][0] += size
                found[status][1] += files
    return found


def gb(size):
    return f"{size / 1e9:.2f} GB"


def render(packages, times, title):
    """The page: a treemap, a legend, and a table of the totals and of the
    largest targets."""
    sums = totals(packages)
    whole = sum(size for size, _ in sums.values())
    targets = sorted(
        ((sum(leaf[2] for leaf in leaves), target, pkg) for pkg, ts in packages.items() for target, leaves in ts.items()),
        reverse=True,
    )[:30]
    status_rows = "".join(
        f'<tr><td><span class="key" style="background:var(--{status})"></span>{html.escape(label)}</td>'
        f"<td>{gb(sums[status][0])}</td><td>{sums[status][1]:,}</td></tr>"
        for status, label, *_ in STATUSES
    )
    target_rows = "".join(f"<tr><td>{html.escape(target)}</td><td>{gb(size)}</td></tr>" for size, target, _ in targets)
    colours = "".join(f"--{s}:{light};" for s, _, light, _ in STATUSES)
    dark = "".join(f"--{s}:{d};" for s, _, _, d in STATUSES)
    labels = {status: label for status, label, *_ in STATUSES}
    return (
        PAGE.replace("{{TITLE}}", html.escape(title))
        .replace("{{WHOLE}}", gb(whole))
        .replace("{{LIGHT}}", colours)
        .replace("{{DARK}}", dark)
        .replace("{{STATUS_ROWS}}", status_rows)
        .replace("{{TARGET_ROWS}}", target_rows)
        .replace("{{DATA}}", json.dumps({"packages": packages, "times": times, "labels": labels}, separators=(",", ":")).replace("</", "<\\/"))
    )


PAGE = """<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{{TITLE}}</title>
<style>
:root { --surface:#ffffff; --plane:#f9f9f9; --ink:#191919; --ink2:#666666; --line:#e7e7e7; {{LIGHT}} }
@media (prefers-color-scheme: dark) {
  :root { --surface:#191919; --plane:#0b0b0b; --ink:#efefef; --ink2:#9c9c9c; --line:#303030; {{DARK}} }
}
body { margin:0; padding:24px; background:var(--plane); color:var(--ink); font:14px/1.4 system-ui, sans-serif; }
h1 { font-size:20px; margin:0 0 4px; }
.sub { color:var(--ink2); margin:0 0 16px; }
.legend { display:flex; flex-wrap:wrap; gap:16px; margin:0 0 12px; color:var(--ink2); }
.key { display:inline-block; width:12px; height:12px; border-radius:3px; margin-right:6px; vertical-align:-1px; }
nav { margin:0 0 8px; color:var(--ink2); }
nav a { color:var(--ink); cursor:pointer; text-decoration:underline; }
#map { position:relative; width:100%; height:70vh; min-height:420px; background:var(--surface); border-radius:6px; overflow:hidden; }
.group { position:absolute; box-sizing:border-box; border:1px solid var(--line); cursor:zoom-in; }
.group > .name { position:absolute; left:4px; top:2px; right:4px; font-size:12px; font-weight:600; white-space:nowrap; overflow:hidden; text-overflow:ellipsis; }
.leaf { position:absolute; box-sizing:border-box; border:1px solid var(--surface); border-radius:2px; }
.leaf > span { position:absolute; left:4px; top:2px; right:4px; font-size:11px; line-height:1.3; color:#ffffff; overflow:hidden; white-space:nowrap; text-overflow:ellipsis; }
.leaf.unused > span { color:var(--ink); }
.leaf:hover { outline:2px solid var(--ink); z-index:1; }
#tip { position:fixed; pointer-events:none; background:var(--surface); color:var(--ink); border:1px solid var(--line); border-radius:6px; padding:8px 10px; font-size:12px; max-width:420px; display:none; box-shadow:0 2px 8px rgba(0,0,0,.15); z-index:2; }
#tip .v { font-weight:600; }
table { border-collapse:collapse; margin:16px 24px 0 0; background:var(--surface); display:inline-table; vertical-align:top; }
th, td { text-align:left; padding:4px 12px; border-bottom:1px solid var(--line); }
td + td, th + th { text-align:right; font-variant-numeric:tabular-nums; }
</style>
</head>
<body>
<h1>{{TITLE}}</h1>
<p class="sub">{{WHOLE}} in the disk cache. Area is bytes. Select a package to see its targets.</p>
<div class="legend" id="legend"></div>
<nav id="crumbs"></nav>
<div id="map"></div>
<div id="tip"></div>
<table><tr><th>Status</th><th>Size</th><th>Files</th></tr>{{STATUS_ROWS}}</table>
<table><tr><th>Largest targets</th><th>Size</th></tr>{{TARGET_ROWS}}</table>
<script>
const DATA = {{DATA}};
const map = document.getElementById('map'), tip = document.getElementById('tip'), crumbs = document.getElementById('crumbs');
const fmt = b => b >= 1e9 ? (b / 1e9).toFixed(2) + ' GB' : b >= 1e6 ? (b / 1e6).toFixed(1) + ' MB' : (b / 1e3).toFixed(0) + ' kB';
const dur = t => t >= 3600 ? (t / 3600).toFixed(1) + ' h' : t >= 60 ? (t / 60).toFixed(1) + ' min' : t.toFixed(1) + ' s';
const esc = s => String(s).replace(/[&<>"]/g, c => ({'&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;'}[c]));
document.getElementById('legend').innerHTML = Object.entries(DATA.labels)
  .map(([s, l]) => `<span><span class="key" style="background:var(--${s})"></span>${esc(l)}</span>`).join('');

// Squarified treemap (Bruls, Huizing and van Wijk, 2000): items {size}
// into the rectangle, each given x, y, w, h.
function squarify(items, x, y, w, h) {
  const total = items.reduce((a, i) => a + i.size, 0);
  if (!total) return;
  const scale = (w * h) / total;
  let rest = items.filter(i => i.size > 0).sort((a, b) => b.size - a.size);
  const worst = (row, side) => {
    const s = row.reduce((a, i) => a + i.size * scale, 0);
    const max = Math.max(...row.map(i => i.size * scale)), min = Math.min(...row.map(i => i.size * scale));
    return Math.max(side * side * max / (s * s), (s * s) / (side * side * min));
  };
  while (rest.length) {
    const side = Math.min(w, h);
    let row = [rest[0]], i = 1;
    while (i < rest.length && worst([...row, rest[i]], side) <= worst(row, side)) row.push(rest[i++]);
    rest = rest.slice(i);
    const area = row.reduce((a, r) => a + r.size * scale, 0);
    const thick = area / side;
    let at = 0;
    for (const r of row) {
      const len = (r.size * scale) / thick;
      if (w >= h) Object.assign(r, {x, y: y + at, w: thick, h: len});
      else Object.assign(r, {x: x + at, y, w: len, h: thick});
      at += len;
    }
    if (w >= h) { x += thick; w -= thick; } else { y += thick; h -= thick; }
  }
}

// The actions of a target in this build, from the execution log.
function timeLine(target) {
  const t = DATA.times[target];
  if (!t) return '';
  const [secs, actions, hits] = t;
  return `<div class="v">${dur(secs)} in ${actions.toLocaleString()} actions</div><div>${hits.toLocaleString()} from the cache</div>`;
}

function leafItems(target, leaves) {
  return leaves.map(([mnemonic, status, size, files, path]) => ({target, mnemonic, status, size, files, path}));
}

// The groups of a view: packages at the top, a package's targets below.
function view(pkg) {
  if (pkg === null) {
    return Object.entries(DATA.packages).map(([name, targets]) => {
      const leaves = Object.entries(targets).flatMap(([t, ls]) => leafItems(t, ls));
      return {name, pkg: name, leaves, size: leaves.reduce((a, l) => a + l.size, 0)};
    });
  }
  return Object.entries(DATA.packages[pkg]).map(([name, ls]) => {
    const leaves = leafItems(name, ls);
    return {name, pkg: null, leaves, size: leaves.reduce((a, l) => a + l.size, 0)};
  });
}

let current = null;
function draw() {
  map.innerHTML = '';
  crumbs.innerHTML = current === null ? 'All packages' : `<a id="up">All packages</a> / ${esc(current)}`;
  if (current !== null) document.getElementById('up').onclick = () => { current = null; draw(); };
  const W = map.clientWidth, H = map.clientHeight;
  const groups = view(current);
  squarify(groups, 0, 0, W, H);
  for (const g of groups) {
    if (g.w < 1 || g.h < 1) continue;
    const box = document.createElement('div');
    box.className = 'group';
    Object.assign(box.style, {left: g.x + 'px', top: g.y + 'px', width: g.w + 'px', height: g.h + 'px'});
    const head = g.h > 34 && g.w > 40 ? 18 : 0;
    if (head) box.innerHTML = `<div class="name">${esc(g.name)} · ${fmt(g.size)}</div>`;
    if (g.pkg !== null) box.onclick = () => { current = g.pkg; draw(); };
    else box.style.cursor = 'default';
    squarify(g.leaves, 2, head + 2, Math.max(g.w - 4, 0), Math.max(g.h - head - 4, 0));
    for (const l of g.leaves) {
      if (!(l.w >= 1 && l.h >= 1)) continue;
      const cell = document.createElement('div');
      cell.className = 'leaf ' + l.status;
      if (l.w > 70 && l.h > 30) cell.innerHTML = `<span>${esc(l.target.split(':').pop())} ${esc(l.mnemonic)}<br>${fmt(l.size)}</span>`;
      Object.assign(cell.style, {left: l.x + 'px', top: l.y + 'px', width: l.w + 'px', height: l.h + 'px', background: `var(--${l.status})`});
      cell.onmousemove = e => {
        tip.style.display = 'block';
        tip.innerHTML = `<div class="v">${esc(l.target)}</div><div>${esc(l.mnemonic || '—')} · ${esc(DATA.labels[l.status])}</div>`
          + `<div class="v">${fmt(l.size)} in ${l.files.toLocaleString()} files</div>` + (l.path ? `<div>Largest: ${esc(l.path)}</div>` : '') + timeLine(l.target);
        const x = Math.min(e.clientX + 14, innerWidth - tip.offsetWidth - 8), y = Math.min(e.clientY + 14, innerHeight - tip.offsetHeight - 8);
        Object.assign(tip.style, {left: x + 'px', top: y + 'px'});
      };
      cell.onmouseleave = () => { tip.style.display = 'none'; };
      box.appendChild(cell);
    }
    map.appendChild(box);
  }
}
addEventListener('resize', draw);
draw();
</script>
</body>
</html>
"""


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--cache", required=True, help="the disk cache directory")
    parser.add_argument("--log", required=True, help="the execution log, --execution_log_json_file")
    parser.add_argument("--since", required=True, help="a file touched before the build")
    parser.add_argument("--out", required=True, help="the HTML page to write")
    parser.add_argument("--title", default="Bazel disk cache", help="the page title")
    args = parser.parse_args()
    with open(args.log) as log:
        made, times = read_log(iter(lambda: log.read(1 << 20), ""))
    packages = tree(entries(args.cache, os.stat(args.since).st_mtime), made)
    with open(args.out, "w") as out:
        out.write(render(packages, times, args.title))
    for status, (size, files) in totals(packages).items():
        print(f"{status:8} {gb(size):>10} {files:>8} files")


if __name__ == "__main__":
    main()
