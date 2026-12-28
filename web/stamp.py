"""Stamp the page with the build it belongs to.

    stamp --page page.html --out index.html --build-out build.txt \
        --code PATH [--sized FILE...] [--start PATH...] -- FILE...

The build id is a digest of the files given, the site as the browser
loads it: the wasm and its JavaScript, and every file of data whose
content the code depends on, the indexes of the terrain, the roads and
the bridges among them (their tiles are reached through the indexes,
which hold each tile's digest, and so are covered by them). Each file
counts by its path and its content, in order of path.

It is written to `build.txt`, which the server reads to say what build
it serves (server/src/main.rs), and into the page in place of every
`{{BUILD}}`: the page's `<meta name="ezfs-build">`, and the
addresses it loads its code from. README, "One build at a time".

In place of `{{CODE}}` goes the served path of the code the page
loads, without its endings (`--code app/app/app` for `app/app/app.js`
and `app/app/app_bg.wasm`).

In place of `{{START}}` goes what the loading bar counts
(app/progress/src/lib.rs): a JSON object of each served path given with
`--start`, the files a start asks for by name, and its size in bytes as
stored and about as sent (`wire`),
found among the files given and those given with `--sized` (files a
start fetches that are not part of the build's id). A path that is not
among them fails the stamp.

In place of `{{WORDS}}`, where the page has it, goes a JSON object of each
language's code and the page's texts in it (`--words`, lang/defs.bzl).

In place of `{{LABELS}}`, where the page has it, goes a JSON object of
each of those paths and the file's label: the first 16 hex digits of
its SHA-256, which the data's objects are named by
(deploy/src/release.rs, `object_key`).
"""

import argparse
import hashlib
import json
import zlib
import os
import sys


def parse_args(argv):
    parser = argparse.ArgumentParser(prog="stamp", description=__doc__.split("\n")[0])
    parser.add_argument("--page", required=True, help="the page, with {{BUILD}} where the id goes")
    parser.add_argument("--out", required=True, help="the stamped page")
    parser.add_argument("--build-out", required=True, help="where to write the id")
    parser.add_argument("--code", required=True, help="served path of the code the page loads, without .js and _bg.wasm")
    parser.add_argument("--sized", nargs="*", default=[], help="more files whose sizes may be asked for")
    parser.add_argument("--start", nargs="*", default=[], help="served paths of the files a start asks for by name")
    parser.add_argument("--words", nargs="*", default=[], help="the page's texts in each language, as lang/de.json")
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


# What Cloudflare compresses on the way, by extension: the types on its
# list (developers.cloudflare.com/speed/optimization/content/compression/)
# that the site has. Everything else is compressed inside already and
# goes as it is stored (site::content_type).
COMPRESSED = (".html", ".js", ".json", ".wasm", ".svg", ".webmanifest", ".txt", ".wgsl")


def wire(name, path):
    """About how many bytes a file is on the wire: deflated at zlib's
    level 6 if Cloudflare compresses its type, which comes within a tenth
    of its zstd and Brotli (deploy/README.md, "Compression and caching");
    as stored otherwise. What the loading bar weighs a file by."""
    if not name.endswith(COMPRESSED):
        return os.path.getsize(path)
    with open(path, "rb") as f:
        return len(zlib.compress(f.read(), 6))


def label(path):
    """A file's label: the first 16 hex digits of its SHA-256."""
    with open(path, "rb") as f:
        return hashlib.sha256(f.read()).hexdigest()[:16]


def main(argv):
    args = parse_args(argv)
    build = build_id(args.files)
    with open(args.page) as f:
        page = f.read()
    if "{{BUILD}}" not in page:
        print("{}: no {{{{BUILD}}}} to stamp".format(args.page), file=sys.stderr)
        return 1
    files = {served(path): path for path in every_file(args.files + args.sized)}
    sizes = {name: os.path.getsize(path) for name, path in files.items()}
    if "{{CODE}}" not in page:
        print("{}: no {{{{CODE}}}} to stamp".format(args.page), file=sys.stderr)
        return 1
    missing = [path for path in args.start if path not in sizes]
    if missing:
        print("stamp: the start's files are not among those given: {}".format(", ".join(missing)), file=sys.stderr)
        return 1
    start = json.dumps({path: [sizes[path], wire(path, files[path])] for path in sorted(args.start)}, separators=(",", ":"))
    labels = json.dumps({path: label(files[path]) for path in sorted(args.start)}, separators=(",", ":"))
    words = "{%s}" % ",".join('"{}":{}'.format(os.path.splitext(os.path.basename(path))[0], open(path).read().strip()) for path in sorted(args.words))
    with open(args.out, "w") as f:
        f.write(page.replace("{{WORDS}}", words).replace("{{BUILD}}", build).replace("{{CODE}}", args.code).replace("{{START}}", start).replace("{{LABELS}}", labels))
    with open(args.build_out, "w") as f:
        f.write(build + "\n")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
