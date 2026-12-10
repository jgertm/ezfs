# Hospital campuses

The survey reads closed OpenStreetMap ways and multipolygons, including holes.
It uses the same regional footprints as the building layer.

## Selection

The survey reads areas with `amenity=hospital`, `healthcare=hospital`, or `building=hospital`.
It assigns a building to an area if its footprint centroid is inside the area.
It groups areas that have the same name and centers within 1 km.
Each source outline counts once in a group. The area excludes courtyards and building parts.
A named group qualifies for the coverage report at 5,000 m², a mapped height of 24 m, or seven mapped floors.
The output is `hospital_candidates.json`.
The installed survey tiles serve the ten area-tagged campuses with at least 40,000 m².
Other candidates use regional buildings until a roof source is selected.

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

The longest outline edge sets the direction of the roof grid.
Four adjacent 4 m cells with elevations within 1.5 m of each other support a level.
The lower fifth of the supported elevations locates the main roof. Nearby cells set its median elevation.
Higher cells must form a rectangle at least two cells wide in each direction.
Each terrace has a flat cap at its median elevation and vertical walls.
A footprint less than 6 m wide can rise up to 6 m above a wider roof within 8 m.
If there is no such roof, the same limit applies from ground level.
The survey omits small roof equipment. A sloping roof can appear as terraces.
The regional material rule selects the wall family from the mapped tags and measured height.
The wall uses a window finish with texture coordinates for its bays and floors.
The roof uses the membrane finish.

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
