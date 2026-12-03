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

The native and browser builds share the GPU HUD, menus and flight controls.
On the Deck, Start pauses, View resets to the runway, and L3 trims for level
flight at the current airspeed. X opens Aircraft Actions. On a keyboard,
W S A D fly, R F adjust throttle, C switches cameras, and Esc opens Pause.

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

Vegetation regression profile (from a source checkout)
------------------------------------------------------

    bazelisk test -c opt //native:drawn_test --test_filter=profile_regional_vegetation --test_arg=--ignored --test_arg=--nocapture --test_output=all --cache_test_results=no
    bazelisk test -c opt //native:drawn_test --test_filter=picture_regional_vegetation --test_arg=--ignored --test_output=all --cache_test_results=no

The timing saves a 120-frame report for kpao-runway, bay-north and
santa-cruz-mountains at 1280x720 in the test's undeclared outputs. Repeat
it sequentially three times, saving vegetation.json between invocations.
The separate picture diagnostic saves the three stills. Compare revisions
with the same built site, scenes, resolution and frame count. Inspect CPU
laps, shadow GPU passes and frame interval p95 as well as median GPU time.
These use the configured shared GPU worker: times there are indicative,
not physical Steam Deck timings. Run without other rendering work.

On 2026-12-03, matched native Vulkan runs on the shared RTX 3080 worker
found that scanning each tree's shadow bounds took 15.5-18.4 ms per frame.
Bounding contiguous runs of 32 instances once at upload reduced that to
0.9-1.2 ms, keeping instance order, geometry and shadow distance. Over
three 120-frame repeats, median frame intervals changed as follows
(medians of the three repeats, ms):

    scene                  before     after
    kpao-runway             30.885    10.977
    bay-north               27.460    10.300
    santa-cruz-mountains    28.707     9.321

The runway and bay PNGs were byte-identical. In the mountain still, 64 of
921,600 pixels differed by one channel level; no channel changed by more
than one. No tree positions, LODs, house fade or shadow range changed.
The original combined diagnostic took 137 s; timing and pictures are now
separate actions to keep repeated cold starts out of a single test.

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

Live night diagnostic
---------------------

In Desktop Mode, from the unpacked directory, run each command below.
They draw the same stationary night view on the Deck's Vulkan driver and
write one CSV row per live frame. Keep the terminal's stderr as well: it
identifies the GPU and driver. Run each separately from a fresh start.

    query='?paused&bare&camera=chase&aircraft=pc21&lat=37.7974&lon=-122.3609&agl=225&heading=285&date=2026-06-15&time=07:00&scale=off'
    ./flightsim-native --headless --query "$query" --size 640x360 --trace-frames 300 > baseline.csv 2> baseline.log
    ./flightsim-native --headless --query "$query&hold-exposure" --size 640x360 --trace-frames 300 > held.csv 2> held.log
    ./flightsim-native --headless --query "$query&lights=off" --size 640x360 --trace-frames 300 > lights-off.csv 2> lights-off.log

The last condition disables all aircraft lights, including strobes. The
held exposure takes effect only after the scene and meter have settled;
the held column shows when that happens.
Rows begin at startup, including streaming; elapsed_ms is wall time and
EV is the exposure used to draw that frame. mean_srgb_luma is the mean
of the output's encoded RGB luma, not physical luminance; black_fraction
counts pixels with all three channels at most 1/255. The meter reading
is asynchronous and may be from an earlier frame. Reading the output
waits for the GPU after every frame and changes the frame cadence. This
is an offscreen diagnostic, so a display or compositor-specific blackout
will not necessarily appear in it.

Deck test scenes live in gallery/deck.json. Open /bench?set=deck in the
browser gallery, or launch a named route with the native simulator:

    ./flightsim-native --set deck --scene neighborhood-dawn --size 1280x800

The gallery supplies the starting conditions. Physical timing runs fly live.
The Deck campaign applies its own timing windows and right-stick input for
pan rows. Stage gallery/deck.json alongside native/campaign/matrix.py for
standalone runs, or pass --catalog SITE/gallery/deck.json to the selector.
||||||| parent of 9d749565 (Prepare native landmark assets on bounded CPU workers)
Native streaming profile
------------------------

FLIGHTSIM_STREAM_TRACE=1 writes landmark request and completion rows to
stderr, including file bytes, disk-read ms and CPU preparation ms. Each
stream-frame row gives start ms, scheduler ms, frame CPU ms and loading
completion; stream-lap rows retain the existing frame CPU breakdown.
These distinguish executor preparation from frame-thread uploads and GPU
submission. Tracing adds IO and is for diagnosis, not presented-FPS A/B.
Workers
prepare CPU meshes; the frame thread still owns caches, scene changes and
GPU uploads. At most two workers run, and the five-slot fetch gate remains
held through preparation. The queue holds at most five jobs. No asset
cache is added. FLIGHTSIM_STREAM_INLINE=1 prepares the same assets on the
frame thread for a same-binary A/B control.

Record the normal moving flight with --size 1280x800 --present-mode fifo.
The extraction script is in the source checkout (native/profile_stream.py):

    query='?aircraft=pc21&carried&lat=37.801&lon=-122.4715&heading=180&agl=90&pitch=-5&speed=125&date=2026-09-18&time=22:00&camera=cockpit&pixels=1280x800&scale=off'
    FLIGHTSIM_STREAM_TRACE=1 ./flightsim-native --query "$query" --size 1280x800 --present-mode fifo 2> stream.log
    python3 native/profile_stream.py stream.log --out requests.txt > requests.json

Replay that exact request order locally, without initializing a GPU:

    FLIGHTSIM_STREAM_INLINE=1 ./flightsim-native --site SITE --profile-stream requests.txt > inline.json
    ./flightsim-native --site SITE --profile-stream requests.txt > workers.json

Both reports give elapsed_ms, longest_turn_ms (one executor drain), and
vertex/index/placement counts in input order. Repeat in ABBA order with
the same optimized binary and site; preserve the landmark index and
request-list checksums. The replay bounds outstanding work but does not
model GPU uploads, visibility or display cadence. It measures preparation,
not presented frame times. For device A/B, leave tracing off, record the
same 45-second moving route and compare both 0–10s and 10–45s intervals.
