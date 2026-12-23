"""Copies what a directory has different from another one: of the timer of main, what a change times itself against (README.md, "The frame rates of the region")."""

import argparse
import os
import shutil
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path


def files(root):
    """The paths of all files below a directory. Bazel's runfiles are links."""
    return {Path(at, name).relative_to(root) for at, _, names in os.walk(root, followlinks=True) for name in names}


def equal(a, b, chunk=1 << 22):
    """If two files have the same bytes. `filecmp` reads 8 kB at a time."""
    if a.stat().st_size != b.stat().st_size:
        return False
    with a.open("rb", buffering=0) as x, b.open("rb", buffering=0) as y:
        while part := x.read(chunk):
            if part != y.read(chunk):
                return False
    return True


def differing(main, now):
    """The files that only one of them has, and those that are not the same: of main, and of both."""
    a, b = files(main), files(now)
    shared = sorted(a & b)
    with ProcessPoolExecutor() as pool:
        same = list(pool.map(equal, (main / file for file in shared), (now / file for file in shared), chunksize=256))
    changed = {file for file, one in zip(shared, same) if not one}
    return changed | a - b, changed | a ^ b


def main():
    parser = argparse.ArgumentParser(description="Copies the files of main's timer that differ from the change's, with its program")
    parser.add_argument("--main", type=Path, required=True, help="the timer's site of main")
    parser.add_argument("--now", type=Path, required=True, help="the same of the change")
    parser.add_argument("--program", type=Path, required=True, help="the timer in the site, which is always copied, to the top")
    parser.add_argument("--out", type=Path, required=True, help="the directory to make: none if nothing differs")
    args = parser.parse_args()
    of_main, of_both = differing(args.main, args.now)
    print(f"{len(of_both)} files of the timer differ from main", flush=True)
    if not of_both:
        return
    for file, name in [(args.program, args.program.name), *((file, file) for file in sorted(of_main - {args.program}))]:
        to = args.out / name
        to.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy(args.main / file, to)


if __name__ == "__main__":
    main()
