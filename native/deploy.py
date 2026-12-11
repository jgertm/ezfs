"""Sync the unpacked Linux native build to a Steam Deck over SSH."""

import argparse
from concurrent.futures import ThreadPoolExecutor
import json
import os
from pathlib import Path
import subprocess
import tempfile


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("host", help="SSH destination, for example deck@steamdeck")
    parser.add_argument("--port", type=int, default=22)
    parser.add_argument("--directory", default="Games/ezfs-native",
                        help="install directory on the Deck, relative to home or absolute")
    parser.add_argument("--jobs", type=int, default=4, help="parallel SSH connections")
    parser.add_argument("--dry-run", action="store_true")
    args = parser.parse_args()
    if args.jobs < 1 or not 1 <= args.port <= 65535:
        parser.error("jobs must be positive and port must be between 1 and 65535")
    if not args.host or args.host.startswith("-") or not args.directory:
        parser.error("an SSH host and install directory are required")

    sync(args.host, args.directory, port=args.port, jobs=args.jobs, dry_run=args.dry_run)


def sync(host, directory, *, port=22, jobs=4, dry_run=False):
    """Copy the changed files of the layout to `directory` on `host`."""
    # Keep the runfiles path: resolving this script's symlink lands in the checkout.
    repo = Path(__file__).absolute().parent.parent
    layout = json.loads((repo / "native/deck_layout.json").read_text())
    with tempfile.TemporaryDirectory() as temporary:
        root = Path(temporary)
        files = []
        for entry in layout["files"]:
            source = repo / entry["short"]
            relative = Path(entry["path"]).relative_to("ezfs-native")
            link = root / relative
            link.parent.mkdir(parents=True, exist_ok=True)
            link.symlink_to(source)
            leaves = source.rglob("*") if source.is_dir() else [source]
            for leaf in leaves:
                if leaf.is_file():
                    files.append((leaf.stat().st_size, relative / leaf.relative_to(source)))

        # Balance by bytes so the largest terrain archives use different connections.
        batches = [[] for _ in range(jobs)]
        sizes = [0] * jobs
        for size, name in sorted(files, reverse=True):
            index = min(range(jobs), key=sizes.__getitem__)
            batches[index].append(os.fsencode(name))
            sizes[index] += size

        def copy(names):
            cmd = ["rsync", "-rLc", "--mkpath", "--protect-args", "--perms",
                   "--chmod=Du=rwx,Dgo=rx,Fu=rwX,Fgo=rX", "--itemize-changes",
                   "--from0", "--files-from=-", "-e", f"ssh -p {port}"]
            if dry_run:
                cmd.append("--dry-run")
            subprocess.run([*cmd, "--", f"{root}/", f"{host}:{directory}/"],
                           input=b"\0".join(names) + b"\0", check=True)

        with ThreadPoolExecutor(max_workers=jobs) as pool:
            list(pool.map(copy, filter(None, batches)))


if __name__ == "__main__":
    main()
