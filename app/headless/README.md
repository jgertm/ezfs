# Headless tests

A headless test runs the simulator without a browser and without a GPU.
It uses the same start, frame, input, and menu code as the page. The renderer uses the no-op device of wgpu, which draws nothing.
It prepares each file on the frame thread, as the page does. The native game uses other threads.

Use a headless test for a behaviour that does not need a browser: flight controls, menus, settings, and published state.
Use a [browser test](../../browser/README.md) for a picture, for a browser interface, or for the page lifecycle.

## Write a test

1. Add `app/tests/headless_<name>.rs`.
2. Add `<name>` to the list of headless tests in `app/BUILD.bazel`.
3. Start the simulator with `headless::start(query, headless::SMALL)`. The query has the format of the page address.
4. Send input with the `Sim` functions: `key_down`, `key_up`, `set_pads`, `pointer`, and the mouse functions.
5. Advance the simulator with `headless::frames` or `headless::until`. `until` reports a wait of one second or more.
6. Read the published state with `sim.body(name)` or `headless::json(sim, name)`.
7. Operate a menu with `headless::key`, `choose`, `act`, `pick`, and `fill`. Read the menu with `headless::menu` and `headless::pause`.
8. Operate a gamepad with `headless::pad`, `button`, and `tap`.
9. Read the address with `sim.address()`. Read the followed links with `sim.take_links()`.
10. Read a start mark with `sim.marked(name)`. Read the work of each frame with `sim.work()`.
11. Lay out the touch controls with `sim.show_touch(Some((width, height)))`. Give the page size in CSS pixels. Set the window to that size times the device pixel ratio with `sim.resize`.

Run the test with `bazelisk test //app:headless_<name>_test`.

## Run a layout test in another language

1. Add the test to `_TRANSLATED` in `app/BUILD.bazel`. This makes `headless_<name>_de_test`.
2. Give English labels to `choose`, `act`, and `pick`. The helpers translate them.
3. Use `lang::say` for each text that the test compares.

The [languages](../../lang/README.md) are data. A test of a behaviour runs only in English.

## Fly a test at a fixed time step

1. Add `stepped=<rate>` to the query. Each frame then moves the simulation by one step of `1/<rate>` seconds.
2. Call `sim.steps(1)` before each frame.

`app/tests/learner.rs` is an example.

## Cut the network

1. Give `app::native::cut` a function from the path of a file to its fault, before the start. `Fault::Dropped` gives no answer. `Fault::Status` gives an HTTP status.
2. Make the function return `None` to let the file through.
3. Call `app::native::online` for the signal that the browser is online again.
4. Read the lines of the log with `app::native::logged`.

`app/tests/headless_connection.rs` is an example.

## Keep a test fast

A start takes approximately 3 seconds. The first settled picture takes approximately 3 seconds more.

- Use `headless::SMALL` for the window. The terrain detail follows the window height. Use a larger window only for a pointer position.
- Add `detail=0.01` after `headless::PLAIN` if the test uses large windows but not the ground. The last `detail` in a query applies.
- Use one simulator for each test case. Set a subsequent scene with `sim.set_scene(query)`.
- Use `headless::loaded` if the test needs the whole scene. Use `headless::settled` only if the test reads the settled state. The flight moves from the second frame.
- Keep each test below 20 seconds when it runs alone.

After the picture settles, the simulator draws one frame in 20. Each frame still moves the flight, the input, and the menus.
Call `sim.draw_every_frame()` after the start if the test reads what a frame does with its surface.
Each test thread has its own clock for `skip_clock`. Test cases can run in parallel.
The clock also follows the real time. Call `hold_clock()` to stop the real part. Then only `skip_clock` moves the clock.
Hold the clock if a test counts calls or waits per display tick. Machine load then cannot change the result.

## Limits

- The no-op device returns zero for each value that the program reads from the GPU.
- The native build has no touch controls. `show_touch` gives only their layout, so that the menus and the strip make room for them. It has no elements and no touch input.
- The first frames load the scene data.
- A frame that comes sooner than the display rate permits is not drawn. Move the clock with `skip_clock` between frames that must be drawn.
