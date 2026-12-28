#!/usr/bin/env python3
"""ezfs on a Steam Deck: installs it, keeps it up to date, uninstalls it.

README, "The Deck download". Python's standard library alone, as SteamOS
has it; no root, nothing outside the home directory.

    ezfs-deck.py install [--dir ~/Games/ezfs]     download, unpack, add to Steam
    ezfs-deck.py update [--at-start]              take a newer build, if there is one
    ezfs-deck.py uninstall                        remove it all, the Steam shortcut too
    ezfs-deck.py swap                             update, and the flight goes on in the newer build

The site's `deck/manifest.json` (deck/src/parts.rs has its format) names
the build: its parts, tars cut into chunks, each fetched from the data
origin by its digest and checked against it. An install is a directory:

    <dir>/ezfs                  what Steam starts: an update, then the program
    <dir>/ezfs-deck.py          this script
    <dir>/install.json          where it came from
    <dir>/icon.png              the shortcut's icon
    <dir>/current -> versions/<version>
    <dir>/versions/<version>/   the program, its data, steam/ artwork, .manifest.json
    <dir>/downloads/            chunks not yet unpacked

An update fetches only the parts the installed version lacks; the others'
files are hard links to the installed ones. The other versions go, but for
one that a program still runs from.

`swap` is for a Deck in flight (native/swap/README.md): it downloads and
unpacks at no more than --rate, and then asks the program that flies, on a
socket in its data directory, to hand its flight to the newer build.

Steam reads its non-Steam games (`userdata/<user>/config/shortcuts.vdf`)
when it starts and writes them back from memory, so the shortcut is
written while Steam is not running: a running Steam is shut down first
and started again (`--steam-restart`, asked by default).
"""

import argparse
import hashlib
import json
import os
import shutil
import socket
import struct
import subprocess
import sys
import tarfile
import time
import urllib.request
import zlib
from pathlib import Path

NAME = "ezfs"
SITE = "https://ezfs.fly"
MANIFEST = "deck/manifest.json"
FORMAT = 1
HOME = Path.home()
DIR = HOME / "Games" / NAME
APPLICATIONS = HOME / ".local" / "share" / "applications"
LOG = HOME / ".local" / "share" / NAME / "deck.log"
# Where the program that flies can be asked to swap (native/swap/src/lib.rs).
SOCKET = HOME / ".local" / "share" / NAME / "swap.sock"
# The longest that a swap may take, s, and how much faster than the network
# the disk is used.
SWAPS = 900.0
DISK = 5
# Steam's controller template for the shortcut: Steam's own "Gamepad
# with Mouse Trackpad", the Deck's controls as an Xbox pad, as the
# simulator reads them (native/src/pads.rs).
TEMPLATE = "controller_neptune_gamepad+mouse.vdf"
# How long a start waits to hear of a newer build.
AT_START_TIMEOUT = 3.0
TIMEOUT = 30.0
# The artwork, from the bundle's steam/ (brand/BUILD.bazel), by the
# name Steam's library looks for beside the shortcut's id.
ARTWORK = {"capsule.png": "{}p.png", "wide.png": "{}.png", "hero.png": "{}_hero.png", "logo.png": "{}_logo.png"}


# What an install is made of (above), but for `install.json` and
# `current`, by which it is known for one of this script's.
MADE = [NAME, "ezfs-deck.py", "icon.png", "versions", "downloads", "ezfs-deck.py.new", f"{NAME}.new", "current.new"]


class Failed(Exception):
    pass


def log(message):
    """Said on the terminal and kept in the log."""
    print(message, flush=True)
    try:
        LOG.parent.mkdir(parents=True, exist_ok=True)
        with LOG.open("a") as f:
            f.write(time.strftime("%Y-%m-%d %H:%M:%S ") + message + "\n")
    except OSError:
        pass


