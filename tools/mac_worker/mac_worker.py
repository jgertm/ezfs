#!/usr/bin/env python3
"""The Mac worker (README, "The Mac worker"): NativeLink's worker on the
user's Mac, for the keeper's `mac` pool on the build machine.

Runs on the Mac, from a clone of this repository, with the Mac's own
python3 (3.9) and nothing else installed:

    mac_worker.py run      what the LaunchAgent runs: keeps the worker up
    mac_worker.py off      the worker stops, and stays stopped
    mac_worker.py on       it starts again
    mac_worker.py status   whether it is on, connected, and what it last said

`run` fetches NativeLink (third_party/nativelink/nativelink.json, checked
against its checksum), opens one SSH connection to the build machine that
forwards two ports of the Mac's loopback interface to the keeper's store
and scheduler there (`ssh -L`; the Mac listens on nothing else and
nothing is opened to it), and starts NativeLink's worker against them
(worker.json5). When either ends, both are started again after a pause;
while switched off, neither runs. It changes no setting of the Mac's: the
actions it runs keep the Mac awake while they run, themselves
(browser/src/lib.rs, `Awake`).
"""

import argparse
import hashlib
import json
import os
import shutil
import signal
import subprocess
import tarfile
import tempfile
import time
import urllib.request
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parent.parent
PINS = REPO / "third_party" / "nativelink" / "nativelink.json"
TARGET = "aarch64-apple-darwin"
HOME = Path.home()
CACHE = HOME / "Library" / "Caches" / "ezfs" / "mac-worker"
LOG = HOME / "Library" / "Logs" / "ezfs" / "mac-worker.log"
OFF = HOME / ".config" / "ezfs" / "mac-worker-off"
STATE = CACHE / "state.json"
# The keeper's ports (tools/keeper/src/main.rs: --mac-cas-port,
# --mac-worker-port), the same on both ends of the tunnel.
CAS_PORT = 47812
WORKER_PORT = 47813
# The keeper's --mac-max-action-minutes.
MAX_ACTION_MINUTES = 180
# Where the keeper runs, for ssh (`user@host`): `--server`, or the one
# line of this file on the Mac. Not in the repository: it names the
# user's machine.
SERVER_FILE = HOME / ".config" / "ezfs" / "mac-worker-server"
# Between a failed start and the next.
PAUSE = 5.0


def log(line):
    stamp = time.strftime("%Y-%m-%d %H:%M:%S")
    print(f"[{stamp}] {line}", flush=True)


def fetch_nativelink():
    pins = json.loads(PINS.read_text())
    pin = pins[TARGET]
    binary = CACHE / f"nativelink-{pins['version']}-{pin['sha256'][:16]}"
    if binary.exists():
        return binary
    CACHE.mkdir(parents=True, exist_ok=True)
    log(f"fetching NativeLink {pins['version']} from {pin['url']}")
    with tempfile.TemporaryDirectory(dir=CACHE) as scratch:
        archive = Path(scratch) / "nativelink.tar.gz"
        with urllib.request.urlopen(pin["url"], timeout=120) as answer, open(archive, "wb") as out:
            shutil.copyfileobj(answer, out)
        digest = hashlib.sha256(archive.read_bytes()).hexdigest()
        if digest != pin["sha256"]:
            raise SystemExit(f"NativeLink from {pin['url']} is {digest}, not {pin['sha256']} as pinned")
        with tarfile.open(archive) as tar:
            member = tar.getmember("nativelink")
            tar.extract(member, scratch)
        os.chmod(Path(scratch) / "nativelink", 0o755)
        os.replace(Path(scratch) / "nativelink", binary)
    return binary


def worker_config(args):
    work = CACHE / "nativelink"
    work.mkdir(parents=True, exist_ok=True)
    # NativeLink makes each action's directory under this anew; one left
    # by a worker that was killed is in the way.
    shutil.rmtree(work / "work", ignore_errors=True)
    text = (HERE / "worker.json5").read_text()
    for key, value in {
        "@DIR@": str(work),
        "@CAS_PORT@": str(args.cas_port),
        "@WORKER_PORT@": str(args.worker_port),
        "@MAX_ACTION_TIMEOUT@": str(MAX_ACTION_MINUTES * 60),
    }.items():
        text = text.replace(key, value)
    path = CACHE / "worker.json5"
    path.write_text(text)
    return path


def tunnel(args):
    """One SSH connection that forwards the two ports, and nothing else.
    It ends, and is started again, when the build machine stops answering:
    the Mac asleep and woken, or off the network."""
    return subprocess.Popen(
        [
            "/usr/bin/ssh",
            "-N",
            "-o", "BatchMode=yes",
            # A connection of its own, whose end is the tunnel's: with the
            # user's ControlMaster, ssh would hand the forwards to a shared
            # connection and return at once (2026-11-30).
            "-o", "ControlMaster=no",
            "-o", "ControlPath=none",
            "-o", "ExitOnForwardFailure=yes",
            "-o", "ServerAliveInterval=5",
            "-o", "ServerAliveCountMax=3",
            "-o", "ConnectTimeout=10",
            "-L", f"127.0.0.1:{args.cas_port}:127.0.0.1:{args.cas_port}",
            "-L", f"127.0.0.1:{args.worker_port}:127.0.0.1:{args.worker_port}",
            args.server,
        ],
        stdin=subprocess.DEVNULL,
    )


