# Session records

The native program records each flight in a session record. A replay of the record shows the same flight and the same picture again.
The record holds the inputs, the clock, and a key item each 5 s. It holds no video.
The web page records nothing. Only the native program writes a session record.

## Terms

| Term | Meaning |
|---|---|
| Session | One start of the native program, to its stop. |
| Session record | The files of one session: its chunks. |
| Chunk | One file of a session record. A new chunk starts each 5 minutes. |
| Item | One entry in a chunk: a frame, an input, a level, or a key item. |
| Key item | An item with the full flight state. A replay starts from a key item. |
| Window | The part of a session that a replay shows: a start time and an end time. |

## What the program records

The record holds what the program gives to the simulator, in the order that it gives it.
The simulator is deterministic for the same inputs and the same clock. The replay thus calculates the same flight again.

| Item | Content | When |
|---|---|---|
| Frame | The page clock, the UTC time, flags, the CPU and GPU time, the aircraft position (ECEF, f64) and attitude (f32), and the exposure | Each frame |
| Inputs | Keys, the mouse, the gamepads, the window size, the display rate, the display modes, a scene, and a gamepad layout | Each change |
| Level | The render scale, the detail rung, the frame rate, the reach, the display rate, and the reason | Each change, and after each key item |
| Air | The [slow part of the air](../sim/src/wind.rs) about the aircraft: the ground, the surface, and the turbulence | Each 0.1 s |
| Second | The number of terrain tiles loaded, a hash of their set, and the GPU time of each pass | Each second |
| Note | A file of the site that the program could not read, and why | When it occurs |
| Key item | The address, the flight state as JSON, the keys held, the mouse capture, the time of the last frame, and the exposure | Each 5 s |

The frame flags give a frame to the GPU (`GAVE`), a flight that is held (`WAITING`), the pause, the menu, a complete picture, and a crash.
The header of each chunk gives the build, the release, the world seed, the start address, the window size, the present mode, and the GPU.
After a [swap](../native/swap/README.md), `follows` gives the session that the flight comes from.
The world seed and the date and time of day are in the address. The weather and the camera are in the flight state.
A key item in Air Combat also holds the round: the targets, the shells, and the score.

### Why inputs and key items

The flight state is approximately 1.1 kB. The state of each frame at 60 frames per second is approximately 240 MB an hour.
The inputs and a frame line take 111 bytes for each frame before compression and 59 bytes after.
The record thus takes 12.7 MB for each hour at 60 frames per second (`app/tests/headless_replay.rs` measures it).
On a Deck with a 90 Hz panel, the program runs approximately 85 frames each second. A 90 s flight took 443 kB, approximately 18 MB for each hour.
The replay of inputs is exact: the replayed aircraft is at the same position, to 0 m.
The key items let a replay start near its window. They also hold the flight where an input cannot be replayed.

## Cost

The program writes each item into a buffer of 256 kB that it does not resize. It allocates nothing in a frame.
When the buffer holds 192 kB, the frame thread gives it to a writer thread and takes an empty buffer.
The writer thread compresses the items with zlib and writes them. The frame thread does not write to a file and does not wait.
The program logs the cost at its stop: `record: N frames, X us a frame on average, Y us the longest, Z buffers late`.
On an RTX 3060 the cost was 3.4 to 3.5 us a frame on average and 34 us at most. A frame at 60 Hz has 16 700 us.
A buffer is late when the writer did not give one back in time. The program then allocates a new buffer.

## Files

The program writes the records in `ezfs/records/<session>/` in its data directory.
On the Deck and on Linux, this is `~/.local/share/ezfs/records/`. Use `--record-dir` to change it.
Use `--no-record` to fly without a record. Use `--no-upload` to keep the record on the device.

| File | Content |
|---|---|
| `<session>/` | One session: `<start, UTC, as 20261213T101500Z>-<process id, hex>` |
| `<chunk>.part` | A chunk that the program writes now: `00000.part` |
| `<chunk>.rec` | A complete chunk |
| `<chunk>.sent` | An empty file: the server has the chunk |

A program that stops without an end leaves a `.part` file. The next start renames it to `.rec`.
The records take at most 1 GiB (`CAP` in `native/src/record.rs`). The program deletes the oldest complete chunks first.
1 GiB holds approximately 60 hours of flight on a 90 Hz Deck, and 75 hours at 60 frames per second.

### Chunk format

A chunk is `ezfs-record\n`, the header as one line of JSON, and then the items in a zlib stream.
The program flushes the zlib stream after each buffer. A chunk that stops early is thus readable up to its last flush.
All numbers are little-endian. A string is its length as u16 and its UTF-8 bytes.
A list of values is its length (u8), a byte (1 for f64, 0 for f32), and the values.
Each item starts with its tag (u8). `record/src/lib.rs` (`Encoder`) gives the fields of each item in order.

