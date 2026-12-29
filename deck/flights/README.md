# Timed Deck flights

The timed flights measure the native program on a Steam Deck. Each route flies straight and level on the autopilot.
The fidelity controller changes the level when a frame costs too much. A regression thus shows first as lower fidelity.
The report gives frame times and the level held on each route.

## Fly the routes

1. Make sure that the Deck is on, awake, on external power, and in Gaming Mode.
2. Run the command from a checkout.

   ```sh
   bazelisk run //deck/flights:run -- deck@steamdeck.local
   ```

3. Read the summary on standard error. The report is in `perf/deck-flights/`.
4. Draw the trends with `bazelisk run //perf:trends`.

The command copies the program and the site to `~/Games/ezfs-flights` on the Deck. It never changes `~/Games/ezfs`.
Each flight keeps its log and data in its own directory there.
The raw frame logs go to `~/.local/state/ezfs/deck-flights/<time>/` on this host.

One run flies each route twice. The difference between the two flights is the run-to-run noise.
Use `--repeats`, `--only`, and `--dry-run` to change the run. Use `--help` for all options.

A timed flight keeps no session record, so that timings stay comparable. Use `--record` to keep one.
With `--record`, each flight writes its record to `~/Games/ezfs-flights/records` on the Deck. The program sends it to no server.
Add `--upload` to also send it to the server that the Deck's `record.toml` names.
The report and its trend lines give `recorded`.

`fly.sh` marks the program's window as a game window for gamescope. By default it searches for the window by the program's PID.
Gamescope then shows the program on the panel, as it does for a player.
With `--find-window runner` it searches by the PID of `timeout`, and finds none. Gamescope then shows the Steam interface.
Use `--panel-shot SECONDS` to keep a gamescope screenshot (`panel.png`) and the focus state (`focus_info.txt`) of each flight.
The focus state has the root window's properties and the `focus:` lines that `gamescopectl focus_info` writes to the journal.
Use `--find-window alternate` to fly the two searches in turn, `runner` first.
An alternate run writes its report to `perf/deck-flights/side/`, with `by_window` for each route. It adds no line to the trend file.
The report and its trend lines give `find_window`.

Use `--samples` to write `samples.csv` once each second with `sample.sh`. A sample has the GPU load, the GPU power, the fan, and the GPU temperature.
It also has the GPU time of the Steam interface and of the program, from the kernel's DRM counters. Gamescope's counters are closed to the `deck` user.
The run record gives the means after the warm-up in `samples`.

## Fly on a dock

A Deck on a dock shows its picture on another display, and its own panel is off. `display.py` finds the display that is in use.
Each result gives the display, its resolution, its refresh rate, the size of the window, and the size of the drawn picture:

```text
docked: display DP-1, 3840x2160 at 60.00 Hz; window 1920x1080; drawn at 1488x837 on average (scale 0.775, from 0.750 to 1.000)
handheld: display eDP-1, 800x1280 at 60.00 Hz; window 1280x800; drawn at 1171x732 on average (scale 0.915, from 0.812 to 1.000)
```

The resolution is the first mode that the display offers. The panel of the Deck stands on its side, thus 800x1280.
The refresh rate is the rate during the flight. Gamescope sets the 90 Hz panel to 60 Hz for a game.
In the report, `shown` of each flight has the same values.

Do not compare a full-screen flight on a dock with a flight in the hand. Gamescope gives the game a larger window on a dock.
The timed routes always have a window of 1280 by 800. A replay has the size of the display, unless you give `--size 1280x800`.
A docked run writes its report to `perf/deck-flights/docked/`. It adds no line to the trend file.

## Fly at a held level

The fidelity controller changes the level during a flight. To compare levels, hold one level for the whole flight.

1. Give the level with `--hold`, as address options (`app/src/start.rs`).

   ```sh
   bazelisk run //deck/flights:run -- --only dense-sf-084 --hold 'scale=0.75&detail=0.7&reach=1.2'
   ```

2. Read the report in `perf/deck-flights/held/`. The report gives the options in `hold`.

The address turns off the controller. The frames are not paced to a rate, so `missed` is not counted.
A held run adds no line to the trend file. `costmap fit` does not read its report.

## Read the shader registers

A pixel shader that holds more registers lets fewer groups of fragments run at the same time on the Deck's GPU.
A small change to a long shader can thus slow every pixel that the shader draws.

1. Fly one route with `--shader-stats` and a held level.

   ```sh
   bazelisk run //deck/flights:run -- --only dense-sf-084 --repeats 1 --shader-stats --hold 'scale=0.75&detail=0.7'
   ```

2. Read `stderr.log` of the flight in the raw directory. Each `*** SHADER STATS ***` block gives one compiled shader.
3. Find the line `ezfs pipeline: <draw> | <defines>` before the block. The line `ezfs pipeline made:` with the same name follows the block.
4. Compare `Pre-Sched VGPRs`, `VGPRs` and `Subgroups per SIMD` of the pixel shaders with those of the base commit.

The driver writes the statistics only when it compiles, so the option turns off its shader cache. The frame times of such a flight are not valid.
`Pre-Sched VGPRs` gives the registers that the shader needs. The driver then fills registers up to the limit of its group count.

The driver gives each wave of 32 fragments its registers in blocks of 8. The groups per SIMD follow from the registers:

| VGPRs | ≤32 | 40 | 48 | 56 | 64 | 72 | 80 | 88–96 | 104–128 | 136–168 | 176–256 |
|---|---|---|---|---|---|---|---|---|---|---|---|
| Groups | 32 | 24 | 20 | 18 | 16 | 14 | 12 | 10 | 8 | 6 | 4 |

