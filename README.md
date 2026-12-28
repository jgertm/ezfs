<img src="assets/icon.svg" width="64" height="64" alt="">

# ezfs

ezfs is a flight simulator for the browser and for native systems.
The browser uses WebGPU. The native program uses wgpu with the graphics API of the host.
The programs share the flight model, renderer, and aircraft data.

[Open the simulator](https://ezfs.fly).

## Run a local flight

1. Install [Bazelisk](https://github.com/bazelbuild/bazelisk).
2. Start the server from the repository root.

   ```sh
   bazelisk run //server -- --address 127.0.0.1
   ```

3. Open <http://127.0.0.1:8765> in a browser with WebGPU.

Bazel downloads the compilers and source data.
To serve other devices, omit `--address`.
For options, run `bazelisk run //server -- --help`.

## Build and test

| Task | Command |
|---|---|
| Build the server and its site | `bazelisk build //server` |
| Restart the local server after a change | `tools/ibazel run //server` |
| Run the tests | `bazelisk test //...` |
| Measure the flight model | `bazelisk run -c opt //flightlab:bench` |

The [browser tests](browser/README.md) and the [gallery](gallery/README.md) draw in software. Neither needs a GPU.

## Flight controls

Press `?` for the controls. Open the pause menu to select an aircraft, [Air Combat](combat/README.md), or a [fighter lesson](lessons/README.md), change the weather, or set up a gamepad.
[Flight settings](app/flight-settings.md) share a flight by address. `?lang=de` shows [German](lang/README.md).

| Control | Key |
|---|---|
| Pitch forward or back | W or S |
| Roll left or right | A or D |
| Apply left or right rudder | Q or E |
| Increase or decrease throttle | R or F |
| Apply wheel brakes | Hold Space |
| Change the camera | C |
| Pause or resume | P |

The [device files](input/README.md) supply the controls in the simulator.

## Native program

Run `bazelisk run -c opt //native -- --windowed` to fly in a window.
See the [native guide](native/README.txt) for sound, gamepads, and benchmarks.
See the [Steam Deck guide](deck/README.txt) to install it.

## Development

- For image tests, clips, benchmarks, and scene costs, see the [gallery guide](gallery/README.md).
- For regional frame cost and Deck timings, see the [cost map](costmap/README.md) and the [timed Deck flights](deck/flights/README.md).
- For trends, see the [performance data](perf/README.md).
- For build and test rules, see the [project rules](CLAUDE.md) and the [profile tools](tools/agents/README.md).
- For releases and telemetry, see the [deployment guide](deploy/README.md).
- To replay a flight of the native program, see the [session records](record/README.md).
- For random values, see the [noise guide](noise/README.md).

## World

The flight model uses Earth-centred, Earth-fixed coordinates.
Terrain heights use the WGS 84 ellipsoid. The altimeter uses the EGM2008 geoid for mean sea level.
See the [datum conversions](geodesy/README.md).

The model includes Earth rotation and normal gravity. It uses the U.S. Standard Atmosphere 1976.
The simulation clock uses UTC. Set the date and time in the [flight settings](app/flight-settings.md) to repeat a flight.

The [scene data guide](assets/README.md) lists build and test targets.

### What is still simplified

| Area | Limit | Details |
|---|---|---|
| Aircraft | A broken wing or tail has no stump. Without friction in the controls, a slow aircraft rolls hands off. No pilot faints. | [Flight model](sim/README.md), [eyes](session/README.md#the-pilots-eyes), limits of [F4U-1D](assets/aircraft/f4u/README.md#estimates-and-limits), [Bf 109](assets/aircraft/bf109/README.md#estimates-and-limits), [T-38A](assets/aircraft/t38a/README.md#flight-model-limits), [737-800](assets/aircraft/b738/README.md#flight-model-limits), [CRJ-700](assets/aircraft/crj7/README.md#flight-model-limits), [PA-28](assets/aircraft/pa28/README.md#estimates-and-limits), [SR22](assets/aircraft/sr22/README.md#estimates-and-limits), [R22](assets/aircraft/r22/README.md#estimates-and-limits) |
| Weather | Hills cause no mountain waves. Clouds cause no icing or snow. | [Air and aerodynamics](sim/README.md#air-and-aerodynamics), [sky and clouds](render/README.md#sky-and-clouds) |
| Automatic flight | The FMS does not take off, land, or avoid high ground. Recordings need similar aircraft. | [FMS](session/README.md#fms), [recordings](recording/README.md#limits) |
| Water | Waves change reflected light on a flat surface. Sea level has no tide. | [Water and ground](render/README.md#water-and-ground), [terrain](assets/README.md#terrain-and-airports) |
| Terrain and airports | Resolution and [ground covers](ground/README.md#limits) vary by region. Runway starts cover the conterminous United States. | [Scene data](assets/README.md) |
| Buildings | Large steep roofs have no gables. | [Buildings](assets/README.md#regional-buildings) |
| Landmarks | Survey gaps and bridge approaches use estimates. Many obstruction lights hover. | [Landmark accuracy](assets/landmarks/README.md#bridges) |
| Trees | Trees cover only the Bay Area. | [Vegetation limits](assets/vegetation/README.md#limits) |
| Collisions | Wheels strike nothing. | [Solids](solids/README.md#limits) |
| Roads | Roads follow the terrain slope. Most widths and markings use design rules. | [Road and railway limits](road/README.md) |
| Light | The sky, shadows, and night lights use approximations. | [Image limits](render/README.md) |
| Sound | The propeller, exhaust, and cabin use estimated parameters. | [Aircraft sound limits](sound/README.md) |
| Moving map | The tiles cover only the Bay Area. FAA data covers only the United States. Only San Francisco checkpoints have names. Narrow water is absent. Only the PC-21 has a cockpit map. | [Moving map](chart/README.md) |
| Frame rate | A 90 Hz Steam Deck holds 90, 45, or 30 frames per second. In a browser, new tiles can delay frames. | [Frame rate](render/README.md#frame-rate), [Deck guide](deck/README.txt) |
| Joysticks | Two devices, on Linux. | [Limits](input/README.md#limits) |
| Replay | A replay cannot repeat the tile arrival order or the device load. | [Session records](record/README.md#limits) |
| Build tools | Rust programs get the same maths results on each host. Python tools and Rust constants use the host C library. | [Hermetic maths](tools/rust/README.md#hermetic-maths) |
| Game elements | The SLAC Klystron Gallery is a fly-through tunnel, about 1.6 times the real section. Air Combat enemies see through buildings and marine cloud. The guns have no recoil. Fighter lessons use calm air. | [SLAC tunnel](landmark/tunnel/README.md), [Air Combat](combat/README.md#limits), [fighter lessons](lessons/README.md#limits), [tutorial](session/README.md#the-tutorial) |

## Glossary

| Term | Meaning |
|---|---|
| Aircraft station | A position for a load, such as a seat or fuel tank. |
| Datum | A reference for positions or heights. |
| FMS | Flight management system. |
| Geoid | A surface of equal gravity potential that approximates mean sea level. |
| Lidar | Distance measurement with a laser. |
| Scene | A view of a flight at a given place and time. |
| Session record | The inputs and the clock of one native flight. |
| Tile | Geographic data for one part of the world. |

## Credits

Open **Credits** in the simulator for the data sources and licences.
See the [credits guide](credits/README.md) for attribution, derived data, and unresolved licence terms.

## Layout

| To find | Open |
|---|---|
| Flight dynamics, aircraft systems, and model tests | [Flight model](sim/), [flight tests](flightlab/), [collisions](solids/), [aircraft data](assets/aircraft/README.md) |
| Controls, flight state, and instruments | [Controls](input/), [flight session](session/), [instruments](app/src/instruments.md) |
| Native program and Steam Deck installation | [Native](native/README.txt), [swap](native/swap/README.md), [Steam Deck](deck/README.txt) |
| Remote actions on the Steam Deck | [Deck worker](deck/worker/README.md) |
| Remote actions on the Mac | [Mac worker](mac/worker/README.md) |
| Browser application and public site | [Application](app/), [web files](web/), [server](server/), [deployment guide](deploy/README.md) |
| Flight paths | [Paths](flightpath/README.md), [recordings](recording/README.md) |
| Coordinate systems and elevation data | [Geodesy](geodesy/), [tile formats](terrain/), [tile generator](tiler/) |
| Airports, buildings, bridges, and roads | [Source assets](assets/), [survey tools](surveyor/), [landmark models](modeller/), [road tiles](paver/) |
| Sky, clouds, lights, and sound | [Sky](sky/), [clouds](clouds/), [lights](lights/), [sound](sound/) |
| Graphics and visual tests | [Scene](scene/), [renderer](render/), [gallery](gallery/), [performance data](perf/) |
| Picture comparisons | [Comparisons](comparisons/README.md) |
| Data sources and licences | [Source records](third_party/), [credits](credits/) |
| Development rules | [Contributor guide](CONTRIBUTING.md), [project rules](CLAUDE.md) |
