"""Keeps the timer and its shaders, to time a change against them (README.md, "Before and after in one build")."""

import argparse
import os
import shutil
from pathlib import Path


def keep(program, files, to):
    """Copies the program and the files, which have their paths in the site, to a directory that has nothing else."""
    shutil.rmtree(to, ignore_errors=True)
    for file, name in [(program, "time_cells"), *((file, file) for file in files)]:
        out = to / name
        out.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(file, out)
    (to / "time_cells").chmod(0o755)


def main():
    parser = argparse.ArgumentParser(description="Keeps the timer and its shaders in a directory of comparisons/")
    parser.add_argument("--to", required=True, choices=["kept", "kept_mac"], help="the directory: that of the Deck or of the Mac")
    parser.add_argument("--program", type=Path, required=True, help="the timer")
    parser.add_argument("files", nargs="+", help="the shaders, and what the build prepared of them")
    args = parser.parse_args()
    checkout = os.environ.get("BUILD_WORKSPACE_DIRECTORY")
    if not checkout:
        parser.error("run me with `bazelisk run //comparisons:keep`")
    keep(args.program, args.files, Path(checkout) / "comparisons" / args.to)
    print(f"Kept in comparisons/{args.to}. Time a change against it with --//comparisons:turns=16")


if __name__ == "__main__":
    main()
