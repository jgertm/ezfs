# ezfs

A browser flight simulator: Rust compiled to WebAssembly, drawn with wgpu,
built with Bazel. `README.md` describes the layout, the world model and how
to run things.

## Direction

The simulator is meant to become world-wide and to support many aircraft
types, including supersonic ones. Design for that.

- Do not leave correctness shortcuts for later. If something is only right
  for one region, one aircraft or one flight regime (a datum treated as
  another, a model valid only at low altitude or low speed), fix it when
  you find it. If it cannot be fixed now, list it in the README's World
  section and tell the user.
- Reference frames and datums are exact: WGS 84 (ITRF2014, epoch 2010.0)
  positions, heights above the WGS 84 ellipsoid, EGM2008 for sea level.
  Convert source data in any other datum during the build.
- Take published constants and parameters from their source and cite it in
  the code. Test against an independent reference where one exists.

## Conventions

- Every binary parses its command line with a proper library: `clap`
  (derive) in Rust, `argparse` or similar in Python. No hand-rolled
  argument parsing.
- Everything builds through Bazel with bzlmod, data included. Downloads
  are pinned by checksum in a module under `third_party/`. Third-party
  crates go in the root `Cargo.toml`; repin with
  `CARGO_BAZEL_REPIN=1 bazelisk build //...`.
- Pure functions over plain data. The simulation is `step(aircraft, earth,
  state, controls, dt) -> state`.
- Randomness goes through `noise`: every random value is a pure function
  of the world seed, a stream, place and time. Nothing may use a stateful
  random number generator. README, "Randomness".
- Prefer end-to-end tests: scripted flights for the flight model, checks of
  built data against the real world for assets.
- No test depends on when it is run. A page a test opens says its date
  and time (`page::DAY` or `page::NIGHT`, `app/tests/page.rs`; a
  gallery scene has `DATE` and `TIME`): without them the page takes the
  wall clock's, and a test that passes by day fails at night.
- Document as you go: conventions and the world model in `README.md`, file
  formats next to the code that reads them.

## Speed

The builds and the tests are fast (everything in about a minute) and
are kept so. README, "Profiling the build", has how to find what is
slow.

- Before handing work back, hold your builds to the budget:
  `python3 tools/agents/slow_actions.py --budget tools/agents/budget.json
  --checkout "$(basename "$PWD")" --last 5`. An action over it is
  profiled and made faster; one over on a loaded machine is measured
  again under isolation to establish its cost. If it cannot be, say why in your report:
  an entry in `tools/agents/budget.json`, with its reason, is the
  user's to agree to.
- A test or a tool that works through many things does it on every
  core (`laps::parallel::map`, or scoped threads) and says so to Bazel
  (`tags = ["cpu:8"]`); a build tool says where its time goes
  (`laps::lap`).
- A browser test loads the page once and sets further scenes in it
  (`window.ezfsScene`); it waits with `chrome.patience()`, never
  for minutes, and never for the picture to settle when it is not the
  picture it tests.
- What nothing is built from (a picture to look at, a count to read)
  is `manual`.
- A tool made faster must make the same files: compare before and
  after. A failure is found out, not retried.
- A build or test whose output you may want goes to a log, whole
  (`2>&1 | tee <log>` with `pipefail`), and the log is what is read:
  never run it again to see what a filter hid. A passing Rust test
  hides what it prints; `--test_arg=--nocapture --test_output=all`
  shows it.

## Running

- `bazelisk test //...` runs everything, in about a minute when nothing
  is cached but the data. The first run downloads about 4 GB of source
  data.
- Two builds or tests run at a time on this machine, whichever
  checkouts or agents start them: `tools/bazel` queues `build`, `test`,
  `coverage` and the building of what a `run` runs, in the order they
  came, and says whose builds it waits for; a checkout has one place
  at most, so call Bazel one at a time. Give a
  `timeout` room for the wait. A build that only waits for the GPU
  worker gives its place up by itself after 20 s and takes one again
  before it works here again (README, "Two builds at a time"). Only a run whose work is on the GPU
  worker goes round it, with `EZFS_NO_QUEUE=1`: a gallery draw or
  a browser test whose targets a queued build has just built in the
  same checkout, so that nothing is compiled or made here outside the
  queue. A timing run (`test --config=bench`) skips it by itself.
- The gallery and the browser tests draw with the renderer of
  `--//gallery:renderer` (`--renderer`): `gpu`, the default, Chrome on an
  RTX 30-series card rented from vast.ai through Bazel's remote execution, or
  `software`, Chrome on SwiftShader here. Each has its own references,
  `gallery/reference/<renderer>/`. `tools/bazel`, which bazelisk runs,
  starts the keeper (`tools/keeper/`) for `gpu`; it rents a worker on the
  first remote action and keeps it until it has been idle for a day. The API key
  is `~/.config/ezfs/vast_api_key`; the keeper's log, journal and
  state are in `~/.local/state/ezfs/keeper/`. Without a key, offline,
  or to draw here, add `--renderer=software`. README, "The GPU worker".
- When the worker seems stuck (Bazel shows actions waiting, none
  running), do nothing to it: the keeper replaces a stalled worker
  itself, and `keeper status` and its log say what it is doing. Never
  run `keeper down` or stop the keeper while other agents build: every
  checkout's remote actions fail with it. README, "The GPU worker".