class Ui:
    """Messages and questions: on the terminal, or with zenity (`--gui`),
    which Game Mode shows over the game too."""

    def __init__(self, gui, yes=False):
        self.gui = gui and shutil.which("zenity") is not None and bool(os.environ.get("DISPLAY") or os.environ.get("WAYLAND_DISPLAY"))
        self.yes = yes
        self.bar = None

    def zenity(self, *args):
        return subprocess.run(["zenity", "--title", NAME, *args], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL).returncode

    def info(self, text):
        log(text)
        if self.gui:
            self.zenity("--info", "--width", "420", "--text", text)

    def error(self, text):
        log(text)
        if self.gui:
            self.zenity("--error", "--width", "420", "--text", text)

    def ask(self, text):
        if self.yes:
            return True
        if self.gui:
            return self.zenity("--question", "--width", "420", "--text", text) == 0
        if not sys.stdin.isatty():
            return False
        return input(text + " [y/N] ").strip().lower() in ("y", "yes")

    def progress(self, fraction, text):
        """How far a download is: a line now and then, or zenity's bar."""
        if self.gui:
            if self.bar is None:
                self.bar = subprocess.Popen(["zenity", "--progress", "--title", NAME, "--auto-close", "--width", "420", "--text", text], stdin=subprocess.PIPE, text=True)
            try:
                self.bar.stdin.write(f"{int(fraction * 100)}\n# {text}\n")
                self.bar.stdin.flush()
            except (BrokenPipeError, OSError):
                raise Failed("You stopped the download.")
            if self.bar.poll() is not None and fraction < 1:
                raise Failed("You stopped the download.")
        else:
            print(f"\r{text} {fraction * 100:5.1f}%", end="", flush=True)

    def done(self):
        if self.bar is not None:
            try:
                self.bar.stdin.write("100\n")
                self.bar.stdin.close()
            except (BrokenPipeError, OSError):
                pass
            self.bar.wait()
            self.bar = None
        elif not self.gui:
            print(flush=True)


def fetch(url, timeout=TIMEOUT):
    request = urllib.request.Request(url, headers={"User-Agent": f"{NAME}-deck/{FORMAT}"})
    with urllib.request.urlopen(request, timeout=timeout) as response:
        return response.read()


class Pace:
    """No more than `rate` bytes a second, or as fast as it goes."""

    def __init__(self, rate=None):
        self.rate = rate
        self.due = 0.0

    def wait(self, size):
        if self.rate:
            now = time.monotonic()
            self.due = max(self.due, now) + size / self.rate
            time.sleep(self.due - now)


class Paced:
    """A file read at a pace."""

    def __init__(self, file, pace):
        self.file, self.pace = file, pace

    def read(self, size=-1):
        block = self.file.read(size)
        self.pace.wait(len(block))
        return block

    def seek(self, *at):
        return self.file.seek(*at)

    def tell(self):
        return self.file.tell()


