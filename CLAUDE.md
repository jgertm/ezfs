# flightsim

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
- Prefer end-to-end tests: scripted flights for the flight model, checks of
  built data against the real world for assets.
- Document as you go: conventions and the world model in `README.md`, file
  formats next to the code that reads them.

## Running

- `bazelisk test //...` runs everything. The first run downloads about
  4 GB of source data.
- `tools/ibazel run //server` is the dev server with hot reload, on port
  8765. Under ibazel the server process survives rebuilds, so restart it
  by hand after changing the server itself.
- The gallery (`gallery/BUILD.bazel`) draws fixed scenes with the real
  page in a pinned headless Chrome, WebGPU on a software Vulkan, one
  cached build action per scene. `bazelisk test //gallery/...` compares
  them with `gallery/reference/`; `bazelisk build //gallery:<scene>` draws
  one to look at (`bazel-bin/gallery/<scene>.png`); `bazelisk run
  //gallery:accept` accepts new references. Look at the pictures after
  any rendering change. `bazelisk run //browser:capture -- <url>
  <out.png>` takes a screenshot of any page the same way. A frame takes
  several seconds, so none of this is for timing.
- After a rendering change, `bazelisk run //gallery:compare -- --out
  <dir>` writes a before-and-after PNG for each scene that changed and
  prints the paths.
- Cost is budgeted here, not timed: each scene's record of counts
  (`gallery/reference/<scene>.json`) is held to the budget in
  `gallery/BUILD.bazel` by its test. Real timings come from a device
  with a GPU opening `/bench` on the dev server, which saves them to
  `perf/`; never write a `perf/*.json` by hand. README, "Performance".
- Each scene keeps several cores busy. On a machine busy with other
  builds a scene can time out taking its picture;
  `--local_resources=cpu=16` draws fewer at once.
- The machine is NixOS with no system C compiler; toolchains are hermetic.