The shore shader needs 128 VGPRs at dusk, the most for eight groups. One more register gives it six groups.

A vertex shader that passes more than 8 vectors to its fragments costs more. The driver then computes the light of all corners, also of triangles that nobody sees.
`Combined outputs` gives the vectors. `LDS size` is 0 for a vertex shader that cannot drop triangles. A test in `render/src/gpu.rs` keeps the limit (`CULLED_VECTORS`).

## Check the shader registers

`registers.json` keeps the registers and groups of each pixel shader on the Deck. The free registers of a shader are the limit of its group count less its `Pre-Sched VGPRs`. The check fails when a recorded shader:

- runs fewer groups,
- holds more `VGPRs` after scheduling,
- keeps fewer than 4 free registers, or fewer than it had where it had fewer than 4.

Thus a shader can grow by some registers before the check fails. A shader at its limit, as the shore at dusk at 128 of 128, cannot grow.

1. Run the check before you merge a change to a shader.

   ```sh
   bazelisk run //deck/flights:run -- --only dense-sf-084 --hold 'scale=0.75&detail=0.7' --registers check
   ```

2. If the check fails, reduce the registers of the shader that it names.
3. Record the values with `--registers record` after a shader changes, if the check passes. Commit `registers.json`.
4. Record the values after you add a draw. The check does not read a draw that `registers.json` does not have.
5. Record the values after an update of the Deck's driver.

With `--shader-stats`, the program compiles one draw at a time. The check refuses a log in which the lines of two draws are mixed.
A check flight saves no report and adds no line to the trend file.
The check needs the Deck's driver. Thus it is not in `bazelisk test //...`. `registers_test` checks only how the log is read.

## When the command does not measure

The command checks the Deck before the run and before each flight. It does not measure when:

- the Deck does not answer,
- the Deck is on battery power,
- no display that is connected and enabled is on,
- a game is in use,
- another program of ours runs,
- or the controls moved during a 10-second watch.

A refused run adds a line with the reason to the trend file and exits with status 3. The command does not retry.
A flight with control input is marked `disturbed`. The report keeps it, but no result uses it.

## Routes

`routes.json` holds the routes. Each route has a name, a title, and the address of its start.
All routes use the Deck's 1280 by 800 picture. A route flies for `seconds`. The first `warm` seconds are not measured.

| Route | What it tests |
|---|---|
| `dense-sf-084` | Dense city at 750 ft, heading 084 over east San Francisco, noon |
| `sparse-byron` | Sparse towns near Byron and Brentwood, noon |
| `night-kpao-final` | Night lights on a 5 km final to Palo Alto |
| `dawn-palo-alto` | Low sun over Palo Alto |
| `fast-bay-pc21` | The PC-21 at full power over the bay: tiles stream at high speed |

## Replay a flight

`bazelisk run //deck/flights:replay -- <time>` replays a window of a flight from its session record.
On the Deck, it uses `~/Games/ezfs-replays` and the same checks as the timed flights.
For a timed flight's record, use `--fetch --deck-records Games/ezfs-flights/records --program Games/ezfs-flights/ezfs-native`. See [session records](../../record/README.md#replay-a-window).

## Report

`run.py` writes `perf/deck-flights/<time>-<commit>.json`. `costmap fit` and `//perf:trends` read it.

| Field | Content |
|---|---|
| `kind` | `deck-flights` |
| `time`, `build` | When, and the build: `commit`, `dirty`, and `program`, the first 16 digits of the program's SHA-256 |
| `device` | The GPU line and the last display line of the program's log (`frames.device`) |
| `pass_times` | Whether the Deck's driver gave GPU times for each pass |
| `seconds` | The time to copy, and the time of the whole run |
| `routes` | For each route: its fields, `runs`, `median`, and `spread` |

A run has `status` (`ok`, `disturbed`, `not flown`, or an exit status), the Deck's state before it, `summary`, and `segments`.
A summary gives frame-time quantiles (`p50_ms`, `p95_ms`, `p99_ms`), `missed` frames, and `held`, the level held most of the time.
A missed frame takes longer than 1.5 frames of the rate held. `levels` gives the share of time at each level.
A segment is 5 s of the flight. It gives the position, the level, and the median CPU, GPU, and pass times.
`median` is the median of the `ok` runs. `spread` is the largest difference between them.

## Trend file

Each run adds lines to `perf/deck-flights/trend.jsonl`: one for each route, or one for a refused run.
A route line has `time`, `build`, `status` (`measured`), `route`, `median`, `spread`, and `runs`.
A refused line has `status` (`refused`), `reason`, and the Deck's `state`.

## Frame log

`ezfs-native --frame-log` writes one CSV line for each frame drawn. `frames.py` reads it.
The columns are `seconds`, `interval_ms`, `frames`, `reach`, `rung`, `scale`, `rate`, `cpu_ms`, `gpu_ms`, and `why`.
Then follow `lat`, `lon`, `height_ft`, `heading`, and `passes`, as `name:ms` pairs separated by semicolons.
The program reads the level and the position once each second.
Without the controller, the level columns are empty. Then `cpu_ms` and `gpu_ms` are the times of the frame itself.

## Cost model

`costmap fit` fits the Deck's cost model to the segments of the reports ([cost map](../../costmap/README.md)).

```sh
bazelisk run //costmap -- fit --reports perf/deck-flights --out perf/deck-flights/model.json
```

The tool prints the prediction error of each route, for GPU time and for the level held.
