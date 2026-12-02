flightsim, native
=================

The simulator outside the browser: the same renderer, shaders, flight
model and data as the page, on the GPU's own graphics API through wgpu
(Vulkan on Linux and the Steam Deck, Metal on a Mac). Made to time the
renderer against the page in Chrome on the same machine; it also flies.

Unpack it anywhere. Nothing is installed or downloaded; nothing is
written but the benchmark reports.

Fly
---

    ./flightsim-native                         full screen, from Palo Alto
    ./flightsim-native --windowed              in a window
    ./flightsim-native --scene golden-gate     from a scene of the gallery

Keys as in the page (W S A D or the arrows, R F throttle, C camera,
P pause, 1 restart...), a gamepad as in the page (the Steam Deck's own
controls included); Escape quits. There are no menus, no instruments
on screen: the frame rate and GPU time are in the
window's title.

Engine sound follows the system default output (PipeWire/PulseAudio on
SteamOS, CoreAudio on Mac). J mutes; P pauses and silences. A missing
audio device leaves the simulator running silently. Restart after a lost
device. Benchmarks and headless renders are silent.

Time it
-------

    ./flightsim-native --bench --scenes kpao-runway,downtown-san-francisco --size 3024x1724
    ./flightsim-native --bench --set scoreboard --frames 40 --size 3024x1724

Each scene is drawn as /bench draws it in the browser: until its picture
is complete, then 10 frames not timed and 300 (--frames) timed, each
given to the GPU while it draws the one before, frames never waiting for
the display. It prints a table and writes the report, the browser's
/bench report format, to ~/.local/share/flightsim/benchmarks/ (or --out).
--size draws in a window of that size, in pixels; without it, full
screen. --present-mode immediate, mailbox or fifo (by default the
fastest the display has: immediate, else mailbox).

Steam Deck
----------

In Desktop Mode, run it from Konsole, or add flightsim-native to Steam
as a non-Steam game (Games, Add a Non-Steam Game, Browse) and start it
from Gaming Mode, with launch options such as `--bench --scenes
kpao-runway`; the report lands in /home/deck/.local/share/flightsim/
benchmarks/. Steam presents the Deck's controls as a gamepad.

Mac
---

From Terminal:

    cd flightsim-native-mac && ./flightsim-native --bench --size 3024x1724

Copied with scp it runs at once. Downloaded, or sent with AirDrop, macOS
marks it as from the internet, and refuses it ("cannot be opened because
Apple cannot check it"): it is signed ad hoc, not by a known developer.
Clear the mark once:

    xattr -dr com.apple.quarantine flightsim-native-mac

or open it once from Finder with Control-click, Open, or allow it in
System Settings, Privacy & Security. Double-clicking the program opens a
Terminal window that runs it.

`--help` lists every switch.

Incremental Steam Deck deployment
---------------------------------

From a Linux checkout with rsync and SSH access to the Deck, run:

    bazelisk run //native:deploy -- deck@steamdeck

Through a tunnel, use the forwarded port:

    bazelisk run //native:deploy -- deck@127.0.0.1 --port 22126

The default destination is ~/Games/flightsim-native. Use --directory to
choose another directory, --jobs to change the four parallel connections,
or --dry-run to preview changes. The target reads the unpacked native build
and compares file contents, including files from an initial tar install.
