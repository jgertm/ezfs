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

Use `bazelisk build` with a build target. Use `bazelisk test` with a test target.

The [survey tools](../surveyor/) convert source features and measure them in lidar.
The [model generators](../modeller/) use the measurements to build meshes.
The [terrain builder](../tiler/) converts heights to the common reference frame before it makes tiles.
See the [datum conversions](../geodesy/README.md).

For aircraft geometry and performance data, see the [aircraft guide](aircraft/README.md).
For the limits of tree coverage, see the [vegetation guide](vegetation/README.md).