def save_state(**fields):
    CACHE.mkdir(parents=True, exist_ok=True)
    fields["at"] = time.time()
    STATE.write_text(json.dumps(fields))


def stop(processes):
    for process in processes:
        if process and process.poll() is None:
            process.terminate()
    for process in processes:
        if process:
            try:
                process.wait(timeout=10)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait()


def run(args):
    if args.pull:
        # The worker follows the repository's main: its pins and its
        # NativeLink configuration are the repository's.
        pulled = subprocess.run(["git", "-C", str(REPO), "pull", "--ff-only", "-q"], capture_output=True, text=True)
        log("pulled" if pulled.returncode == 0 else f"could not pull, running what is here: {pulled.stderr.strip()}")
    binary = fetch_nativelink()
    running = {"go": True}

    def ended(signum, _frame):
        running["go"] = False

    signal.signal(signal.SIGTERM, ended)
    signal.signal(signal.SIGINT, ended)
    said_off = False
    while running["go"]:
        if OFF.exists():
            if not said_off:
                log(f"switched off ({OFF} exists): `mac_worker.py on` starts it again")
                save_state(state="off")
                said_off = True
            time.sleep(2)
            continue
        said_off = False
        config = worker_config(args)
        ssh = tunnel(args)
        # The forwards are up once SSH has connected; NativeLink retries
        # by itself if it is early.
        time.sleep(2)
        if ssh.poll() is not None:
            log(f"ssh to {args.server} ended at once ({ssh.returncode}); again in {PAUSE:.0f} s")
            save_state(state="no ssh", code=ssh.returncode)
            time.sleep(PAUSE)
            continue
        worker = subprocess.Popen([str(binary), str(config)], stdin=subprocess.DEVNULL)
        log(f"connected to {args.server}: ssh pid {ssh.pid}, NativeLink's worker pid {worker.pid}")
        save_state(state="up", ssh=ssh.pid, worker=worker.pid)
        while running["go"] and ssh.poll() is None and worker.poll() is None and not OFF.exists():
            time.sleep(1)
        why = (
            "told to stop" if not running["go"]
            else "switched off" if OFF.exists()
            else f"ssh ended ({ssh.returncode})" if ssh.poll() is not None
            else f"NativeLink's worker ended ({worker.returncode})"
        )
        stop([worker, ssh])
        log(f"{why}: the worker and its connection are stopped")
        save_state(state="down", why=why)
        if running["go"] and not OFF.exists():
            time.sleep(PAUSE)
    log("stopped")


def switch(on):
    if on:
        OFF.unlink(missing_ok=True)
        print("the Mac worker is on: it connects within a few seconds (if its LaunchAgent is loaded)")
    else:
        OFF.parent.mkdir(parents=True, exist_ok=True)
        OFF.touch()
        print(f"the Mac worker is off ({OFF}); `mac_worker.py on` turns it on again")


def status():
    print("switched", "off" if OFF.exists() else "on")
    if STATE.exists():
        state = json.loads(STATE.read_text())
        age = time.time() - state.pop("at", time.time())
        print(f"last: {state} ({age:.0f} s ago)")
    if LOG.exists():
        print(f"log: {LOG}")
        print("".join(LOG.read_text().splitlines(keepends=True)[-5:]), end="")


def main():
    parser = argparse.ArgumentParser(description="The Mac worker: NativeLink's worker for the keeper's mac pool.")
    commands = parser.add_subparsers(dest="command", required=True)
    run_parser = commands.add_parser("run", help="keep the worker up (what the LaunchAgent runs)")
    run_parser.add_argument("--server", help=f"where the keeper runs, for ssh, as user@host (default: the line in {SERVER_FILE})")
    run_parser.add_argument("--cas-port", type=int, default=CAS_PORT, help="the keeper's --mac-cas-port")
    run_parser.add_argument("--worker-port", type=int, default=WORKER_PORT, help="the keeper's --mac-worker-port")
    run_parser.add_argument(
        "--pull", action=argparse.BooleanOptionalAction, default=True, help="git pull this clone first (default: yes)"
    )
    commands.add_parser("on", help="switch the worker on")
    commands.add_parser("off", help="switch the worker off; it stays off until switched on")
    commands.add_parser("status", help="whether it is on and what it last did")
    args = parser.parse_args()
    if args.command == "run":
        if not args.server:
            try:
                args.server = SERVER_FILE.read_text().strip()
            except FileNotFoundError:
                args.server = ""
        if not args.server:
            parser.error(f"no server: pass --server user@host, or write it in {SERVER_FILE}")
        run(args)
    elif args.command in ("on", "off"):
        switch(args.command == "on")
    else:
        status()


if __name__ == "__main__":
    main()
