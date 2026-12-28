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
- Write each text that a player can see in ASD-STE100 Simplified Technical English. Obey the [player words](app/player-words.md).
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
- Delete dead code. The [dead code check](tools/dead_code/README.md) finds it.
- Compare output files before and after a speed change. Diagnose each failure. Do not retry a failed action.
- Only a dropped connection permits a new request for a game file. See the [connection rule](app/menus.md#lost-connection).
- Save complete build and test output when you might need it. Use `set -o pipefail` and `2>&1 | tee <log>`.
- Read the saved log. Use `--test_arg=--nocapture --test_output=all` to show output from passing Rust tests.

## Running

Bazelisk uses `tools/bazel`, which saves a [build profile](tools/agents/README.md).

- Submit one Bazel command at a time per checkout. A second command waits for the first.
- Build with `--config=rbe`. Many local builds at the same time overload this machine.
- Never compile or build data outside Bazel.
- Chrome draws with SwiftShader, a software Vulkan, here and on BuildBuddy. Do not use it for timing.
- Reduce local concurrency with `--local_resources=cpu=16` if necessary.
- Use `bazelisk run //browser:capture -- <url> <out.png>` for a local SwiftShader screenshot. Do not use it for timing.

## Remote actions

- Use `--config=rbe` to run actions on BuildBuddy. See the [BuildBuddy guide](tools/buildbuddy/README.md).
- Tag a test `manual` if BuildBuddy cannot run it. The [presubmit](.github/workflows/README.md#presubmit) runs all other tests for each pull request.
- Use `browser_test` for a new Chrome test. With `--config=rbe`, BuildBuddy runs it.
- Give a test that starts the simulator in Chrome `tags = NEEDS_GPU`. Tell the user that no machine runs it. See the [browser tests](browser/README.md).
- Keep Chrome sandboxed on this machine and on the Steam Deck.
- Use `--no-sandbox` only for build and test actions on BuildBuddy that open our own pages. Set `CHROME_ENV` for such an action.

## Server and gallery

- Use `//server` for development and the public site. It serves the site and accepts telemetry on port 8765 by default.
- Use `tools/ibazel run //server` to rebuild after each save. Reload the tab. Browser tests use `//server:packed`, which omits benchmark scenes.
- Gallery actions use `//server:stage`, the [scene page](app/src/stage/README.md) without menus or touch controls.
- Add each new shader to `render::SHADERS` and the list in `app/src/assets.rs`.
- Use the [gallery procedures](gallery/README.md) to build, test, compare, and film scenes. Inspect the pictures after each rendering change.
- The gallery targets are `manual`, because a software drawing takes minutes. Use `bazelisk test //gallery:<scene>_test` for a scene. Use `bazelisk run //gallery:accept` to accept changed references.
- Gallery actions draw eight scenes in sequence in one loaded page in pinned headless Chrome.
- After a rendering change, run `bazelisk run //gallery:compare -- --out <dir>`.
- Use manual clips to inspect shimmer, flicker, and sudden changes in detail. A clip covers three seconds of simulation time.
- Use hybrid sampling by default for the page, gallery, references, clips, benchmarks, and scoreboard. Request `samples=4` explicitly for full four-sample operation.
- Omit the camera aircraft from gallery stills, references, comparisons, and clips. Use `draw_aircraft = True` only for a scene about the aircraft.
- The scene tests compare scene counts with the accepted records. See the [cost checks](gallery/README.md#costs).
- Accept a cost increase only after you examine the scene. Use a device GPU and `/bench` for timings.
- Save the benchmark report in `perf/`. Never write a report in `perf/*.json` by hand.
