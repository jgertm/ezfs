#!/usr/bin/env python3
"""Write libs.lock.json: the Debian packages headless Chrome links against.

With --full, full_libs.lock.json instead: those that Chrome for Testing's
full, windowed `chrome` links against, which the Steam Deck's bundle
carries (deck/). It names a few more than chrome-headless-shell does:

    python3 third_party/chrome/resolve.py --full > third_party/chrome/full_libs.lock.json

Chrome for Testing is a prebuilt binary that needs about twenty shared
libraries from the system. This resolves them, with their dependencies,
against one Debian snapshot and records the URL and SHA-256 of each
package, so the build downloads exactly these and nothing from the machine.

Run it by hand when the Chrome version or the snapshot changes:

    python3 third_party/chrome/resolve.py > third_party/chrome/libs.lock.json

glibc is left out on purpose: a program cannot bring its own C library
without also bringing its own dynamic loader, and Chrome starts its child
processes from /proc/self/exe, which rules a private loader out. The
machine's glibc has to be at least as new as the snapshot's.
"""

import argparse
import json
import lzma
import re
import sys
import urllib.request

# What chrome-headless-shell lists as DT_NEEDED, by Debian package, plus
# fonts for the page's text.
ROOTS = [
    "fonts-liberation",
    "libasound2",
    "libatk-bridge2.0-0",
    "libatk1.0-0",
    "libatspi2.0-0",
    "libdbus-1-3",
    "libexpat1",
    "libgbm1",
    "libgcc-s1",
    "libglib2.0-0",
    "libnspr4",
    "libnss3",
    "libudev1",
    "libx11-6",
    "libxcb1",
    "libxcomposite1",
    "libxdamage1",
    "libxext6",
    "libxfixes3",
    "libxkbcommon0",
    "libxrandr2",
]

# What the full `chrome` lists as DT_NEEDED besides: GTK it opens only
# if it finds it, and needs none.
FULL_ROOTS = ROOTS + [
    "libcairo2",
    "libcups2",
    "libpango-1.0-0",
]

# Provided by the machine (see above), virtual packages, and packages
# that hold no libraries.
SKIP = {"default-dbus-session-bus", "usrmerge", "perl", "perl-base", "procps", "init-system-helpers", "sysvinit-utils", "lsb-base", "dconf-service", "dconf-gsettings-backend", "libc6", "gcc-12-base", "debconf", "dpkg", "ucf", "fontconfig-config"}


def packages(text):
    """Parse a Debian Packages index into {name: fields}."""
    found = {}
    for stanza in text.split("\n\n"):
        fields = {}
        for line in stanza.splitlines():
            if line[:1] in (" ", "\t") or ":" not in line:
                continue
            key, value = line.split(":", 1)
            fields[key] = value.strip()
        if "Package" in fields:
            found[fields["Package"]] = fields
    return found


def depends(fields):
    """Names a package depends on, taking the first of each alternative."""
    names = []
    for field in ("Pre-Depends", "Depends"):
        for clause in filter(None, fields.get(field, "").split(",")):
            first = clause.split("|")[0]
            names.append(re.sub(r"[\s(:].*", "", first.strip()))
    return names


def closure(index, roots):
    seen, todo = {}, list(roots)
    while todo:
        name = todo.pop()
        if name in seen or name in SKIP:
            continue
        if name not in index:
            sys.exit(f"{name}: not in the package index")
        seen[name] = index[name]
        todo.extend(depends(index[name]))
    return seen


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--snapshot", default="20251101T000000Z",
                        help="snapshot.debian.org timestamp")
    parser.add_argument("--suite", default="bookworm")
    parser.add_argument("--full", action="store_true",
                        help="the full chrome's libraries, not chrome-headless-shell's")
    args = parser.parse_args()

    base = f"https://snapshot.debian.org/archive/debian/{args.snapshot}"
    url = f"{base}/dists/{args.suite}/main/binary-amd64/Packages.xz"
    with urllib.request.urlopen(url) as response:
        index = packages(lzma.decompress(response.read()).decode())

    roots = FULL_ROOTS if args.full else ROOTS
    chosen = closure(index, roots)
    json.dump(
        {
            "snapshot": args.snapshot,
            "suite": args.suite,
            "packages": [
                {
                    "name": name,
                    "version": fields["Version"],
                    "url": f"{base}/{fields['Filename']}",
                    "sha256": fields["SHA256"],
                }
                for name, fields in sorted(chosen.items())
            ],
        },
        sys.stdout,
        indent=2,
    )
    print()


if __name__ == "__main__":
    main()
