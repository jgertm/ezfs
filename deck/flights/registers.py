"""The registers of the program's pixel shaders on the Deck, and their check (README.md, "Check the shader registers").

A flight with `--shader-stats` has Mesa's RADV write each compiled shader's statistics to its stderr.log, and the
program writes the name and defines of each of its draws before and after RADV compiles the draw's pipeline
(`render::gpu`, `reported`). This module reads the pixel shader between those two lines.
"""

import argparse
import json
import re
import sys
from pathlib import Path

HERE = Path(__file__).absolute().parent
RECORDED = HERE / "registers.json"
LABEL = re.compile(r"^ezfs pipeline( made)?: (.*?) \| ?(.*)$")
STAGE = re.compile(r"^(\w[\w ]* Shader)\b.*:\s*$")


class Mixed(ValueError):
    """The log has the statistics of two pipelines in one another: it does not say which shader is whose."""


def read(log):
    """{"<draw> | <defines>": {"vgprs", "pre_sched", "groups"}}: each labelled draw's pixel shader, from RADV's
    statistics in the text of a stderr.log. A pipeline outside the labels, as of the text, is not read."""
    table = {}
    label = stage = found = None
    lines = iter(log.splitlines())
    for line in lines:
        if line.startswith("ezfs pipeline"):
            m = LABEL.match(line)
            if not m:
                raise Mixed(f"not a pipeline's line: {line}")
            name = f"{m[2]} | {m[3]}"
            if m[1]:
                if name != label:
                    raise Mixed(f"{name} is made, but {label or 'nothing'} was started")
                if found:
                    table[label] = found
                label = None
            elif label:
                raise Mixed(f"{name} starts before {label} is made")
            else:
                label = name
            stage = found = None
        elif m := STAGE.match(line):
            stage = m[1]
        elif line.startswith("*** SHADER STATS ***"):
            stats = {}
            for line in lines:
                if line.startswith("****"):
                    break
                key, _, value = line.partition(": ")
                if key in stats or key.startswith("ezfs pipeline"):
                    raise Mixed(f"{line!r} in the statistics of {label}")
                stats[key] = value
            if label and stage == "Pixel Shader":
                if found:
                    raise Mixed(f"{label} has two pixel shaders")
                found = {"vgprs": int(stats["VGPRs"]), "pre_sched": int(stats["Pre-Sched VGPRs"]), "groups": int(stats["Subgroups per SIMD"])}
    if label:
        raise Mixed(f"{label} is not made at the end of the log")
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
    try:
        table = read(log)
    except Mixed as mixed:
        print(f"deck registers: the log is not readable: {mixed}", file=sys.stderr)
        return False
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