def sha256_file(path, disk=Pace()):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for block in iter(lambda: Paced(f, disk).read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()


def manifest(site, timeout=TIMEOUT):
    m = json.loads(fetch(f"{site}/{MANIFEST}", timeout))
    if m.get("format") != FORMAT:
        raise Failed(f"This installer is too old for the download. Get the installer from {site}/deck again.")
    return m


def installed(root):
    try:
        return json.loads((root / "current" / ".manifest.json").read_text())
    except (OSError, ValueError):
        return None


# Steam's binary VDF (shortcuts.vdf): a map is 0x00 name, its entries,
# 0x08; a string 0x01 name value; an int32 0x02 name value; also float32
# 0x03 and uint64 0x07. Names and strings end with a zero byte.


def vdf_read(data):
    def cstr(i):
        j = data.index(b"\0", i)
        return data[i:j].decode("utf-8", "surrogateescape"), j + 1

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
                out[key] = ("int32", struct.unpack_from("<i", data, i)[0])
                i += 4
            elif kind == 3:
                out[key] = ("float32", struct.unpack_from("<f", data, i)[0])
                i += 4
            elif kind == 7:
                out[key] = ("uint64", struct.unpack_from("<Q", data, i)[0])
                i += 8
            else:
                raise Failed(f"The installer cannot read shortcuts.vdf: unknown entry {kind} at byte {i - 1}")

    top, i = read_map(0)
    if data[i:]:
        raise Failed("The installer cannot read shortcuts.vdf: there is data after its end")
    return top


def vdf_write(top):
    out = bytearray()

    def write_map(m):
        for key, value in m.items():
            name = key.encode("utf-8", "surrogateescape") + b"\0"
            if isinstance(value, dict):
                out.extend(b"\x00" + name)
                write_map(value)
            elif isinstance(value, str):
                out.extend(b"\x01" + name + value.encode("utf-8", "surrogateescape") + b"\0")
            else:
                kind, number = value
                code, fmt = {"int32": (2, "<i"), "float32": (3, "<f"), "uint64": (7, "<Q")}[kind]
                out.extend(bytes([code]) + name + struct.pack(fmt, number))
        out.append(8)

    # The file is the root map's entries and its end.
    write_map(top)
    return bytes(out)


def appid(exe, name):
    """The shortcut's id as Steam made it from the program and the name
    (Steam ROM Manager's and BoilR's reading): the library's artwork is
    looked up by it. Stored in the shortcut, so that Steam keeps it."""
    return (zlib.crc32((exe + name).encode()) & 0xFFFFFFFF) | 0x80000000


def steam_roots():
    roots = []
    for candidate in [HOME / ".local" / "share" / "Steam", HOME / ".steam" / "steam"]:
        if (candidate / "userdata").is_dir():
            real = candidate.resolve()
            if real not in roots:
                roots.append(real)
    return roots


def steam_users(root):
    return sorted(p for p in (root / "userdata").iterdir() if p.is_dir() and p.name.isdigit() and p.name != "0")


def steam_running():
    if shutil.which("pgrep") is None:
        return False
    return subprocess.run(["pgrep", "-x", "steam"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL).returncode == 0


def steam_closed(ui, policy):
    """Whether Steam is not running to write its shortcuts, shutting it
    down if `policy` says so or the user agrees; and whether to start it
    again after."""
    if not steam_running():
        return True, False
    restart = policy == "yes" or (policy == "ask" and ui.ask(f"Steam must restart to show {NAME} in the library. Restart Steam now?"))
    if not restart:
        return False, False
    log("Steam stops")
    subprocess.Popen(["steam", "-shutdown"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True)
    for _ in range(120):
        if not steam_running():
            return True, True
        time.sleep(0.5)
    raise Failed("Steam did not stop in one minute. Close Steam. Then try again.")


def start_steam():
    log("Steam starts again")
    subprocess.Popen(["steam"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, stdin=subprocess.DEVNULL, start_new_session=True)


def write_shortcuts(path, edit):
    """Applies `edit` to shortcuts.vdf, kept first as shortcuts.vdf.<name>-backup."""
    if path.exists():
        data = path.read_bytes()
        top = vdf_read(data)
        backup = path.with_name(f"shortcuts.vdf.{NAME}-backup")
        backup.write_bytes(data)
    else:
        top = {"shortcuts": {}}
    shortcuts = top.setdefault("shortcuts", {})
    kept = edit(list(shortcuts.values()))
    top["shortcuts"] = {str(n): s for n, s in enumerate(kept)}
    path.parent.mkdir(parents=True, exist_ok=True)
    temporary = path.with_name(path.name + f".{NAME}-new")
    temporary.write_bytes(vdf_write(top))
    os.replace(temporary, path)


def ours(shortcut, exe):
    return isinstance(shortcut, dict) and shortcut.get("exe") == exe


def shortcut_entry(root, exe, id_):
    signed = id_ - (1 << 32) if id_ >= 1 << 31 else id_
    return {
        "appid": ("int32", signed),
        "appname": NAME,
        "exe": exe,
        "StartDir": f'"{root}/"',
        "icon": str(root / "icon.png"),
        "ShortcutPath": "",
        "LaunchOptions": "",
        "IsHidden": ("int32", 0),
        "AllowDesktopConfig": ("int32", 1),
        "AllowOverlay": ("int32", 1),
        "OpenVR": ("int32", 0),
        "Devkit": ("int32", 0),
        "DevkitGameID": "",
        "DevkitOverrideAppID": ("int32", 0),
        "LastPlayTime": ("int32", 0),
        "FlatpakAppID": "",
        "sortas": "",
        "tags": {},
    }


def configset_path(root, user):
    return root / "steamapps" / "common" / "Steam Controller Configs" / user.name / "config" / "configset_controller_neptune.vdf"


CONFIG_ENTRY = f'\t"{NAME}"\n\t{{\n\t\t"template"\t\t"{TEMPLATE}"\n\t}}\n'


def configset_add(path):
    """The shortcut's controller template, by its name as Steam keys a
    non-Steam game, unless the user has set one."""
    text = path.read_text() if path.exists() else '"controller_config"\n{\n}\n'
    if f'\n\t"{NAME}"\n' in text:
        return
    end = text.rstrip().rfind("}")
    if end < 0:
        return
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text[:end] + CONFIG_ENTRY + text[end:])


def configset_remove(path):
    if path.exists():
        text = path.read_text()
        if CONFIG_ENTRY in text:
            path.write_text(text.replace(CONFIG_ENTRY, ""))


def add_to_steam(root, ui, policy):
    exe = f'"{root / NAME}"'
    id_ = appid(exe, NAME)
    roots = steam_roots()
    if not roots:
        log("Steam is not on this computer. The installer did not add a shortcut.")
        return "none"
    closed, restart = steam_closed(ui, policy)
    for steam in roots:
        for user in steam_users(steam):
            config = user / "config"
            # The artwork: files Steam reads when it draws the library.
            grid = config / "grid"
            grid.mkdir(parents=True, exist_ok=True)
            for source, target in ARTWORK.items():
                shutil.copyfile(root / "current" / "steam" / source, grid / target.format(id_))
            if closed or policy == "no":
                write_shortcuts(config / "shortcuts.vdf", lambda kept: [s for s in kept if not ours(s, exe)] + [shortcut_entry(root, exe, id_)])
                configset_add(configset_path(steam, user))
            log(f"Steam user {user.name}: shortcut {id_}")
    if restart:
        start_steam()
    if closed:
        return "added"
    return "written while Steam runs" if policy == "no" else "not written"


def remove_from_steam(root, ui, policy):
    exe = f'"{root / NAME}"'
    id_ = appid(exe, NAME)
    roots = steam_roots()
    if not roots:
        return True
    closed, restart = steam_closed(ui, policy)
    if not closed and policy != "no":
        return False
    for steam in roots:
        for user in steam_users(steam):
            config = user / "config"
            for target in ARTWORK.values():
                (config / "grid" / target.format(id_)).unlink(missing_ok=True)
            if (config / "shortcuts.vdf").exists():
                write_shortcuts(config / "shortcuts.vdf", lambda kept: [s for s in kept if not ours(s, exe)])
            configset_remove(configset_path(steam, user))
    if restart:
        start_steam()
    return True


LAUNCHER = """#!/bin/sh
# ezfs, as Steam starts it: a newer build first, if there is one
# (EZFS_NO_UPDATE=1 to skip that), then the program. ezfs-deck.py writes this.
here=$(dirname "$(readlink -f "$0")")
if [ -z "$EZFS_NO_UPDATE" ]; then
    python3 "$here/ezfs-deck.py" update --dir "$here" --at-start --gui || true
fi
exec "$here/current/{program}" "$@"
"""


def desktop_entry(root):
    script = f'python3 "{root}/ezfs-deck.py"'
    return f"""[Desktop Entry]
Type=Application
Name={NAME}
Comment=Flight simulator
Exec="{root}/{NAME}"
Path={root}
Icon={root}/icon.png
Terminal=false
Categories=Game;Simulation;
StartupWMClass={NAME}
Actions=update;uninstall;

[Desktop Action update]
Name=Update {NAME}
Exec={script} update --dir "{root}" --gui

[Desktop Action uninstall]
Name=Uninstall {NAME}
Exec={script} uninstall --dir "{root}" --gui
"""


def installed_in(root):
    """Whether an install of this script's is in `root`."""
    return (root / "install.json").is_file() and (root / "current").is_symlink()


def usable(root):
    """Whether nothing in `root` is anybody else's: what an install made
    of it, or began to make, may be there."""
    if not root.exists() or installed_in(root):
        return True
    names = {"install.json", "current", *MADE}
    return root.is_dir() and not (root / NAME).is_dir() and all(p.name in names for p in root.iterdir())


def free_bytes(path):
    path.mkdir(parents=True, exist_ok=True)
    return shutil.disk_usage(path).free


def running(root):
    """The versions that a program runs from."""
    versions = (root / "versions").resolve()
    found = set()
    for exe in Path("/proc").glob("[0-9]*/exe"):
        try:
            path = Path(os.readlink(exe))
        except OSError:
            continue
        if versions in path.parents:
            found.add(path.relative_to(versions).parts[0])
    return found


def tidy(root, *keep):
    """Every version goes but these and those that run."""
    for old in (root / "versions").iterdir():
        if old.name not in {*keep, *running(root)}:
            shutil.rmtree(old, ignore_errors=True)


def unpack(root, site, data, m, ui, rate=None):
    """Makes `m`'s version in versions/: the parts the current version lacks
    downloaded, checked and unpacked, the rest linked. At `rate` bytes a
    second, if it says one. Gives its directory, and its installer."""
    net, disk = Pace(rate), Pace(rate and rate * DISK)
    version = m["version"]
    current = installed(root)
    have = {p["sha256"]: p for p in current["parts"]} if current else {}
    missing = [p for p in m["parts"] if p["sha256"] not in have]
    needed = sum(p["size"] for p in missing)
    # An older manifest does not say it of each part.
    unpacked = sum(p["unpacked"] for p in missing) if all("unpacked" in p for p in missing) else m["unpacked"]
    wanted = needed + unpacked + (1 << 30)
    if free_bytes(root) < wanted:
        raise Failed(f"{NAME} needs {wanted / 1e9:.1f} GB of free space in {root}. Only {free_bytes(root) / 1e9:.1f} GB are free.")
    log(f"{NAME} {version}: download {len(missing)} of {len(m['parts'])} parts, {needed / 1e6:.0f} MB")

    versions = root / "versions"
    new = versions / f"{version}.partial"
    if new.exists():
        shutil.rmtree(new)
    new.mkdir(parents=True)
    downloads = root / "downloads"
    downloads.mkdir(exist_ok=True)

    # The installer, checked against the manifest, beside the install.
    installer = fetch(f"{site}/deck/{m['installer']['path']}")
    if hashlib.sha256(installer).hexdigest() != m["installer"]["sha256"]:
        raise Failed("The installer from the site is not correct. Try again later.")

    for part in m["parts"]:
        if part["sha256"] in have:
            for name in part["files"]:
                source, target = root / "current" / name, new / name
                target.parent.mkdir(parents=True, exist_ok=True)
                try:
                    os.link(source, target)
                except OSError:
                    shutil.copy2(source, target)

    done = 0
    for part in missing:
        packed = downloads / (part["name"] + (".tar.gz" if part["gzip"] else ".tar"))
        with open(packed, "wb") as whole:
            for chunk in part["chunks"]:
                path = downloads / chunk["key"].replace("/", "_")
                if not (path.exists() and path.stat().st_size == chunk["size"] and sha256_file(path) == chunk["sha256"]):
                    download(f"{data}/{chunk['key']}", path, chunk, done, needed, ui, net)
                done += chunk["size"]
                with open(path, "rb") as f:
                    shutil.copyfileobj(Paced(f, disk), whole, 1 << 20)
        if sha256_file(packed, disk) != part["sha256"]:
            raise Failed(f"The download of part {part['name']} is not correct. Try again.")
        with open(packed, "rb") as f, tarfile.open(fileobj=Paced(f, disk), mode="r:gz" if part["gzip"] else "r:") as tar:
            names = tar.getnames()
            if sorted(names) != sorted(part["files"]):
                raise Failed(f"The download of part {part['name']} has incorrect files. Try again.")
            if hasattr(tarfile, "data_filter"):
                tar.extractall(new, filter="data")
            else:
                for member in tar.getmembers():
                    if not member.isfile() or member.name.startswith("/") or ".." in member.name.split("/"):
                        raise Failed(f"The download of part {part['name']} has an incorrect file: {member.name}")
                tar.extractall(new)
        packed.unlink()
        for chunk in part["chunks"]:
            (downloads / chunk["key"].replace("/", "_")).unlink(missing_ok=True)
    ui.done()

    program = new / m["program"]
    if not os.access(program, os.X_OK):
        raise Failed(f"The download does not have the program {m['program']}. Try again.")
    (new / ".manifest.json").write_text(json.dumps(m))
    final = versions / version
    if final.exists():
        shutil.rmtree(final)
    new.rename(final)
    shutil.rmtree(downloads, ignore_errors=True)
    return final, installer


def take(root, site, data, m, ui, rate=None):
    """Makes `m`'s version the current one."""
    version, versions = m["version"], root / "versions"
    if version in running(root):
        # Unpacked to fly from it, and never made the current one.
        final, installer = versions / version, fetch(f"{site}/deck/{m['installer']['path']}")
        if hashlib.sha256(installer).hexdigest() != m["installer"]["sha256"]:
            raise Failed("The installer from the site is not correct. Try again later.")
    else:
        final, installer = unpack(root, site, data, m, ui, rate)

    # The script and the launcher, then the switch: one rename.
    (root / "ezfs-deck.py.new").write_bytes(installer)
    os.replace(root / "ezfs-deck.py.new", root / "ezfs-deck.py")
    launcher = root / f"{NAME}.new"
    launcher.write_text(LAUNCHER.format(program=m["program"]))
    launcher.chmod(0o755)
    os.replace(launcher, root / NAME)
    shutil.copyfile(final / "steam" / "icon.png", root / "icon.png")
    link = root / "current.new"
    link.unlink(missing_ok=True)
    link.symlink_to(Path("versions") / version)
    os.replace(link, root / "current")
    (root / "install.json").write_text(json.dumps({"site": site, "data": data, "version": version}))

    tidy(root, version)
    log(f"{NAME} {version} is installed in {root}")


def download(url, path, chunk, done, total, ui, net):
    h = hashlib.sha256()
    got = 0
    request = urllib.request.Request(url, headers={"User-Agent": f"{NAME}-deck/{FORMAT}"})
    last = 0.0
    with urllib.request.urlopen(request, timeout=TIMEOUT) as response, open(path, "wb") as out:
        for block in iter(lambda: Paced(response, net).read(1 << 18), b""):
            out.write(block)
            h.update(block)
            got += len(block)
            if time.monotonic() - last > 0.25:
                last = time.monotonic()
                ui.progress((done + got) / max(total, 1), f"Download of {NAME}: {(done + got) / 1e6:.0f} / {total / 1e6:.0f} MB")
    if got != chunk["size"] or h.hexdigest() != chunk["sha256"]:
        path.unlink(missing_ok=True)
        raise Failed(f"The download of {url} is not correct. Try again.")


def settings(root, args):
    """The site and data origin: as given, else as installed from."""
    saved = {}
    try:
        saved = json.loads((root / "install.json").read_text())
    except (OSError, ValueError):
        pass
    site = (args.site or saved.get("site") or SITE).rstrip("/")
    return site, saved.get("data"), args.data


def data_origin(site, m, given):
    return (given or m.get("data") or "https://data.ezfs.fly").rstrip("/")


def install(args, ui):
    root = Path(args.dir).expanduser().absolute()
    if not usable(root):
        raise Failed(f"{root} contains other files. Use an empty directory, for example --dir {root / NAME}")
    site, _, given = settings(root, args)
    m = manifest(site)
    data = data_origin(site, m, given)
    log(f"Install {NAME} from {site} in {root}: download {m['download'] / 1e9:.2f} GB, disk {m['unpacked'] / 1e9:.2f} GB")
    if installed(root) and installed(root)["version"] == m["version"]:
        log(f"{NAME} {m['version']} is already installed")
    else:
        take(root, site, data, m, ui)
    APPLICATIONS.mkdir(parents=True, exist_ok=True)
    (APPLICATIONS / f"{NAME}.desktop").write_text(desktop_entry(root))
    state = add_to_steam(root, ui, args.steam_restart)
    if state == "added":
        ui.info(f"{NAME} is installed. In your Steam library, open Non-Steam to find it.")
    elif state == "written while Steam runs":
        ui.info(f"{NAME} is installed. Return to Gaming Mode. Steam then shows it in the library.")
    elif state == "not written":
        ui.info(f"{NAME} is installed, but Steam does not show it. Close Steam. Then run this installer again.")
    else:
        ui.info(f"{NAME} is installed: {root / NAME}")


def update(args, ui):
    root = Path(args.dir).expanduser().absolute()
    site, saved_data, given = settings(root, args)
    current = installed(root)
    if current is None:
        raise Failed(f"{NAME} is not installed in {root}")
    try:
        m = manifest(site, AT_START_TIMEOUT if args.at_start else TIMEOUT)
    except (OSError, ValueError) as e:
        if args.at_start:
            log(f"The installer cannot find a newer version ({e}). The installed version starts.")
            return
        raise
    if m["version"] == current["version"]:
        if not args.at_start:
            ui.info(f"{NAME} {m['version']} is the newest version.")
        return
    take(root, site, given or saved_data or data_origin(site, m, None), m, ui)
    # Artwork follows the build; the shortcut itself does not change.
    for steam in steam_roots():
        for user in steam_users(steam):
            grid = user / "config" / "grid"
            if grid.is_dir():
                id_ = appid(f'"{root / NAME}"', NAME)
                for source, target in ARTWORK.items():
                    if (grid / target.format(id_)).exists():
                        shutil.copyfile(root / "current" / "steam" / source, grid / target.format(id_))


def ask(program):
    """Asks the program that flies to hand its flight to `program`, and says
    what it answers. Whether it did."""
    last = ""
    with socket.socket(socket.AF_UNIX) as s:
        s.settimeout(SWAPS)
        try:
            s.connect(str(SOCKET))
        except OSError:
            raise Failed("the version that flies has no swap: it flies on")
        s.sendall(f"{program}\n".encode())
        with s.makefile() as answer:
            for line in answer:
                last = line.strip()
                log(f"swap: {last}")
    return last.startswith("swapped")


def swap(args, ui):
    root = Path(args.dir).expanduser().absolute()
    site, saved_data, given = settings(root, args)
    current = installed(root)
    if current is None:
        raise Failed(f"{NAME} is not installed in {root}")
    m = manifest(site)
    version, versions = m["version"], root / "versions"
    data, rate = given or saved_data or data_origin(site, m, None), args.rate * 1e6
    if args.beside:
        tidy(root, version, current["version"])
        if not (versions / version / ".manifest.json").exists():
            unpack(root, site, data, m, ui, rate)
    elif version != current["version"]:
        take(root, site, data, m, ui, rate)
    runs = running(root)
    if not runs:
        log(f"{NAME} does not run: nothing to swap")
    elif runs == {version}:
        log(f"{NAME} {version} runs already")
    elif not ask((versions / version / m["program"]).resolve()):
        raise Failed("not swapped: the version before flies on")
    tidy(root, version, installed(root)["version"])


def uninstall(args, ui):
    root = Path(args.dir).expanduser().absolute()
    if not installed_in(root):
        raise Failed(f"{NAME} is not installed in {root}")
    if not args.yes and not ui.ask(f"Remove {NAME} from {root} and from Steam?"):
        return
    if not remove_from_steam(root, ui, args.steam_restart):
        raise Failed("Steam is open. Close Steam. Then try again.")
    (APPLICATIONS / f"{NAME}.desktop").unlink(missing_ok=True)
    for name in [*MADE, "current", "install.json"]:
        path = root / name
        if path.is_dir() and not path.is_symlink():
            shutil.rmtree(path)
        else:
            path.unlink(missing_ok=True)
    # Whatever else is in it is not this script's.
    if not any(root.iterdir()):
        root.rmdir()
    ui.info(f"{NAME} is removed. Its logs and benchmarks stay in {HOME / '.local' / 'share' / NAME}.")


def main():
    parser = argparse.ArgumentParser(description=f"Installs {NAME} on a Steam Deck, updates it, uninstalls it")
    commands = parser.add_subparsers(dest="command", required=True)
    for name, help_ in [("install", "download, unpack, add to Steam; again: update in place"), ("update", "take a newer build, if there is one"), ("uninstall", "remove it and its Steam shortcut"), ("swap", "take a newer build, and have the flight go on in it")]:
        command = commands.add_parser(name, help=help_)
        command.add_argument("--dir", default=str(DIR), help=f"where it is installed (default {DIR})")
        command.add_argument("--site", help=f"the site to install from (default: as installed, else {SITE})")
        command.add_argument("--data", help="the data origin the parts come from (default: the manifest's)")
        command.add_argument("--steam-restart", choices=["ask", "yes", "no"], default="ask",
                             help="with Steam running: ask to restart it, restart it, or write its files anyway (shown after its next start)")
        command.add_argument("--yes", action="store_true", help="ask nothing")
        command.add_argument("--gui", action="store_true", help="ask and tell with dialogs (zenity), not on the terminal")
        if name == "update":
            command.add_argument("--at-start", action="store_true", help="as the launcher calls it: quick, and quiet when there is nothing newer")
        if name == "swap":
            command.add_argument("--rate", type=float, default=8.0, help="the most to download, MB/s (default 8)")
            command.add_argument("--beside", action="store_true", help="only fly it: the version installed stays the one that Steam starts")
    args = parser.parse_args()
    ui = Ui(args.gui, args.yes)
    try:
        {"install": install, "update": update, "uninstall": uninstall, "swap": swap}[args.command](args, ui)
        code = 0
    except (Failed, OSError, ValueError, KeyError, tarfile.TarError) as e:
        ui.done()
        if getattr(args, "at_start", False):
            # The game starts all the same, as installed.
            log(f"{NAME} did not update: {e}")
        else:
            ui.error(f"{NAME}: {e}")
        code = 1
    sys.exit(code)


if __name__ == "__main__":
    main()
