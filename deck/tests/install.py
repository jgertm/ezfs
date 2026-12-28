"""The Deck's installer end to end (//deck:install_test).

A server here stands in for ezfs.fly and data.ezfs.fly, serving a small
download (//deck:test_download_v1, then _v2); the installer runs as a
user would run it, into a home of its own with a Steam of its own that
has a shortcut already. Checked: what it unpacked, that the program
starts, the shortcut, the artwork, the controller template and the menu
entry; that the launcher takes the newer build, fetching only the parts
that changed; that installing again changes nothing; that uninstalling
leaves the other shortcut and nothing of its own.
"""

import argparse
import http.server
import json
import os
import shlex
import shutil
import socket
import struct
import subprocess
import sys
import tempfile
import threading
import time
import zlib
from pathlib import Path


# Steam's binary VDF, read and written here independently of the installer.
def vdf_read(data):
    def cstr(i):
        j = data.index(b"\0", i)
        return data[i:j].decode(), j + 1

    def read_map(i):
        out = {}
        while True:
            kind = data[i]
            i += 1
            if kind == 8:
                return out, i
            key, i = cstr(i)
            if kind == 0:
                out[key], i = read_map(i)
            elif kind == 1:
                out[key], i = cstr(i)
            elif kind == 2:
                out[key] = struct.unpack_from("<i", data, i)[0]
                i += 4
            else:
                raise ValueError(f"kind {kind}")

    return read_map(0)[0]


def vdf_write(m):
    out = bytearray()
    for key, value in m.items():
        if isinstance(value, dict):
            out += b"\0" + key.encode() + b"\0" + vdf_write(value)
        elif isinstance(value, str):
            out += b"\1" + key.encode() + b"\0" + value.encode() + b"\0"
        else:
            out += b"\2" + key.encode() + b"\0" + struct.pack("<i", value)
    return bytes(out) + b"\x08"


SITE = "https://ezfs.fly"
COPY = "/tmp/ezfs-deck.py"
OTHER = {"appid": -123456, "appname": "Another Game", "exe": '"/home/deck/other/game"', "StartDir": '"/home/deck/other/"', "LastPlayTime": 1700000000, "tags": {"0": "favourite"}}


CURL = """#!/usr/bin/env python3
import sys, urllib.request
flags, url, o, path = sys.argv[1:]
assert (flags, o) == ("-fsSL", "-o")
request = urllib.request.Request(url, headers={"User-Agent": "curl/8"})
open(path, "wb").write(urllib.request.urlopen(request).read())
"""


class Served:
    """Which download the server serves, and what was asked of it."""

    root = None
    asked = []


class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        Served.asked.append(self.path)
        # Cloudflare's Browser Integrity Check refuses Python's own name.
        if self.headers.get("User-Agent", "").startswith("Python-urllib"):
            self.send_error(403)
            return
        parts = self.path.lstrip("/").split("/")
        if parts[0] == "deck":
            path = Served.root / "site" / "/".join(parts[1:])
        elif len(parts) >= 3 and parts[1] == "deck":
            path = Served.root / "objects" / "/".join(parts[1:])
        else:
            path = None
        if path is None or not path.is_file():
            self.send_error(404)
            return
        body = path.read_bytes()
        self.send_response(200)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *args):
        pass


