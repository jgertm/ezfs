# Gallery

The gallery opens a fixed scene in Chrome. Each scene has a name, a date, a time, and a camera position.
The test compares its image with the reference for the selected renderer. It also checks the scene against its cost budget.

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

## Clips

Use a clip to check for flicker or a sudden change in detail as the aircraft moves.
To save six frames from the approach to Palo Alto, run this command.

```sh
bazelisk run //gallery:clips -- --out /tmp/ezfs-clips --frames 6 kpao-final
```

Use `--at 1.2,1.3` to select frames by time in seconds.
Most scenes omit the aircraft that carries the camera. Set `draw_aircraft = True` for a scene that shows the aircraft.

## Performance

A scene budget limits counts such as draw calls. A benchmark measures time on a device.

| Task | Command |
|---|---|
| Measure an optimized build on the dedicated GPU worker | `bazelisk run //gallery:bench_worker -- --opt` |
| Measure selected scenes on the Mac | `bazelisk run //gallery:mac -- bench --scenes kpao-runway` |
| Compare two reports | `bazelisk run //perf:ratio -- perf/a.json perf/b.json` |
| Fly the timed routes on the Steam Deck | `bazelisk run //deck/flights:run` |
| Draw the trends by commit | `bazelisk run //perf:trends` |

The benchmark writes its report to [perf](../perf/).
See the [worker rules](../CLAUDE.md#running) before you use a worker.
See the [scene definitions](BUILD.bazel) for scene names and budgets.

See the [GPU worker guide](../tools/keeper/README.md) for keeper status and the [Mac worker guide](../tools/mac_worker/README.md) for owner controls.
