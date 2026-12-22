#!/usr/bin/python3
"""Runs a command on the Deck while nobody uses it.

Waits until the Deck is idle, then starts the command. If the Deck
becomes busy, kills the command at once, waits, and starts it again from
the beginning. Exits with the status of the command.

`worker.py` writes the state to a file: `idle`, or `busy: ` and the
reason. No file means busy. The rule `run_on_deck` (defs.bzl) puts this
program in front of the command of each action.

With `--persistent_worker` as the last argument of the command, this is a
persistent worker of Bazel's JSON protocol
(https://bazel.build/remote/creating): BuildBuddy starts it once and then
sends it the arguments of one action after another. The command is a
server here: it reads the arguments of an action as a line of JSON, a
list, and answers with a line, the exit status. What it writes to stderr
is the output of the action. It is killed when the Deck becomes busy, when
the inputs change, and when no action came for a while: it holds memory of
the GPU. The next action starts it again.
"""

import argparse
import json
import os
import select
import signal
import subprocess
import sys
import tempfile
import time

LOOK = 0.1  # s between looks at the state
KEEP = 60  # s that a server lives without an action
PERSISTENT = "--persistent_worker"  # as BuildBuddy adds it


def state(path):
    try:
        with open(path) as f:
            return f.read().strip() or "busy: no state"
    except OSError:
        return "busy: no state"


def wait_until_idle(path):
    said = None
    while (now := state(path)) != "idle":
        if now != said:
            print(f"when_idle: waits, {now}", file=sys.stderr, flush=True)
            said = now
        time.sleep(LOOK)


def kill(process):
    """Kills the command and every process of its group."""
    try:
        os.killpg(process.pid, signal.SIGKILL)
    except ProcessLookupError:
        pass
    return process.wait()


def exit_status(process):
    """As a shell gives it: 128 and the signal."""
    return process.returncode if process.returncode >= 0 else 128 - process.returncode


def run(path, command):
    while True:
        wait_until_idle(path)
        process = subprocess.Popen(command, start_new_session=True)
        try:
            while process.poll() is None and (now := state(path)) == "idle":
                time.sleep(LOOK)
        except BaseException:
            kill(process)
            raise
        if process.returncode is not None:
            return exit_status(process)
        kill(process)
        print(f"when_idle: stopped the command, {now}", file=sys.stderr, flush=True)


class Lines:
    """The lines of a pipe, with a limit to the wait for each."""

    def __init__(self, fd):
        self.fd, self.rest, self.ended = fd, b"", False

    def next(self, seconds):
        """A line, or None: not within `seconds`, or the pipe has ended."""
        end = time.monotonic() + seconds
        # Only the new bytes are searched: a request is megabytes long.
        searched = 0
        while (at := self.rest.find(b"\n", searched)) < 0:
            searched = len(self.rest)
            left = end - time.monotonic()
            if self.ended or left < 0 or not select.select([self.fd], [], [], left)[0]:
                return None
            data = os.read(self.fd, 1 << 20)
            self.ended = not data
            self.rest += data
        line, self.rest = self.rest[:at], self.rest[at + 1 :]
        return line


def inputs_of(request):
    """What a server may have read: each input but the arguments' own file."""
    return {i["path"]: i.get("digest") for i in request.get("inputs", []) if not i["path"].endswith(".params")}


def remove(paths):
    """Removes inputs that the next action does not have: the directory
    stays from action to action (`preserve-workspace`)."""
    for path in paths:
        try:
            os.remove(path)
        except FileNotFoundError:
            pass


class Server:
    """The command as a server, which is there or not."""

    def __init__(self, path, command):
        self.path, self.command = path, command
        self.process, self.inputs, self.used = None, {}, 0.0

    def stop(self):
        if self.process:
            kill(self.process)
            self.process.stdin.close()
            self.process.stdout.close()
            self.said.close()
        self.process = None

    def tend(self):
        """Between actions: stops a server that nobody needs."""
        if self.process and (state(self.path) != "idle" or time.monotonic() - self.used > KEEP):
            self.stop()

    def start(self):
        self.said = tempfile.TemporaryFile()
        self.process = subprocess.Popen(self.command, start_new_session=True, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=self.said)
        self.answers = Lines(self.process.stdout.fileno())

    def said_since(self, at):
        self.said.seek(at)
        return self.said.read().decode(errors="replace")

    def act(self, request):
        """Does an action: its exit status and its output."""
        inputs = inputs_of(request)
        if inputs != self.inputs:
            self.stop()
            remove(self.inputs.keys() - inputs.keys())
        self.inputs = inputs
        while True:
            if state(self.path) != "idle":
                self.stop()
                wait_until_idle(self.path)
            if not self.process:
                self.start()
            at = os.fstat(self.said.fileno()).st_size
            try:
                self.process.stdin.write(json.dumps(request.get("arguments", [])).encode() + b"\n")
                self.process.stdin.flush()
            except BrokenPipeError:
                pass  # it has ended, as the answers say
            while (answer := self.answers.next(LOOK)) is None and not self.answers.ended and state(self.path) == "idle":
                pass
            self.used = time.monotonic()
            if answer is not None:
                return int(answer), self.said_since(at)
            if self.answers.ended:
                self.process.wait()
                status, output = exit_status(self.process), self.said_since(at)
                self.stop()
                # It gave no answer, so no status of it is a success.
                return status or 1, f"{output}when_idle: the server ended with status {status}\n"
            self.stop()


def serve(path, command, requests=0, answers=1):
    server, lines = Server(path, command), Lines(requests)
    try:
        while not lines.ended:
            line = lines.next(LOOK)
            if line is None:
                server.tend()
                continue
            status, output = server.act(json.loads(line))
            os.write(answers, json.dumps({"exitCode": status, "output": output}).encode() + b"\n")
    finally:
        server.stop()


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--state", default="/home/worker/state/state", help="the file that worker.py writes")
    parser.add_argument("command", nargs="+", help="the command, after --")
    args = parser.parse_args()
    # An action that is cancelled stops its command too.
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(143))
    if args.command[-1] == PERSISTENT:
        serve(args.state, args.command[:-1])
    else:
        sys.exit(run(args.state, args.command))


if __name__ == "__main__":
    main()
