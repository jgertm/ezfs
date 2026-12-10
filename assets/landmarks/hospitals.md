# Hospital campuses

A campus is a mapped area with the OpenStreetMap tag `amenity=hospital`.
The survey reads closed ways and multipolygons, including holes.
It uses the same regional footprints as the building layer.

## Selection

The survey assigns a building to a campus if the centroid of its footprint is inside the campus.
It adds the areas of the building outlines in a local WGS 84 tangent plane. It subtracts courtyards.
It excludes building parts from this sum because the parent outline contains them.
A campus qualifies at 40,000 m². The build uses this area rule across the regional extract.

## Shape

Mapped building parts replace their parent outline.
NOAA Digital Coast and USGS 3DEP supply roof samples.
The survey converts NAVD 88 elevations with GEOID18. It converts the NAD 83(2011) positions to the simulation frame.
The regional terrain sets the bottom of each wall.

The survey groups roof samples in four-metre cells. Each cell uses its median elevation.
The survey prefers returns in the building class. It can use single unassigned returns inside a footprint.
The USGS reader also accepts unassigned returns over mapped buildings.
Each roof needs three cells above the local terrain.
The regional layer retains buildings without a roof measurement where its own selection rules permit them.

Each roof edge uses the median of nearby cells inside the footprint.
An edge with fewer than three nearby cells uses the median of the whole footprint.
The two near levels also fit interior elevations on large, uneven roofs without courtyards.
These levels insert samples where a roof triangle misses the measured elevation by more than its tolerance.
Other roofs use triangles between the measured edges. Small ridges and roof equipment can disappear between samples.
The wall and roof finishes are estimates. The roof survey does not identify the facade material.

The four mesh levels have tolerances of 0.5, 2, 8, and 32 m.
The distant levels simplify the outlines and omit small wings. The last level keeps three large outlines.
Each measured outline has an ownership record for the regional building layer.

## Inspection

1. Build `//assets/landmarks:hospital_footprints` to inspect the campus names, bounds, and mapped outlines.
2. Build a campus survey to inspect its source tiles and measurements.
3. Run `//assets/landmarks:hospitals_test` to check the meshes against the map and the cost limits.
4. Run `//gallery:hospital_views` to draw the daytime views at 300 m and 5 km.

A footprint is the horizontal outline of a building, including its courtyards.
An eave is the edge where the roof meets a wall.
