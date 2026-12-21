# Project rules

Design ezfs for worldwide flight, different aircraft types, and supersonic flight.
Correct a regional, aircraft, or flight-regime limitation when you find it.
If you cannot correct it, record it under [World](README.md#what-is-still-simplified). Tell the user.

## Simulation and data

- Use WGS 84 positions in ITRF2014 at epoch 2010.0. Use ellipsoid heights and the EGM2008 geoid for mean sea level.
- Convert other datums during the build. Take each published constant or parameter from its source. Cite that source in the code.
- Test against an independent reference when one exists.
- Use pure functions and plain data. Use the simulation interface `step(aircraft, earth, state, controls, dt) -> state`.
- Use [noise](noise/README.md) for every random value. Use the world seed, stream, position, and time. Never use a stateful random number generator.
- Prefer end-to-end tests. Use scripted flights for dynamics. Check built assets against the real world.
- Give each test page a date and time. Use `page::DAY`, `page::NIGHT`, or `page::SUNRISE` from `app/tests/page.rs`. Use `DATE` and `TIME` for gallery scenes.

## Source and documentation

- Use a command-line library for every binary. Use `clap` derive in Rust or `argparse` or an equivalent library in Python.
- Build all software and data with Bazel and bzlmod. Pin each download by checksum in a module under `third_party/`.
- Put third-party crates in the root `Cargo.toml`. Run `CARGO_BAZEL_REPIN=1 bazelisk build //...` to update their pins.
- Update documentation with the change. Use ASD-STE100 Simplified Technical English. Use approved words and consistent technical names.
- Define technical names in a short glossary. Use active voice. Give one instruction per sentence. Use the imperative for instructions.
- Limit instructions to 20 words and descriptions to 25 words per sentence. Limit each paragraph to six sentences.
- Keep articles. Limit noun groups to three nouns. Avoid verbs that end in `-ing`. Use numbered lists for procedures.
- Describe the current system. Keep change history in Git. Keep each fact in one place near the code that owns it.
- Keep the root README short. Summarize conventions, the world model, and its limits there. Link to detailed references. Document file formats beside their readers.

## Build and test

Use `bazelisk test //...` for the full suite. The first build downloads approximately 4 GB of source data.
The toolchains are hermetic. The NixOS host has no system C compiler.

- Keep the build and tests fast. Run the [five-profile budget check](tools/agents/README.md) before every hand-back.
- Profile each action above its budget. Reduce its time. Repeat a measurement under isolation if machine load affects it.
- Report why an action cannot meet its budget. The user must approve any budget exception and its reason.
- Use all cores for a tool or test that processes many items. Use `laps::parallel::map` or scoped threads.
- Declare the CPU requirement with `tags = ["cpu:8"]`. Report build phases with `laps::lap`.
- Test a behaviour that does not need a browser with a [headless test](app/headless/README.md). It runs locally without a GPU.
- Keep one browser smoke test of the shipped page for keys, gamepad, touch, menu, and reload.
- Add a browser test only for a property that a headless test cannot check. State that reason in the test.
- Load a browser test page once. Set subsequent scenes with `window.ezfsScene`. Use `chrome.patience()` for waits.
- Do not wait for minutes. Wait for image completion only when the test checks the image.
- Mark a target `manual` if nothing uses its output to build another target.
- Compare output files before and after a speed change. Diagnose each failure. Do not retry a failed action.
- Save complete build and test output when you might need it. Use `set -o pipefail` and `2>&1 | tee <log>`.
- Read the saved log. Use `--test_arg=--nocapture --test_output=all` to show output from passing Rust tests.

## Running

Bazelisk uses `tools/bazel`. The queue permits two concurrent local builds across all checkouts.
It queues build, test, coverage, and the build phase of run in request order.
A build that starts beside another build uses half of the cores.
A build can release its place while it waits for the remote worker. It requests a new place when local work resumes.

- Submit one Bazel command at a time per checkout. Allow time for the queue when you set a timeout.
- Use `EZFS_NO_QUEUE=1` only for a GPU gallery or browser action after a queued build of its targets in the same checkout.
- Never compile or build data locally outside the queue. Dedicated timing runs use `--config=bench` and bypass the queue automatically.
- Use the default `gpu` renderer for normal tests. Accept only its references. Each renderer has separate files under `gallery/reference/<renderer>/`.
- The GPU renderer uses Chrome on a rented RTX 30-series worker. The keeper rents it on demand and releases it after a day idle.
- The keeper reads `~/.config/ezfs/vast_api_key`. See the [GPU worker guide](tools/keeper/README.md) for status and logs.
- If the worker stalls, let the keeper replace it. Never stop the keeper or run `keeper down` while another agent builds.
- Use `--renderer=software` only as a fallback without worker access or when offline. The software renderer uses local SwiftShader.
- Do not accept software references. Reduce local concurrency with `--local_resources=cpu=16` if necessary.
- Use `bazelisk run //browser:capture -- <url> <out.png>` for a local SwiftShader screenshot. Do not use it for timing.
- Increase `GENERATION` in `tools/keeper/src/main.rs` if a change must replace the running keeper.
- Merge that change only when no agent has a run in progress. The successor rents a new worker.

## Remote actions

- Send only `GallerySceneGpu`, `browser_test`, and `native_test` actions to the rented worker. Chrome produces stills and encodes clips there.
- Use `browser_test` for a new Chrome test. Use `native_test` for a test of the native program with the worker's Vulkan driver.
- Send only the native program, the site, and required driver files for a native test.
- Use `--no-sandbox` only for Chrome in the rented container on the project page. Keep Chrome sandboxed on the local host.
- Reserve the `bench` pool for dedicated timing tests. Run one `browser_test(pool = "bench")` at a time with `--config=bench`.
- Send only manual `browser_test(pool = "mac")` tests to the Mac with `--config=mac`. See the [benchmark commands](gallery/README.md#performance).
- If the Mac is off or asleep, report the failure. Do not retry. Never start, stop, or change anything on the Mac yourself.
- Report a refused timing if battery power, Low Power Mode, display sleep, or user activity prevents the measurement.
- Use `--anyway` only at the user's request. Report its use.

## Server and gallery

- Use `//server` for development and the public site. It serves the site and accepts telemetry on port 8765 by default.
- Use `tools/ibazel run //server` to rebuild after each save. Reload the tab. Browser tests use `//server:packed`, which omits benchmark scenes.
- Gallery actions use `//server:stage`, the [scene page](app/src/stage/README.md) without menus or touch controls.
- Add each new shader to `render::SHADERS` and the list in `app/src/assets.rs`.
- Use the [gallery procedures](gallery/README.md) to build, test, compare, and film scenes. Inspect the pictures after each rendering change.
- Use `bazelisk test //gallery/...` to compare with references. Use `bazelisk run //gallery:accept` to accept changed references.
- Gallery actions draw eight scenes in sequence in one loaded page in pinned headless Chrome.
- After a rendering change, run `bazelisk run //gallery:compare -- --out <dir>`. Use `--against software` for a comparison with SwiftShader.
- Use manual clips to inspect shimmer, flicker, and sudden changes in detail. A clip covers three seconds of simulation time.
- Use hybrid sampling by default for the page, gallery, references, clips, benchmarks, and scoreboard. Request `samples=4` explicitly for full four-sample operation.
- Omit the camera aircraft from gallery stills, references, comparisons, and clips. Use `draw_aircraft = True` only for a scene about the aircraft.
- The scene tests compare scene counts with the accepted records. See the [cost checks](gallery/README.md#costs).
- Accept a cost increase only after you examine the scene. Use a device GPU and `/bench` for timings.
- Save the benchmark report in `perf/`. Timing tests save their own reports. Never write a report in `perf/*.json` by hand.
