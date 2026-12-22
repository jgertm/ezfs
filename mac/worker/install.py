#!/usr/bin/python3
"""Puts the remote execution worker on this Mac, or removes it. It starts when the user logs in."""

import argparse
import os
import shutil
import subprocess
import sys
from pathlib import Path

# One path on each Mac, without the name of a user: defs.bzl has it too.
ROOT = Path("/Users/Shared/ezfs-worker")
LABEL = "ezfs.mac-worker"
AGENT = Path.home() / "Library/LaunchAgents" / f"{LABEL}.plist"
PROGRAMS = ("executor", "worker.py", "when_idle.py")
SETTINGS = ("executor.yaml", "sandbox.sb")


def stop():
    """Stops the worker, if it runs, and waits for its end."""
    subprocess.run(["/bin/launchctl", "bootout", "--wait", f"gui/{os.getuid()}/{LABEL}"], check=False, stderr=subprocess.DEVNULL)


def put(source, to, mode):
    """Copies a file in one step."""
    new = to.with_name(to.name + ".new")
    shutil.copyfile(source, new)
    new.chmod(mode)
    os.replace(new, to)


def install(here, key):
    ROOT.mkdir(mode=0o700, exist_ok=True)
    if ROOT.is_symlink() or ROOT.stat().st_uid != os.getuid():
        sys.exit(f"{ROOT} belongs to a different user")
    ROOT.chmod(0o700)
    (ROOT / "bin").mkdir(exist_ok=True)
    AGENT.parent.mkdir(exist_ok=True)
    if key is not None:
        with open(os.open(ROOT / "key.env", os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600), "w") as f:
            f.write(f"BUILDBUDDY_EXECUTOR_KEY={key}\n")
    if not (ROOT / "key.env").exists():
        sys.exit("no executor key on this Mac: give --key-file")
    stop()
    for name in PROGRAMS:
        put(here / name, ROOT / "bin" / name, 0o755)
    for name in SETTINGS:
        put(here / name, ROOT / name, 0o644)
    put(here / f"{LABEL}.plist", AGENT, 0o644)
    subprocess.run(["/bin/launchctl", "bootstrap", f"gui/{os.getuid()}", AGENT], check=True)
    print(f"The worker runs. Its log is {ROOT / 'worker.log'}")


def remove():
    stop()
    AGENT.unlink(missing_ok=True)
    if ROOT.exists():
        shutil.rmtree(ROOT)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--key-file", type=argparse.FileType(), help="a file with the executor key, or - for standard input; the key on this Mac stays if not given")
    parser.add_argument("--remove", action="store_true", help="remove the worker, its cache and its key")
    args = parser.parse_args()
    if sys.platform != "darwin":
        parser.error("run me on the Mac")
    if args.remove:
        return remove()
    key = args.key_file.read().strip() if args.key_file else None
    if key == "":
        parser.error("the key is empty")
    install(Path(__file__).resolve().parent, key)


if __name__ == "__main__":
    main()
