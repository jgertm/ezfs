# Headless tests

A headless test runs the simulator without a browser and without a GPU.
It uses the same start, frame, input, and menu code as the page. The renderer uses the no-op device of wgpu, which draws nothing.

Use a headless test for a behaviour that does not need a browser: flight controls, menus, settings, and published state.
Use a `browser_test` for a picture, for a browser interface, or for the page lifecycle.

## Write a test

1. Add `app/tests/headless_<name>.rs`.
2. Add `<name>` to the list of headless tests in `app/BUILD.bazel`.
3. Start the simulator with `headless::start(query, size)`. The query has the format of the page address.
4. Send input with the `Sim` functions: `key_down`, `key_up`, `set_pads`, `pointer`, and the mouse functions.
5. Advance the simulator with `headless::frames` or `headless::until`.
6. Read the published state with `sim.body(name)` or `headless::json(sim, name)`.
7. Operate a menu with `headless::key`, `choose`, `act`, `pick`, and `fill`. Read the menu with `headless::menu` and `headless::pause`.
8. Operate a gamepad with `headless::pad`, `button`, and `tap`.
9. Read the address with `sim.address()`. Read the followed links with `sim.take_links()`.

Run the test with `bazelisk test //app:headless_<name>_test`.

## Fly a test at a fixed time step

1. Add `stepped=<rate>` to the query. Each frame then moves the simulation by one step of `1/<rate>` seconds.
2. Call `sim.steps(1)` before each frame.
3. Add `landmarks=off&lamps=off&shadows=off&casters=off&buildings=none&roads=off` if the test does not use that scenery. The terrain stays.

The scenery switches make a frame approximately two times faster. `app/tests/headless_tutorial.rs` is an example.

## Limits

- The no-op device returns zero for each value that the program reads from the GPU.
- The native build has no touch controls.
- The first frames load the scene data. A start to a complete picture takes approximately 10 seconds in a development build.
