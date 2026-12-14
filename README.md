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

The browser tests and the gallery use a remote GPU by default.
See the [build rules](CLAUDE.md#running) for worker access and the software renderer.
See the [browser tests](browser/README.md) for the smoke tests in Chrome and Firefox, and their limits.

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

- For image tests, clips, or GPU benchmarks, see the [gallery guide](gallery/README.md).
- For scene costs, device memory, and landmark budgets, see the [cost checks](gallery/README.md#costs).
- For the cost of a frame over the whole region, see the [cost map](costmap/README.md). For Deck timings, see the [timed Deck flights](deck/flights/README.md).
- For performance trends by commit, see the [performance data](perf/README.md).
- For the build queue and worker rules, see the [project rules](CLAUDE.md).
- For build profiles, see the [profile tools](tools/agents/README.md).
- For releases and telemetry, see the [deployment guide](deploy/README.md).
- To replay a flight of the native program, see the [session records](record/README.md).
- For the world seed and noise streams, see the [randomness guide](noise/README.md).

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
| Aircraft | The aerodynamic model applies to subsonic flight. Fuel use does not reduce the aircraft mass. All loads and fuel are on the centreline, so the model has no lateral imbalance. | [Flight model](sim/README.md) |
| Weather | Wind is uniform. Clouds do not cause turbulence, icing, or precipitation. | [Air and aerodynamics](sim/README.md#air-and-aerodynamics), [sky and clouds](render/README.md#sky-and-clouds) |
| Water | Waves change reflected light on a flat surface. Sea level has no tide. | [Water and ground](render/README.md#water-and-ground), [terrain](assets/README.md#terrain-and-airports) |
| Terrain and airports | Data resolution varies by region. Runway starts cover the conterminous United States. | [Scene data](assets/README.md) |
| Landmarks | Survey gaps require estimates. Aircraft can pass through buildings and bridges. | [Landmark accuracy](assets/landmarks/README.md) |
| Roads | Roads follow the terrain slope. Most widths and markings use design rules. Road traffic is flat and uses estimated volumes. | [Road and railway limits](road/README.md) |
| Light | The sky, shadows, and night lights use approximations. | [Image limits](render/README.md) |
| Sound | The propeller, exhaust, and cabin use estimated parameters. | [Aircraft sound limits](sound/README.md) |
| Moving map | The chart tiles cover only the San Francisco Bay Area. Airspace, airports, and VFR waypoints come from FAA data, which covers the United States only. Towns and roads come from the northern California OpenStreetMap extract. Only checkpoints on the San Francisco TAC have names. Water narrower than approximately 300 m, such as the Oakland estuary, is not shown. | [Moving map](chart/README.md) |
| Frame rate | The native program sets no display rate. On a 90 Hz Steam Deck, it holds 90, 45, or 30 frames per second. Set 60 Hz in Steam for 60. | [Frame rate](render/README.md#frame-rate), [Deck guide](deck/README.txt) |
| Replay | A replay of a session record cannot repeat the arrival order of tiles, the device temperature, or the load of other programs. A few pixels and all frame times can differ. | [Session records](record/README.md#limits) |
| Game elements | The SLAC Klystron Gallery is a fly-through tunnel, about 1.6 times the real section. Only the tunnel walls crash an aircraft. | [SLAC tunnel](landmark/tunnel/README.md) |

## Glossary

| Term | Meaning |
|---|---|
| Aircraft station | A position for a load, such as a seat or fuel tank. |
| Datum | A reference for positions or heights. |
| Geoid | A surface of equal gravity potential that approximates mean sea level. |
| Lidar | A survey method that measures distance with laser pulses. |
| Odometer | The distance that vehicles of one speed class move in simulation time, from a fixed epoch. |
| Route | A road that the build follows through its junctions. Each point of a route has a distance along it. |
| Scene | A specified view of a flight at a given place and time. |
| Session record | The record of the inputs and the clock of one flight of the native program. A replay shows the flight again. |
| Slot | An 8 m part of a lane that moves with the traffic. It holds one vehicle or none. |
| Super-slot | A group of slots that one pixel shows as one light. |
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
| Browser application and public site | [Application](app/), [web files](web/), [server](server/), [deployment guide](deploy/README.md) |
| Coordinate systems and elevation data | [Geodesy](geodesy/), [tile formats](terrain/), [tile generator](tiler/) |
| Airports, buildings, bridges, and roads | [Source assets](assets/), [survey tools](surveyor/), [landmark models](modeller/), [road tiles](paver/) |
| Sky, clouds, lights, and sound | [Sky](sky/), [clouds](clouds/), [lights](lights/), [sound](sound/) |
| Graphics and visual tests | [Scene](scene/), [renderer](render/), [gallery](gallery/), [performance data](perf/) |
| Data sources and licences | [Source records](third_party/), [credits](credits/) |
| Development rules | [Contributor guide](CONTRIBUTING.md), [project rules](CLAUDE.md) |
