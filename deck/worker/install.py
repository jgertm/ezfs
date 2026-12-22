"""Puts the remote execution worker on a Steam Deck, or removes it, over SSH."""

import argparse
import subprocess
from pathlib import Path

ROOT = ".local/share/deck-worker"
UNIT = "deck-worker.service"
PROGRAMS = ("worker.py", "when_idle.py")


def ssh(host, script, **kwargs):
    return subprocess.run(["ssh", host, f"set -eu; {script}"], check=True, **kwargs)


def install(host, key, executor):
    # Keep the runfiles path: resolving a symlink lands in the checkout.
    here = Path(__file__).absolute().parent
    ssh(host, f"mkdir -p {ROOT}/bin .config/systemd/user; chmod 700 {ROOT}")
    if key is not None:
        ssh(host, f"umask 077; cat > {ROOT}/key.env", input=f"BUILDBUDDY_EXECUTOR_KEY={key}\n".encode())
    ssh(host, f"test -s {ROOT}/key.env || {{ echo 'no executor key on the Deck: give --key-file' >&2; exit 1; }}")
    copy = ["rsync", "-Lc", "--chmod=F755"]
    subprocess.run([*copy, executor, *(here / p for p in PROGRAMS), f"{host}:{ROOT}/bin/"], check=True)
    subprocess.run(["rsync", "-Lc", "--chmod=F644", here / "executor.yaml", f"{host}:{ROOT}/"], check=True)
    subprocess.run(["rsync", "-Lc", "--chmod=F644", here / UNIT, f"{host}:.config/systemd/user/"], check=True)
    ssh(host, f"systemctl --user daemon-reload; systemctl --user enable --quiet {UNIT}; systemctl --user restart {UNIT}")


def remove(host):
    ssh(host, f"systemctl --user disable --now --quiet {UNIT} || true; rm -f .config/systemd/user/{UNIT}; systemctl --user daemon-reload; rm -rf {ROOT}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("host", help="SSH destination, for example deck@steamdeck.local")
    parser.add_argument("--key-file", type=argparse.FileType(), help="a file with the executor key, or - for standard input; the key on the Deck stays if not given")
    parser.add_argument("--remove", action="store_true", help="remove the worker, its cache and its key")
    parser.add_argument("--executor", required=True, help=argparse.SUPPRESS)
    args = parser.parse_args()
    if args.host.startswith("-"):
        parser.error("an SSH host is required")
    if args.remove:
        return remove(args.host)
    key = args.key_file.read().strip() if args.key_file else None
    if key == "":
        parser.error("the key file is empty")
    install(args.host, key, args.executor)


if __name__ == "__main__":
    main()
