"""Stamp the page with the build it belongs to.

    stamp --page page.html --out index.html --build-out build.txt FILE...

The build id is a digest of the files given, the site as the browser
loads it: the wasm and its JavaScript, and every file of data whose
content the code depends on, the indexes of the terrain, the roads and
the bridges among them (their tiles are reached through the indexes,
which hold each tile's digest, and so are covered by them). Each file
counts by its path and its content, in order of path.

It is written to `build.txt`, which the server reads to say what build
it serves (server/src/main.rs), and into the page in place of every
`{{BUILD}}`: the page's `<meta name="flightsim-build">`, and the
addresses it loads its code from. README, "One build at a time".
"""

import argparse
import hashlib
import os
import sys


def parse_args(argv):
    parser = argparse.ArgumentParser(prog="stamp", description=__doc__.split("\n")[0])
    parser.add_argument("--page", required=True, help="the page, with {{BUILD}} where the id goes")
    parser.add_argument("--out", required=True, help="the stamped page")
    parser.add_argument("--build-out", required=True, help="where to write the id")
    parser.add_argument("files", nargs="+", help="the files the build is made of, by their served paths")
    return parser.parse_args(argv)


def served(path):
    """A file's path as the server serves it: without Bazel's output directory."""
    if path.startswith("bazel-out/"):
        return path.split("/", 3)[3]
    return path


def every_file(paths):
    """The files given, and every file under a directory given."""
    for path in paths:
        if os.path.isdir(path):
            for directory, _, names in os.walk(path):
                yield from (os.path.join(directory, name) for name in names)
        else:
            yield path


def build_id(files):
    """The digest of the files, each by its served path and content, 16 hex digits."""
    digest = hashlib.sha256()
    for path in sorted(set(every_file(files)), key=served):
        content = hashlib.sha256()
        with open(path, "rb") as f:
            for block in iter(lambda: f.read(1 << 20), b""):
                content.update(block)
        digest.update(served(path).encode() + b"\0" + content.digest())
    return digest.hexdigest()[:16]


def main(argv):
    args = parse_args(argv)
    build = build_id(args.files)
    with open(args.page) as f:
        page = f.read()
    if "{{BUILD}}" not in page:
        print("{}: no {{{{BUILD}}}} to stamp".format(args.page), file=sys.stderr)
        return 1
    with open(args.out, "w") as f:
        f.write(page.replace("{{BUILD}}", build))
    with open(args.build_out, "w") as f:
        f.write(build + "\n")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
