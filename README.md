<img src="assets/icon.svg" width="64" height="64" alt="">

# ezfs

ezfs is a flight simulator for the browser and for native systems.
The browser uses WebGPU. The native program uses wgpu with the graphics API of the host.
The two programs share the flight model, the renderer, and the aircraft data.

[Open the simulator](https://ezfs.fly).

## Run a local flight

1. Install [Bazelisk](https://github.com/bazelbuild/bazelisk).
2. Start the server from the repository root.

   ```sh
   bazelisk run //server -- --address 127.0.0.1
   ```

3. Open <http://127.0.0.1:8765> in a browser with WebGPU.

Bazel downloads the compilers and the source data.
To serve other devices on your network, omit `--address 127.0.0.1`.
For a list of server options, run `bazelisk run //server -- --help`.

## Build and test

| Task | Command |
|---|---|
| Build the server and its site | `bazelisk build //server` |
| Restart the local server after a source change | `tools/ibazel run //server` |
| Run the automated tests | `bazelisk test //...` |
| Measure the flight model | `bazelisk run -c opt //flightlab:bench` |

The [browser tests](browser/README.md) and the [gallery](gallery/README.md) draw in software. They need no GPU.

## Flight controls

Press `?` to show the controls. Open the pause menu to select an aircraft, change the weather, or set up a gamepad.
Use the [flight settings](app/flight-settings.md) to share a flight by address.

| Control | Key |
|---|---|
| Pitch forward or back | W or S |
| Roll left or right | A or D |
| Apply left or right rudder | Q or E |
| Increase or decrease throttle | R or F |
| Apply the wheel brakes | Hold Space |
| Change the camera | C |
| Pause or resume | P |

The [bindings table](input/src/bindings.rs) supplies the controls shown in the simulator.

## Native program

Run `bazelisk run -c opt //native -- --windowed` to fly in a window.
See the [native guide](native/README.txt) for sound, gamepads, and benchmarks.
See the [Steam Deck guide](deck/README.txt) for installation.

## Development

- For image tests, clips, benchmarks, and scene costs, see the [gallery guide](gallery/README.md).
- For regional frame cost and Deck timings, see the [cost map](costmap/README.md) and the [timed Deck flights](deck/flights/README.md).
- For trends by commit, see the [performance data](perf/README.md).
- For build and test rules, see the [project rules](CLAUDE.md) and the [profile tools](tools/agents/README.md).
- For releases and telemetry, see the [deployment guide](deploy/README.md).
- To replay a flight of the native program, see the [session records](record/README.md).
- For random values, see the [noise guide](noise/README.md).

## World

The flight model uses Earth-centred, Earth-fixed coordinates.
Terrain heights use the WGS 84 ellipsoid. The altimeter uses the EGM2008 geoid for mean sea level.
See the [datum conversions](geodesy/README.md).

The model includes Earth rotation and normal gravity. It uses the U.S. Standard Atmosphere 1976.
The simulation clock uses UTC. Specify the date and time in the [flight settings](app/flight-settings.md) to repeat a flight.

The [scene data guide](assets/README.md) lists build and test targets for terrain, airports, roads, bridges, and landmarks.

### What is still simplified

| Area | Limit | Details |
|---|---|---|
| Aircraft | The aerodynamic model applies to subsonic flight. Fuel use does not reduce the aircraft mass. All loads and fuel are on the centreline, so the model has no lateral imbalance. The 172S, trimmed slow at part throttle, rolls hands off: 7° in 20 s at 93 kt and throttle 0.61. The F4U-1D needs too little right rudder at low speed with full power. | [Flight model](sim/README.md), [F4U-1D limits](assets/aircraft/f4u/README.md#estimates-and-limits) |
| Weather | Wind is uniform. Clouds do not cause turbulence, icing, or precipitation. | [Air and aerodynamics](sim/README.md#air-and-aerodynamics), [sky and clouds](render/README.md#sky-and-clouds) |
| Water | Waves change reflected light on a flat surface. Sea level has no tide. | [Water and ground](render/README.md#water-and-ground), [terrain](assets/README.md#terrain-and-airports) |
| Terrain and airports | Data resolution varies by region. Runway starts cover the conterminous United States. | [Scene data](assets/README.md) |
| Ground covers | Gardens, asphalt, and concrete have samples 10 m apart. Only regional terrain has them. One mixture applies to all regions. | [Ground covers](ground/README.md#limits) |
| Landmarks | Survey gaps require estimates. Aircraft can pass through buildings and bridges. Bridge approaches are approximate. | [Landmark accuracy](assets/landmarks/README.md#bridges) |
| Roads | Roads follow the terrain slope. Most widths and markings use design rules. | [Road and railway limits](road/README.md) |
| Light | The sky, shadows, and night lights use approximations. | [Image limits](render/README.md) |
| Sound | The propeller, exhaust, and cabin use estimated parameters. | [Aircraft sound limits](sound/README.md) |
| Moving map | The chart tiles cover only the San Francisco Bay Area. FAA data covers the United States only. Only checkpoints on the San Francisco TAC have names. Narrow water is not shown. | [Moving map](chart/README.md) |
| Frame rate | The native program sets no display rate. A 90 Hz Steam Deck holds 90, 45, or 30 frames per second. | [Frame rate](render/README.md#frame-rate), [Deck guide](deck/README.txt) |
| Replay | A replay cannot repeat the tile arrival order or the device load. A few pixels and all frame times can differ. | [Session records](record/README.md#limits) |
| Build tools | Rust programs get the same maths results on each host. Python tools and Rust constants use the host C library. | [Hermetic maths](tools/rust/README.md#hermetic-maths) |
| Game elements | The SLAC Klystron Gallery is a fly-through tunnel, about 1.6 times the real section. Only the tunnel walls crash an aircraft. | [SLAC tunnel](landmark/tunnel/README.md) |

## Glossary

| Term | Meaning |
|---|---|
| Aircraft station | A position for a load, such as a seat or fuel tank. |
| Datum | A reference for positions or heights. |
| Geoid | A surface of equal gravity potential that approximates mean sea level. |
| Lidar | A survey method that measures distance with laser pulses. |
| Scene | A specified view of a flight at a given place and time. |
| Session record | The record of the inputs and the clock of one flight of the native program. A replay shows the flight again. |
| Tile | A unit of geographic data for part of the world. |

## Credits

Open **Credits** in the simulator for the data sources and their licences.
See the [credits guide](credits/README.md) for attribution, derived data, and sources with unresolved licence terms.

## Layout

| To find | Open |
|---|---|
| Flight dynamics, aircraft systems, and model tests | [Flight model](sim/), [flight tests](flightlab/), [aircraft data](assets/aircraft/README.md) |
| Controls, flight state, and instruments | [Controls](input/), [flight session](session/), [instruments](app/src/instruments.md) |
| Native program and Steam Deck installation | [Native guide](native/README.txt), [Steam Deck guide](deck/README.txt) |
| Remote actions on the Steam Deck | [Deck worker](deck/worker/README.md) |
| Remote actions on the Mac | [Mac worker](mac/worker/README.md) |
| Browser application and public site | [Application](app/), [web files](web/), [server](server/), [deployment guide](deploy/README.md) |
| Coordinate systems and elevation data | [Geodesy](geodesy/), [tile formats](terrain/), [tile generator](tiler/) |
| Gardens, asphalt, and concrete between buildings | [Ground covers](ground/README.md) |
| Airports, buildings, bridges, and roads | [Source assets](assets/), [survey tools](surveyor/), [landmark models](modeller/), [road tiles](paver/) |
| Sky, clouds, lights, and sound | [Sky](sky/), [clouds](clouds/), [lights](lights/), [sound](sound/) |
| Graphics and visual tests | [Scene](scene/), [renderer](render/), [gallery](gallery/), [performance data](perf/) |
| Pictures to compare with `main` | [Comparisons](comparisons/README.md) |
| Data sources and licences | [Source records](third_party/), [credits](credits/) |
| Development rules | [Contributor guide](CONTRIBUTING.md), [project rules](CLAUDE.md) |
