ezfs native simulator
=====================

The native simulator uses the same aircraft, scenery, and renderer as the browser program.
The Linux and Steam Deck packages use Vulkan. The Mac package uses Metal.

Start a flight
--------------

1. Extract the archive.
2. Open a terminal in the extracted folder.
3. Run ./ezfs-native.

Use --windowed for a window. Use --scene golden-gate to start over the bridge.
Press Esc to open the pause menu. Select Exit to end the program. Press J to mute the sound.
The program uses the default audio output. A flight can continue without an audio device.
Restart the program after an audio device disconnects.

On the Deck, add ezfs-native to Steam as a non-Steam game.
Start it from Gaming Mode to use the Deck gamepad.
On the Mac, open the program in Finder or Terminal.
If macOS requests approval, use System Settings > Privacy & Security.

Under Steam, the program reads the virtual gamepad that Steam gives to the game.
The home button opens the Steam menu. The flight continues while the Steam menu is open.
Press Start to pause the flight first.

On Linux, the program reads a joystick or a throttle from the kernel, not from Steam.
While you use the joystick, the program prevents the screen saver and sleep. This stops 5 minutes after the last movement.
Move the throttle lever to connect it to the throttle of the aircraft.
Open Controls in the pause menu for the function of each control.
See input/README.md for the known devices.

Report a problem
----------------

The program writes a log in ~/.local/share/ezfs/native.log.
The log records the start, the GPU, the window, the surface, the gamepads, and a program that stops.
A level line records each change of the render scale, the detail, and the frame rate, with the frame times.
A display line records the refresh rate of the monitor. The program assumes 60 Hz if the monitor gives no rate.
Under gamescope on the Steam Deck, the display line records the panel rate that gamescope gives.
A frames line records the frame count and the current level at intervals of five minutes.
A full log becomes native.log.1. Each file is at most 256 KB. The log holds no personal data.

The program also keeps a session record of each flight in ~/.local/share/ezfs/records/.
The record holds the inputs and the clock, not video. It takes approximately 13 MB for each hour and at most 1 GiB.
A replay of the record shows the same flight again. Use --no-record to fly without a record.
See record/README.md for the format, the upload, and the replay.

Use --vulkan-memory with a duration in seconds to print the memory heaps of each GPU.
Each line gives the size of a heap, the budget from the Vulkan driver, and the memory held.
Send both files with a report of a hang or a failure.

Measure performance
-------------------

    ./ezfs-native --bench --scenes kpao-runway,downtown-san-francisco --size 3024x1724
    ./ezfs-native --bench --set scoreboard --frames 40 --size 3024x1724

The benchmark waits for each scene to load. It draws ten warm-up frames.
The default measurement uses 300 frames. It writes the report in ~/.local/share/ezfs/benchmarks/.
Use --out to select a different location. Use --help for all options.

Use --frame-log FILE to record each displayed frame of a flight.
Each line gives the time, the interval, the detail level, the position, and the GPU time of each pass.
If the address holds the level (scale=, detail=, reach=), each line gives the CPU and GPU time of that frame.
Use --stop-after SECONDS to end a flight without input.
The timed Deck flights use both (deck/flights/README.md).

The Deck scene list is gallery/deck.json. Select a route with this command.

    ./ezfs-native --set deck --scene neighborhood-dawn --size 1280x800

Write a video
-------------

    ./ezfs-native --headless --scene golden-gate --seconds 10 --size 1280x800 --video flight.mp4

The video has 60 frames for each second. Put stepped= in the query for a different number.
It has the same pixels each time on the same computer.
Each frame waits for its scenery, so the program needs more time than the video.
Use --query for a different flight. Put scale= in the query to select the render scale.
Use --frame-times FILE to fly at full speed and to write the time of each frame, JSON.
Add --sound flight.wav to write the sound to a second file.
With --replay, --video writes a video of the recorded flight.

Update a Deck from a source checkout
------------------------------------

Use SSH and rsync to transfer changed files. Preview the changes first.

    bazelisk run //native:deploy -- deck@steamdeck --dry-run
    bazelisk run //native:deploy -- deck@steamdeck

The destination is ~/Games/ezfs-native. Use --directory for a different destination.
Use --port for a forwarded port and --jobs for the number of connections.

Inspect frame output
--------------------

Run //native:drawn_test after a rendering change. It compares the runway scene with the picture that Chrome draws in the same build.

Use --headless with --trace-frames to write one CSV record per frame.
Select a fixed position, time, camera, and size for comparisons.
Use the same solar time and scene with hold-exposure or lights=off to inspect changes.

The trace includes initial asset loads. The exposure meter can report an earlier frame.
Reading pixels waits for the GPU and changes the interval between frames.
The encoded RGB mean is not physical luminance. Offscreen output excludes the display compositor.

Profile asset preparation
-------------------------

1. Set EZFS_STREAM_TRACE=1 for the flight.
2. Save standard error to stream.log.
3. Extract the request order in a source checkout.

       python3 native/profile_stream.py stream.log --out requests.txt > requests.json

4. Replay the requests with the same program and site.

       EZFS_STREAM_INLINE=1 ./ezfs-native --site SITE --profile-stream requests.txt > inline.json
       ./ezfs-native --site SITE --profile-stream requests.txt > workers.json

Each report gives elapsed time, the longest executor turn, and geometry counts.
Replay excludes GPU uploads and display timing. Disable tracing for measurements of displayed frames.

For regional vegetation tests in a checkout, use the profile_regional_vegetation and picture_regional_vegetation filters on //native:drawn_test.
Run the ignored test with --test_arg=--ignored. Save its undeclared outputs.
Compare the same site, scene, resolution, and frame count.
