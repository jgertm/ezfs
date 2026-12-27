"""Has the flight on a Steam Deck go on in a newer build (native/swap/README.md).

The Deck takes the build that is published. With --download, it gets this
checkout's (//deck:swap_checkout), which flies until the program ends: Steam
starts the installed one as before. The player presses nothing.
"""

import argparse
import json
import shlex
import subprocess
import sys
import tempfile
from pathlib import Path

INSTALLER = Path(__file__).absolute().parent / "install" / "ezfs-deck.py"
# On the Deck, from the home directory: a build on its way.
STAGE = ".cache/ezfs-swap"


def remote(host, command, **more):
    return subprocess.run(["ssh", "-o", "BatchMode=yes", host, command], **more)


def stage(download, have, to):
    """The site and the chunks of the parts that a Deck with `have` lacks, as
    links in `to`, by the addresses that the installer asks for."""
    m = json.loads((download / "site" / "manifest.json").read_text())
    (to / "deck").parent.mkdir(parents=True, exist_ok=True)
    (to / "deck").symlink_to((download / "site").resolve())
    for part in m["parts"]:
        if part["sha256"] not in have:
            for chunk in part["chunks"]:
                link = to / chunk["key"]
                link.parent.mkdir(parents=True, exist_ok=True)
                # The bucket's address starts with the build's own name.
                link.symlink_to((download / "objects" / chunk["key"].split("/", 1)[1]).resolve())


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("host", help="SSH destination, for example deck@steamdeck.local")
    parser.add_argument("--directory", default="Games/ezfs", help="the install on the Deck, from the home directory")
    parser.add_argument("--rate", type=float, default=8.0, help="the most to send or download, MB/s (default 8)")
    parser.add_argument("--download", type=Path, help="fly this build of //deck:download, not the published one")
    args = parser.parse_args()
    if args.host.startswith("-") or args.rate <= 0:
        parser.error("an SSH host and a rate above 0 are required")

    # Behind the flight: the least of the processor and of the disk.
    swap = ["nice", "-n", "19", "ionice", "-c", "3", "python3", "-", "swap", "--rate", str(args.rate)]
    where = f'--dir "$HOME"/{shlex.quote(args.directory)}'
    if args.download is None:
        command = f"{shlex.join(swap)} {where}"
    else:
        installed = remote(args.host, f"cat {shlex.quote(args.directory)}/current/.manifest.json", capture_output=True, text=True, check=True)
        have = {part["sha256"] for part in json.loads(installed.stdout)["parts"]}
        with tempfile.TemporaryDirectory() as temporary:
            stage(args.download, have, Path(temporary))
            subprocess.run(["rsync", "-rL", "--delete", "--mkpath", "--chmod=Du=rwx,Fu=rw", f"--bwlimit={int(args.rate * 1000)}", "--info=progress2",
                            "--rsync-path=nice -n 19 ionice -c 3 rsync", f"{temporary}/", f"{args.host}:{STAGE}/"], check=True)
        origin = f'"file://$HOME/{STAGE}"'
        command = f"{shlex.join(swap)} --beside --site {origin} --data {origin} {where}; done=$?; rm -r ~/{STAGE}; exit $done"
    with open(INSTALLER, "rb") as installer:
        sys.exit(remote(args.host, command, stdin=installer).returncode)


if __name__ == "__main__":
    main()