| Tag | Item | Tag | Item |
|---|---|---|---|
| 1 | Frame | 11 | Pads, in full |
| 2 | Key down | 17 | Pads, only the values that changed |
| 3 | Key up | 12 | Resize |
| 4 | Keys lost | 13 | Display rate |
| 5 | Pointer | 14 | Display modes |
| 6 | Mouse captured | 15 | Scene |
| 7 | Mouse lost | 16 | Gamepad layout |
| 8 | Mouse moved | 30 | Level |
| 9 | Mouse button | 31 | Key item |
| 10 | Mouse wheel | 32 | Second |
| 18 | Pointer moved, with a menu open | 33 | Note |
| 19 | Pointer button let go | 34 | Air |
| 20 | Finger | 21 | Trackpad pinch |

The `format` field of the header is 1. A reader refuses another format.
`record::decode` reads items. `record::files` reads chunk files and sessions. `record::summary` summarises a window.

## Upload

The program sends each complete chunk to a server when `~/.config/ezfs/record.toml` names one.
Without the file, the program keeps its records on the device and sends nothing.

```toml
server = "http://192.168.1.10:8765"
token = "<the device token>"
```

The program tries each 60 s, and once more at its end, when its last chunk is complete. A flight without a network continues.
The program sends the chunks that it could not send at a later start.
The program posts a chunk to `/records/<session>/<chunk>.rec` with `Authorization: Bearer <token>`.
`//server` keeps a chunk only when the SHA-256 of the token is in its keys file (`--record-keys`, `~/.config/ezfs/record_keys`).
Each line of the keys file is a device name and the SHA-256 of its token in hex. The server keeps the chunk in `~/.local/state/ezfs/records/<device>/<session>/`.
Without a keys file, the server refuses each chunk. The public site has no records address.

The repository and the shipped build hold no token. Each device has its own token in its own `record.toml`.

### Receiver

The receiver is `//server` with `--records-only`. It answers a chunk's post and nothing else: no page, no file, and no telemetry.
It keeps at most `--records-cap-gib` (20 GiB by default) and deletes the oldest chunks first.

1. Build it: `bazelisk build -c opt //server`.
2. Copy `bazel-bin/server/server` to `~/.local/share/ezfs/receiver/ezfs-records`.
3. Run it as a user service, as `ezfs-records --records-only --address :: 8766`.

The Deck finds this host by its mDNS name, as `http://server.local:8766` in `record.toml`.

### Pair a device

1. Make a token on this host. Keep it in `~/.config/ezfs/record_token`, mode 600. Do not show it.
2. Add a line `<device> <sha256 of the token>` to `~/.config/ezfs/record_keys` on this host.
3. Write `record.toml` with the receiver address and the token in `~/.config/ezfs/` on the device, mode 600.

### Revoke a device

1. Remove the device's line from `~/.config/ezfs/record_keys`. The receiver reads the file for each post, so it refuses the next post.
2. Remove `~/.config/ezfs/record.toml` on the device.

## Builds

A replay on the Deck uses the build of its session. At its start, the program links each file of its release into `ezfs/builds/<release>/` in its data directory.
The hard links take no space while the installer keeps the release. The installer keeps two versions. After that, a kept build takes approximately 3 GB.
The program deletes a kept build when no session names it.
The kept builds take at most 6 GiB that no installed version shares (`BUILDS_CAP`). Over the cap, the program deletes the build used longest ago.
The program keeps the sessions of a deleted build. Their summary and a replay with another build still work. `replay` says that the build is gone.
Where a hard link is not possible, as on another filesystem, the program keeps no build. It does not copy 3 GB.
A program that does not run from the installer (`versions/<release>/`) keeps no build.

## Replay a window

`bazelisk run //deck/flights:replay -- <time>` finds the session, prints a summary, and replays the window.
The time is local unless it has a zone: `2026-12-13T14:05:30`, `14:05:30` (today), `2026-12-13T13:05:30Z`, or POSIX ms.

```sh
bazelisk run //deck/flights:replay -- 14:05:30 --window 10s --on summary
bazelisk run //deck/flights:replay -- 14:05:30 --fetch --stills 14:05:31,14:05:35 --clip-every 6
bazelisk run //deck/flights:replay -- 14:05:30 --on software --level 0.75,2,60,3 --query '&shadows=off&buildings=none'
```

| Option | Effect |
|---|---|
| `--window`, `--before`, `--after` | The window around the time: `10s` (the default), `1m` |
| `--on deck` | The default. Replays on the Deck with the session's build in `~/Games/ezfs-replays` |
| `--on software` | Replays with this checkout's build on SwiftShader |
| `--on summary` | Prints the summary and cuts the record only |
| `--fetch` | Copies the Deck's records to `~/.local/state/ezfs/deck-records/` first. It reads only on the Deck |
| `--stills`, `--clip-every` | Writes stills at these times, and each Nth frame of the window as a clip |
| `--video` | Writes a video of the window, `window.mp4`. Only with `--on deck` |
| `--level` | Holds this level, not the recorded levels: scale, rung, rate, reach |
| `--live` | Flies the recorded inputs at the pace of this Deck. Its fidelity controller chooses the levels |
| `--size` | On the Deck, draws at this size, as `1280x800`, and not at the size of the display |
| `--query` | Adds these words to the recorded address, for a debug view: `shadows=off`, `buildings=none` |
| `--build checkout` | On the Deck, uses this checkout's build, not the session's |

