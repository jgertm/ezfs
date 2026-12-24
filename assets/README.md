# Scene data

Bazel builds the scene data from the [source modules](../third_party/).
Use the targets below to inspect the output for a region or feature.

| Data | Build target | Test target |
|---|---|---|
| Terrain elevation | `//assets/terrain:terrain` | `//assets/terrain/...` |
| Ground colour | `//assets/land` | `//assets/land:land_test` |
| Roads | `//assets/roads:report` | `//assets/roads/...` |
| Bridges | `//assets/bridges:summaries` | `//assets/bridges/...` |
| Regional buildings | `//assets/buildings:report` | `//assets/buildings:buildings_test` |
| Surveyed landmarks | `//assets/landmarks:landmarks` | `//assets/landmarks/...` |
| Palo Alto airport pavement and buildings | `//assets/airports:kpao` | `//assets/airports/...` |
| [Moving map](../chart/README.md) chart tiles | `//assets/chart` | `//chart/...` |

Use `bazelisk build` with a build target. Use `bazelisk test` with a test target.

The [survey tools](../surveyor/) convert source features and measure them in lidar.
The [model generators](../modeller/) use the measurements to build meshes.
The [terrain builder](../tiler/) converts heights to the common reference frame before it makes tiles.
See the [datum conversions](../geodesy/README.md).

For aircraft geometry and performance data, see the [aircraft guide](aircraft/README.md).
For the limits of tree coverage, see the [vegetation guide](vegetation/README.md).

## Terrain and airports

The coastal tiles have no tide. Reservoir levels follow the survey.
Small waters can disappear between samples. A river outline can extend up a bank at low water.
Some tidal channels meet the sea at a different elevation. Narrow levees can disappear from the collision surface.
Global coverage uses coarser relief and separate lake data.

Runway starts cover the conterminous United States. Other regions require different datum grids or separate verification of the source datum.
Surveyed pavement follows the terrain. Lamps do not illuminate it.
At a distance, coverage in two-metre cells replaces individual markings. Thin paint can lose coverage at an edge.
A roof survey needs sufficient returns inside the footprint. Survey accuracy and ground samples limit the fit.
A large building with stepped roofs gets level terraces from the lidar survey. A terrace has one height. A terrace less than 2.5 m from a lower wall stands on that wall. The glass bands of a terminal have estimated heights. At night, all of the glass of the first storey above the ramp is lit. Above it, 5% is lit, as in an office.
See the [airport tests](airports/) for individual runways, roofs, paint, and pavement.

## Regional buildings

The [building target](buildings/BUILD.bazel) defines the coverage.
Heights can come from lidar, mapped heights, floor counts, obstacle records, or statistical estimates.
A footprint does not identify individual roof details, entrances, occupied windows, or actual materials.
Design rules thus place the skylights, equipment, and strips of different age on level roofs. They follow the walls of the building.
The default material distribution represents the Pacific census division. Its use outside that region limits accuracy.
Buildings and landmarks have no collision surfaces.
