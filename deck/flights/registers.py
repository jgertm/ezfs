"""The registers of the program's pixel shaders on the Deck, and their check (README.md, "Check the shader registers").

A flight with `--shader-stats` has Mesa's RADV write each compiled shader's statistics to its stderr.log, and the
program writes the name and defines of each of its draws before RADV compiles the draw's pipeline
(`render::gpu`, "ezfs pipeline:"). This module reads the first pixel shader after each of those lines.
"""

import argparse
import json
import re
import sys
from pathlib import Path

HERE = Path(__file__).absolute().parent
RECORDED = HERE / "registers.json"
LABEL = re.compile(r"^ezfs pipeline: (.*?) \| ?(.*)$")
STAGE = re.compile(r"^(\w[\w ]* Shader)\b.*:\s*$")


def read(log):
    """{"<draw> | <defines>": {"vgprs", "pre_sched", "groups"}}: each labelled draw's pixel shader, from RADV's
    statistics in the text of a stderr.log."""
    table = {}
    label = stage = None
    lines = log.splitlines()
    i = 0
    while i < len(lines):
        line = lines[i]
        m = LABEL.match(line)
        if m:
            label = f"{m[1]} | {m[2]}"
        m = STAGE.match(line)
        if m:
            stage = m[1]
        if line.startswith("*** SHADER STATS ***"):
            stats = {}
            i += 1
            while i < len(lines) and not lines[i].startswith("****"):
                key, _, value = lines[i].partition(": ")
                stats[key] = value
                i += 1
            if label and stage == "Pixel Shader":
                table[label] = {"vgprs": int(stats["VGPRs"]), "pre_sched": int(stats["Pre-Sched VGPRs"]), "groups": int(stats["Subgroups per SIMD"])}
                label = None
        i += 1
    return table


HEADROOM = 4
"""The registers a pixel shader keeps free before scheduling, under the limit of its group count. A small change to
a shader then does not fail the check. Chosen."""


def limit(groups):
    """The most VGPRs a pixel shader can hold and still run `groups` groups per SIMD: the driver gives each wave of 32
    its registers in blocks of 8, and a SIMD holds 1024 for each lane (README.md, "Read the shader registers")."""
    return 1024 // groups // 8 * 8


def headroom(shader):
    """The registers free before scheduling under the limit of the shader's group count."""
    return limit(shader["groups"]) - shader["pre_sched"]


def regressions(table, recorded):
    """Each recorded draw whose shader now runs fewer groups, holds more registers after scheduling, or has less
    than `HEADROOM` registers free before scheduling; or less than it had, where it had less. And each one not
    compiled."""
    out = []
    for label, was in sorted(recorded.items()):
        now = table.get(label)
        if now is None:
            out.append(f"{label}: not compiled in this flight")
            continue
        free = min(HEADROOM, headroom(was))
        if now["groups"] < was["groups"] or now["vgprs"] > was["vgprs"] or headroom(now) < free:
            out.append(
                f"{label}: {now['pre_sched']} registers before scheduling ({headroom(now)} free, {free} kept), "
                f"{now['vgprs']} after, {now['groups']} groups; recorded {was['pre_sched']}, {was['vgprs']}, {was['groups']}"
            )
    return out


def lines(table):
    return [f"{v['vgprs']:4} {v['pre_sched']:4} {headroom(v):4} {v['groups']:3}  {label}" for label, v in sorted(table.items())]


def check(log, record=False, recorded=RECORDED):
    """Prints the table and either records it or checks it against the recorded values. True if nothing regressed."""
    table = read(log)
    if not table:
        print("deck registers: no labelled pixel shader in the log", file=sys.stderr)
        return False
    print("vgprs  pre free groups  draw | defines", file=sys.stderr)
    print("\n".join(lines(table)), file=sys.stderr)
    if record:
        recorded.write_text(json.dumps(dict(sorted(table.items())), indent=1) + "\n")
        print(f"deck registers: recorded {len(table)} shaders in {recorded}", file=sys.stderr)
        return True
    failed = regressions(table, json.loads(recorded.read_text()))
    for line in failed:
        print(f"deck registers: over the recorded limits: {line}", file=sys.stderr)
    return not failed


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("log", help="a stderr.log of a flight with --shader-stats")
    parser.add_argument("--record", action="store_true", help=f"write the table to {RECORDED.name} in place of the check")
    args = parser.parse_args()
    sys.exit(0 if check(Path(args.log).read_text(errors="replace"), args.record) else 1)


if __name__ == "__main__":
    main()