- The user's Mac is a worker too, pool `mac`, for timings that mean
  what the user sees: `bazelisk run //gallery:mac -- survey` or `-- bench
  --scenes ...` (README, "The Mac worker"). Only `browser_test(pool =
  "mac")`s go there, with `--config=mac`; they are `manual`. When the Mac
  is asleep or switched off they fail at once and say so: do not retry,
  and never start, stop or change anything on the Mac yourself. A timing
  it refuses (battery, Low Power Mode, display asleep, the user at it) is
  reported as refused; `--anyway` only when asked, and say so.
- Timing runs go to a worker of their own, one at a time: a
  `browser_test` with `pool = "bench"` (`//gallery:bench_worker_*_test`), built
  with `--config=bench`. Nothing else goes there. README, "Timing runs".
- A change to `tools/keeper/` that should replace the running keeper
  raises `GENERATION` in `tools/keeper/src/main.rs`; without that, the
  keeper running stays. Merge one only when no agent is mid-run: the
  running keeper finishes what it has, but its successor rents anew.
- Only `GallerySceneGpu` actions (the stills, and the clips, which the
  same Chrome films and encodes), `browser_test`s and `native_test`s
  go to the worker: never send anything else there, it is a stranger's
  machine. A new test that drives Chrome is a `browser_test`; one that
  runs the native program on the worker's own Vulkan driver is a
  `native_test`, which the user allowed on 2026-12-02, carrying only the
  program, the site and what the driver loads (`gallery/renderer.bzl`,
  README "Native").
  Chrome on the worker runs with `--no-sandbox`, deliberately
  (`browser/src/lib.rs`): it is in the worker's container, on our own
  page. Chrome on this machine never does.
- `bazelisk run //server` is the server, on port 8765: the page as
  shipped, the one server for development and the public, serving the
  site and taking telemetry, nothing else. `tools/ibazel run //server`
  builds it and starts it again after each save; reload the tab.
  `//server:packed`, which the gallery and the browser tests start, is
  the same without `/bench`'s scenes. A new shader goes in
  `render::SHADERS` and in the list in `app/src/assets.rs`.
- The gallery (`gallery/BUILD.bazel`) draws fixed scenes with the real
  page in a pinned headless Chrome, eight scenes to a cached build
  action, set one after another in one loaded page.
  `bazelisk test //gallery/...` compares them with the renderer's
  references; `bazelisk build //gallery:<scene>` draws one's batch to look at
  (`bazel-bin/gallery/<scene>.png`); `bazelisk run //gallery:accept`
  accepts new references for the renderer of the flag, leaving those
  the tests count the same as they are. Look at the
  pictures after any rendering change.
- Work with the `gpu` renderer only: test with it and accept only its
  references. Do not run the gallery or the browser tests with
  `--renderer=software` as part of normal work, and do not accept
  software references: it is slow and loads the machine. `software` is
  a fallback for when the worker cannot be had, and its references are
  not kept up. `bazelisk run //browser:capture
  -- <url> <out.png>` takes a screenshot of any page with SwiftShader.
  None of this is for timing.
- After a rendering change, `bazelisk run //gallery:compare -- --out
  <dir>` writes a before-and-after PNG for each scene that changed and
  prints the paths; `--against software` puts each GPU picture beside
  SwiftShader's.
- `bazelisk run //gallery:clips -- <scene>...` (all scenes if none is
  named) films scenes in motion, three seconds each, and prints the
  paths: for judging shimmer, crawling and popping by eye. Clips are
  `manual`, in no test, and take about 15 s of the worker each, most
  of it loading the scene; filming waits for no clock. `--frames 6` or
  `--at 1.2,1.3` also writes those frames as PNGs beside each clip and
  on one sheet, taken in the page before encoding. README, "Clips".
- The scene is drawn as the hybrid (`samples=hybrid`, the default):
  the terrain, water, pavement and sky with one sample a pixel, their
  edges smoothed after; the buildings, landmarks, bridges and aircraft
  with four over them; the lights after, with one. `samples=4` draws
  the whole scene with four samples as before, `samples=1` with one.
  Everything draws the default (the page, the gallery and its
  references, clips, `/bench`, the board); a page that means four
  samples says `samples=4`. README, "The hybrid scene".
- Gallery scenes are drawn without the aircraft flown, everywhere:
  stills, references, tests, `:accept`, `:compare` and clips. Only a
  scene about the aircraft itself says `draw_aircraft = True`
  (`kpao-runway`, `pc21-runway`). README, "Without the aircraft".
- Cost is budgeted here, not timed: each scene's record of counts
  (`gallery/reference/<scene>.json`) is held to the budget in
  `gallery/BUILD.bazel` by its test. Real timings come from a device
  with a GPU opening `/bench` on the server, which offers the report to
  save in `perf/` (the timing tests save it themselves); never write a
  `perf/*.json` by hand. README, "Performance".
- Under `software` each scene keeps several cores busy. On a machine
  busy with other builds a scene can time out taking its picture;
  `--local_resources=cpu=16` draws fewer at once.
- The machine is NixOS with no system C compiler; toolchains are hermetic.