def check(condition, what):
    if not condition:
        raise AssertionError(what)
    print("ok:", what)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--installer", required=True)
    parser.add_argument("--v1", required=True)
    parser.add_argument("--v2", required=True)
    parser.add_argument("--libs", nargs="+", required=True)
    args = parser.parse_args()
    runfiles = Path.cwd()
    v1, v2 = runfiles / args.v1, runfiles / args.v2

    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    origin = f"http://127.0.0.1:{server.server_address[1]}"

    work = Path(os.environ.get("TEST_TMPDIR", tempfile.mkdtemp()))
    home = work / "home"
    bin_ = work / "bin"
    bin_.mkdir(parents=True)
    # The launcher calls python3; no Steam runs here.
    (bin_ / "python3").symlink_to(sys.executable)
    (bin_ / "pgrep").write_text("#!/bin/sh\nexit 1\n")
    (bin_ / "pgrep").chmod(0o755)
    # SteamOS has curl; the machines that run this test do not. This one
    # takes the arguments of install.desktop, and no others.
    (bin_ / "curl").write_text(CURL)
    (bin_ / "curl").chmod(0o755)
    env = {
        "HOME": str(home),
        "PATH": f"{bin_}:/bin:/usr/bin:{os.environ.get('PATH', '')}",
        "LD_LIBRARY_PATH": ":".join(str((runfiles / lib).parent.resolve()) for lib in args.libs),
    }
    for key in ["NIX_LD", "NIX_LD_LIBRARY_PATH"]:
        if key in os.environ:
            env[key] = os.environ[key]

    # A Steam with a user, a shortcut and a controller setting of its own.
    steam = home / ".local" / "share" / "Steam"
    config = steam / "userdata" / "4242" / "config"
    config.mkdir(parents=True)
    original = vdf_write({"shortcuts": {"0": OTHER}})
    (config / "shortcuts.vdf").write_bytes(original)
    configset = steam / "steamapps" / "common" / "Steam Controller Configs" / "4242" / "config" / "configset_controller_neptune.vdf"
    configset.parent.mkdir(parents=True)
    configset.write_text('"controller_config"\n{\n\t"620"\n\t{\n\t\t"template"\t\t"GAME_controller_gyro_neptune.vdf"\n\t}\n}\n')

    root = home / "Games" / "ezfs"
    installer = runfiles / args.installer

    def run(*command, ok=True):
        done = subprocess.run(command, env=env, capture_output=True, text=True, timeout=300)
        print(done.stdout[-3000:], done.stderr[-3000:], sep="\n")
        if ok:
            check(done.returncode == 0, f"{' '.join(map(str, command[:3]))} … succeeds")
        return done

    # 1. Install, with the command of the file that the page gives. The
    # server here stands in for the site. A copy of the installer goes to
    # a directory of the test's own.
    Served.root = v1
    m1 = json.loads((v1 / "site" / "manifest.json").read_text())
    entry = (v1 / "site" / "install.desktop").read_text()
    line = next(l.removeprefix("Exec=") for l in entry.splitlines() if l.startswith("Exec="))
    check("Terminal=true" in entry and SITE in line and COPY in line, "the page's file runs in a terminal")
    line = line.replace(SITE, origin).replace(COPY, str(work / "ezfs-deck.py"))
    line = line.replace(" install;", f" install --site {origin} --data {origin} --steam-restart no;")
    run(*shlex.split(line), ok=False)
    current = root / "current"
    check(current.is_symlink() and os.readlink(current) == f"versions/{m1['version']}", "current is the version installed")
    names = [name for part in m1["parts"] for name in part["files"]]
    check(all((current / name).is_file() for name in names), f"all {len(names)} files unpacked")
    check(sum(part["unpacked"] for part in m1["parts"]) == m1["unpacked"], "each part says how large it is unpacked")
    check({"ezfs-native", "native.json", "steam/capsule.png", "steam/hero.png"} <= set(names), "the program, its credits and the artwork among them")
    check((current / "data" / "data.txt").read_text() == "one\n", "the first build's file")
    check((root / "ezfs-deck.py").read_bytes() == installer.read_bytes(), "the installer is kept beside the install")
    check(not (root / "downloads").exists(), "no downloads left")

    help_ = run(current / "ezfs-native", "--help")
    check("Usage" in help_.stdout, "the unpacked program starts")

    top = vdf_read((config / "shortcuts.vdf").read_bytes())
    shortcuts = list(top["shortcuts"].values())
    check(len(shortcuts) == 2, "the shortcut added beside the one there")
    check(shortcuts[0] == OTHER, "the other shortcut kept as it was")
    mine = shortcuts[1]
    exe = f'"{root}/ezfs"'
    check(mine["exe"] == exe and mine["appname"] == "ezfs", "the shortcut starts the launcher")
    appid = mine["appid"] & 0xFFFFFFFF
    check(appid == zlib.crc32((exe + "ezfs").encode()) | 0x80000000, "its id is Steam's for that program and name")
    check(Path(mine["icon"]).is_file(), "its icon is there")
    for name in [f"{appid}p.png", f"{appid}.png", f"{appid}_hero.png", f"{appid}_logo.png"]:
        art = config / "grid" / name
        check(art.read_bytes()[:8] == b"\x89PNG\r\n\x1a\n", f"artwork {name}")
    check((config / "shortcuts.vdf.ezfs-backup").exists(), "shortcuts.vdf backed up before it was written")
    text = configset.read_text()
    check('"ezfs"' in text and "controller_neptune_gamepad+mouse.vdf" in text and '"620"' in text, "the controller template added, the other kept")
    desktop = home / ".local" / "share" / "applications" / "ezfs.desktop"
    check(f'Exec="{root}/ezfs"' in desktop.read_text(), "the menu entry")

    # 2. The launcher, nothing newer: the program, straight away.
    Served.asked.clear()
    started = run(root / "ezfs", "--help")
    check("Usage" in started.stdout and Served.asked == ["/deck/manifest.json"], "the launcher asks once and starts the program")

    # 3. A newer build: the launcher takes it, fetching only what changed.
    Served.root = v2
    m2 = json.loads((v2 / "site" / "manifest.json").read_text())
    check(m2["version"] != m1["version"], "the second build is another version")
    inode = (current / "ezfs-native").stat().st_ino
    # Steam's copy of the artwork as an older build left it.
    stale = config / "grid" / f"{appid}p.png"
    stale.write_bytes(b"an older capsule")
    Served.asked.clear()
    run(root / "ezfs", "--help")
    check(os.readlink(current) == f"versions/{m2['version']}", "the launcher took the newer build")
    check((current / "data" / "data.txt").read_text() == "two\n", "the changed file is the new one")
    check((current / "ezfs-native").stat().st_ino == inode, "an unchanged part is linked, not fetched")
    changed = {p["name"] for p in m2["parts"] if p["sha256"] not in {q["sha256"] for q in m1["parts"]}}
    fetched = {a.rsplit("/", 1)[1].rsplit(".", 1)[0] for a in Served.asked if "/deck/" in a[1:] and not a.startswith("/deck/")}
    check(fetched == changed and fetched, f"only the parts that changed were fetched: {sorted(fetched)}")
    check(not (root / "versions" / m1["version"]).exists(), "the version before is gone")
    check(stale.read_bytes() == (current / "steam" / "capsule.png").read_bytes(), "the update refreshed Steam's artwork")

    # 3b. Swaps, with a program that runs from the version before: it waits
    # for a flight that nobody tells it. Another that answers for it.
    Served.root = v1
    short = Path(tempfile.mkdtemp(prefix="ezfs"))
    (short / "home").symlink_to(home)
    link = short / "home"
    answers, asked = ["ready after 1.0 s\n", "swapped in 0.50 s\n"], []
    listener = socket.socket(socket.AF_UNIX)
    listener.bind(str(link / ".local" / "share" / "ezfs" / "swap.sock"))
    listener.listen()

    def answer():
        while True:
            connection, _ = listener.accept()
            asked.append(connection.makefile().readline().strip())
            connection.sendall("".join(answers).encode())
            connection.close()

    threading.Thread(target=answer, daemon=True).start()

    def swap(*more, ok=True):
        began = len(asked)
        env["HOME"] = str(link)
        done = run(sys.executable, installer, "swap", "--dir", root, "--site", origin, "--data", origin, *more, ok=ok)
        env["HOME"] = str(home)
        return done, asked[began:]

    done, was = swap("--beside")
    check("does not run" in done.stdout and not was, "nothing flies: nothing is asked")
    check(os.readlink(current) == f"versions/{m2['version']}", "a build beside does not become the one installed")
    flies = subprocess.Popen([root / "versions" / m2["version"] / "ezfs-native", "--take-over"], env=env, stdin=subprocess.PIPE)
    done, was = swap("--beside")
    check(was == [str(root / "versions" / m1["version"] / "ezfs-native")], f"the program that flies is asked for the build beside: {was}")
    check("swapped in 0.50 s" in done.stdout, "and its answer is said")
    listening = (link / ".local" / "share" / "ezfs") / "swap.sock"
    os.rename(listening, (link / ".local" / "share" / "ezfs") / "elsewhere")
    done, was = swap("--beside", ok=False)
    check("has no swap" in done.stdout + done.stderr and not was, "a program that cannot be asked flies on, and that is said")
    os.rename((link / ".local" / "share" / "ezfs") / "elsewhere", listening)
    answers[-1] = "failed: it did not draw\n"
    done, _ = swap("--beside", ok=False)
    check(done.returncode != 0, "a swap that failed is an error")
    answers[-1] = "swapped in 0.50 s\n"
    began = time.monotonic()
    shutil.rmtree(root / "versions" / m1["version"])
    done, was = swap("--rate", "2")
    size = sum(p["size"] for p in m1["parts"] if p["sha256"] not in {q["sha256"] for q in m2["parts"]})
    check(time.monotonic() - began >= size / 2e6 and was, f"{size} bytes at no more than 2 MB/s")
    check(os.readlink(current) == f"versions/{m1['version']}", "a published build is installed as well")
    # Two builds on, the version that flies keeps its files.
    Served.root = v2
    (root / "versions" / "another").mkdir()
    (current / ".manifest.json").write_text(json.dumps(m1 | {"version": "another"}))
    os.replace(root / "versions" / m1["version"], root / "versions" / "older")
    current.unlink()
    current.symlink_to("versions/older")
    done, was = swap()
    check(not was and "runs already" in done.stdout, "a build that flies already is not asked for")
    check(os.readlink(current) == f"versions/{m2['version']}" and flies.poll() is None, "it is the one installed")
    check(not (root / "versions" / "another").exists(), "a version that nothing runs is gone")
    flies.stdin.close()
    check(flies.wait(20) == 0, "a program with no flight to take over ends")
    listener.close()
    shutil.rmtree(short)

    # 4. Installed again: nothing fetched, nothing doubled.
    Served.asked.clear()
    run(sys.executable, root / "ezfs-deck.py", "install", "--site", origin, "--steam-restart", "no")
    shortcuts = list(vdf_read((config / "shortcuts.vdf").read_bytes())["shortcuts"].values())
    check(len(shortcuts) == 2, "installed again: still one shortcut of its own")
    check(configset.read_text().count('"ezfs"') == 1, "installed again: one controller template")
    check(all(a.startswith("/deck/") for a in Served.asked), "installed again: no part fetched")

    # 5. A chunk that is not what the manifest says is refused.
    bad = work / "bad"
    subprocess.run(["cp", "-r", str(v1), str(bad)], check=True)
    for path in (bad / "objects").rglob("*"):
        if path.is_file():
            path.chmod(0o644)
            path.write_bytes(b"not it" + path.read_bytes()[6:])
            break
    Served.root = bad
    refused = run(sys.executable, root / "ezfs-deck.py", "install", "--dir", str(work / "elsewhere"), "--site", origin, "--data", origin, "--steam-restart", "no", ok=False)
    check(refused.returncode != 0 and "is not correct" in refused.stdout + refused.stderr, "a wrong chunk is refused")
    check(not (work / "elsewhere" / "current").exists(), "and nothing is installed from it")

    # 6. A directory with others' files is not installed into, and what
    # is no install is not uninstalled.
    Served.root = v2
    games = root.parent
    (games / "another game").mkdir()
    refused = run(sys.executable, installer, "install", "--dir", str(games), "--site", origin, "--data", origin, "--steam-restart", "no", ok=False)
    check(refused.returncode != 0 and not (games / "install.json").exists(), "a directory with other things in it is refused")
    refused = run(sys.executable, installer, "uninstall", "--dir", str(games), "--yes", "--steam-restart", "no", ok=False)
    check(refused.returncode != 0 and (games / "another game").is_dir() and root.is_dir(), "the directory that holds the install is not uninstalled")

    # 7. Uninstall, with a file of somebody's in the install.
    (root / "mine.txt").write_text("mine")
    run(sys.executable, root / "ezfs-deck.py", "uninstall", "--yes", "--steam-restart", "no")
    check([p.name for p in root.iterdir()] == ["mine.txt"], "the install is gone, and nothing else")
    shortcuts = list(vdf_read((config / "shortcuts.vdf").read_bytes())["shortcuts"].values())
    check(shortcuts == [OTHER], "only the other shortcut is left")
    check((config / "shortcuts.vdf").read_bytes() == original, "shortcuts.vdf is byte for byte as it was")
    check(not any((config / "grid").iterdir()), "the artwork is gone")
    check('"ezfs"' not in configset.read_text() and '"620"' in configset.read_text(), "the controller template is gone, the other kept")
    check(not desktop.exists(), "the menu entry is gone")

    # 8. Again, alone in its directory: that goes too.
    (root / "mine.txt").unlink()
    run(sys.executable, installer, "install", "--site", origin, "--data", origin, "--steam-restart", "no")
    run(sys.executable, installer, "uninstall", "--yes", "--steam-restart", "no")
    check(not root.exists(), "nothing is left of an install alone")
    server.shutdown()


if __name__ == "__main__":
    main()