The command searches `~/.local/state/ezfs/records/` (the server's) and `~/.local/state/ezfs/deck-records/`. Use `--records` to add others.
The summary gives the place, the level and its changes, the frame-time percentiles, and the late frames.
A late frame comes more than 1.5 frames of the held rate after the frame before.
The command cuts the chunks of the window to `<out>/record/`. The default `<out>` is `~/.local/state/ezfs/replays/<time>/`.

On the Deck, the replay first shows the window in a window at the recorded pace. It records its own frame times.
When stills, a clip, or a video are requested, a second pass without a window writes them. The command copies the results to `<out>/deck/`.
The command prints the display, its rate, and the size of the drawn picture (`deck/flights/README.md`, "Fly on a dock"). `shown.json` has the same values.
The replay does not run when the Deck is unfit for a measurement (`deck/flights/README.md`).
With `--on software`, the command copies the record to `native/replays/window/` and prints the `bazelisk test //native:replay_window` command.
The results are then in `bazel-testlogs/native/replay_window/test.outputs/`.

The native program replays with `--replay <dir> --from <time> --to <time>`. With `--headless`, it writes the stills, the clip, and the [video](../video/README.md).
Each replay writes `frames.csv` and `replay.json`. `frames.csv` gives each frame's recorded and replayed interval, CPU time, and GPU time, and the scale that it was drawn at.
The replay measures its CPU time with the machine clock, because the page clock is held at the recorded time.
It also gives the distance and the angle between the replayed and the recorded aircraft.
`replay.json` gives the largest distance and angle, both GPUs, the final flight, and notes.

### Fly the inputs again

A replay draws the recorded frames and no other frames. It cannot show how a different fidelity controller changes a flight.
With `--live`, the program gives the recorded inputs to a usual flight at their recorded times (`native/src/live.rs`).

1. The flight starts when the picture at the key item is complete.
2. Each input goes into the first frame at or after its recorded time.
3. The time steps are not the recorded time steps, so the aircraft drifts. Each key item sets the flight state again.

The Deck writes `<out>/deck/timing/flight.csv`: each frame's interval, and the level and the place once a second. The first seconds after the start are not part of the flight.

### How a replay works

1. The replay starts the simulator with the address of a key item at least 5 s before the window (`WARM`).
2. It sets the flight state, the keys, the exposure, and the clock from the key item.
3. It gives each input and level item to the simulator in the recorded order.
4. It sets the clock to the recorded time of each frame and calculates the frame. It holds the recorded level and exposure.
5. Before a frame, it waits until the ground under the aircraft is loaded. It also waits for a complete picture where the recorded frame had one.
6. A replay for pictures waits for the GPU before each frame. It draws a frame only where the recorded frame gave one to the GPU.

A flight draws a frame only when the GPU is not behind, so its drawn frames follow the GPU. Step 6 draws the same frames again.
`replay.json` gives the terrain tiles of each still beside the recorded tiles at the last second item.

The replay draws frames from the first 5 s but does not report them. The shadow and terrain caches fill in that time.

## Exactness

| Check | Result | Test |
|---|---|---|
| The aircraft in each replayed frame | 0 m, and at most 8e-8 rad, the f32 attitude | `//app:headless_replay_test`, in the suite |
| The flight at the end | The same JSON | `//app:headless_replay_test` |
| Two replays of a record | The same pixels | `//native:replay_test`, manual |
| A replay and the flight | At most 0.03 % of pixels, about 40 single pixels on facades | `//native:replay_test` |

The pictures of a replay and of its flight are not the same within `gallery::SAME`. The test holds them within five times that limit.
The tiles come in a different order in a replay. Coplanar surfaces of two tiles are then drawn in a different order.

## Limits

- A replay cannot repeat the order in which tiles arrive from the network or the disk. A few pixels can differ.
- An enemy in Air Combat flies clear of the ground far ahead of it. If that ground arrives in a different order, the enemy flies a different way.
- A replay cannot repeat the temperature of the device, the load of other programs, or the time that the GPU takes. Its frame times are its own.
- A replay holds the recorded level. With `fidelity=fed`, the fidelity controller of the replay does not change the level.
- A key item does not hold the press of a gamepad button that started before it. The flight state holds its effect.
- The key item does not hold the held trim, the throttle gesture, or the open menu page. A replay that starts in a menu can draw a different menu.
- A device sends its token over HTTP without encryption. Use upload only on a trusted local network.
- A Deck release is a hash of its files. No record maps it to a commit, so a deleted build cannot be built again for a replay.
- `--fetch` and the upload copy complete chunks only. The chunk that the program writes now becomes complete within 5 minutes, or at the stop.
- A chunk that the program could not send at its stop goes to the server at the next start of the program.
