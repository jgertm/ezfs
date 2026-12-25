# Gallery

The gallery opens a fixed scene in Chrome. Each scene has a name, a date, a time, and a camera position.
Chrome draws it on SwiftShader, a software Vulkan. This takes 1 to 4 minutes for each scene.
The test compares its image with the accepted reference. It also checks the [costs](#costs) of the scene.

The gallery targets are `manual`. `bazelisk test //...` does not draw a scene.
With `--config=rbe`, BuildBuddy draws the scenes and films the clips. The files are the same as from this machine.
The references are in `gallery/reference/`. The directory has no references now.

## Inspect a scene

1. Build the scene.

   ```sh
   bazelisk build //gallery:kpao-runway
   ```

2. Open `bazel-bin/gallery/kpao-runway.png`.
3. Run the test for the scene.

   ```sh
   bazelisk test //gallery:kpao-runway_test
   ```

4. Compare changed images with their references.

   ```sh
   bazelisk run //gallery:compare -- --out /tmp/ezfs-images
   ```

Use `bazelisk run //gallery:accept -- --scenes kpao-runway` to accept references for one scene. Separate multiple scene names with commas.

## Scenes of a pull request

Each scene is also a picture of a [comparison](../comparisons/README.md), which the Steam Deck draws.
Set `compared` to `landmarks` or `weather` for a scene about one of them. The default is `scenes`.

## The reference driver

Each reference record gives the GPU and the driver that drew the picture in `drawn_on`.
A different driver can change the settled exposure of a still by up to 0.02 EV. The other pixels stay the same.
The test does not compare a picture from a different driver. It fails with `DRIVER MISMATCH`.
To move the references to a different driver, get the user's approval and accept all scenes on that driver.

## Clips

Use a clip to check for flicker or a sudden change in detail as the aircraft moves.
To save six frames from the approach to Palo Alto, run this command.

```sh
bazelisk run //gallery:clips -- --out /tmp/ezfs-clips --frames 6 kpao-final
```

Use `--at 1.2,1.3` to select frames by time in seconds.
Most scenes omit the aircraft that carries the camera. Set `draw_aircraft = True` for a scene that shows the aircraft.

## Time limit

Chrome has 900 seconds to settle a picture and 900 seconds to film a clip. On SwiftShader, two types of target exceed this limit:

- A batch with a scene of layered clouds, such as `bay-three-layers`.
- A clip of 180 frames. A frame takes 8 to 10 seconds. Use `--//gallery:clip_timing=1,10` for a clip of 10 frames.

## Costs

The record of a scene is `<scene>.json`. It gives the counts of the scene, such as triangles and draw calls.
The accepted record is `reference/<scene>.json`. The scene test makes these checks:

| Check | Limit | Source |
|---|---|---|
| Counts | 10 % more than the accepted record, rounded up | `GROWTH` in [lib.rs](src/lib.rs) |
| GPU memory | The memory of the device class of the scene | `TARGETS` in [memory.rs](../render/src/memory.rs) |
| Shader size, overdraw, and bytes written | One limit for all scenes | `budget` in [BUILD.bazel](BUILD.bazel) |
| Predicted GPU time | 16.6 ms on each device with a benchmark in [perf](../perf/), the Steam Deck first | `budget` in [BUILD.bazel](BUILD.bazel) |

The counts are triangles, draw calls, shadow triangles, shadow draw calls, memory, and fragment operations.
A decrease always passes. A scene without an accepted record passes the count check.
The accept command records the new counts. It shows a table of each scene with changed counts.
A scene is for the Steam Deck (`steam-deck`) by default. A `native` scene is for the Mac (`mac`).
Use `scene(device = ...)` to select a different class.

The [landmark budget](../landmark/src/budget.rs) limits each landmark when the build makes the landmark list.

To accept a cost increase, do these steps.

1. Look at the scene picture and the failure message.
2. Make sure that the increase is necessary.
3. Accept the scene with `bazelisk run //gallery:accept -- --scenes <scene>`.
4. Say in the commit what the increase gives.

## Performance

A benchmark measures time on a device. If perf/ has no benchmark of the Steam Deck, the scene test gives a note.

| Task | Command |
|---|---|
| Measure an optimized build in a browser | `bazelisk run //server:opt`, then open `/bench?opt` |
| Compare two reports | `bazelisk run //perf:ratio -- perf/a.json perf/b.json` |
| Fly the timed routes on the Steam Deck | `bazelisk run //deck/flights:run` |
| Draw the trends by commit | `bazelisk run //perf:trends` |

Save the report of the benchmark page in [perf](../perf/).
See the [scene definitions](BUILD.bazel) for scene names and budgets.
