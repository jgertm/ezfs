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
The installed models include the area-tagged campuses with at least 40,000 m² and the seven named candidates in `hospital_extensions.json`.
Each installed campus has its own group of survey nodes. Other candidates use regional buildings.

## Shape

Mapped parts set the outlines of their own roofs. A parent that the parts cover needs no second roof. A partially covered parent also supplies a roof for its uncovered area.
USGS 3DEP supplies Entwine Point Tiles (EPT). Each input node intersects a mapped campus building.
The build reuses a shared node across campuses. At Parnassus it also reads the pinned 2010 Golden Gate tile.
NADCON5 shifts the horizontal positions in that tile from NSRS2007 to NAD 83(2011).
The survey converts NAVD 88 elevations with GEOID18. It converts the NAD 83(2011) positions to the simulation frame.
The regional terrain sets the bottom of each wall.

The survey groups roof samples in four-metre cells. Each cell uses its median elevation.
The survey prefers returns in the building class. It can use single unassigned returns inside a footprint.
Where the 2023 and 2010 surveys overlap, a cell uses the 2023 returns.
A roof measurement needs three cells above the local terrain. Where the cells are insufficient, the survey uses the mapped height, the mapped floor count, or a matching Microsoft height, in that order. Each such outline has one flat roof. The minimum roof height is one regional storey.

The longest outline edge sets the direction of the roof grid.
Four adjacent 4 m cells with elevations within 1.5 m of each other support a level.
The lower fifth of the supported elevations locates the main roof. Nearby cells set its median elevation.
Within the footprint, an empty cell takes the nearest supported level. Connected cells at one level form a polygon. The survey simplifies its boundary, aligns its edges with nearby mapped walls, and clips it to the footprint and its courtyards. A terrace must stand at least one storey above the main roof.
Each terrace has a flat cap at its median elevation and vertical walls.
A footprint less than 6 m wide can rise up to 6 m above a wider roof within 8 m.
If there is no such roof, the same limit applies from ground level.
A pitch needs at least 16 measured cells across a run of 10 m or more. The survey fits a plane or two planes with a common ridge. At least 90 percent of the cells must agree within 0.65 m. Each fifth of the run must have support. Use the median height for a roof that meets these conditions. Each deck is horizontal. Each wall is vertical. Divide other measured regions into rectangles along the main wall directions before clipping them to the footprint.
The regional material rule selects the wall family from the mapped tags and measured height.
The wall uses a window finish with texture coordinates for its bays and floors.
The regional roof rule selects the finish from the roof tags, use, size and position. Walls without a mapped material use concrete or glass. A brick finish requires a mapped brick wall. A mapped parking structure has concrete walls and a flat concrete deck.

The four mesh levels have tolerances of 0.5, 2, 8, and 32 m.
The distant levels simplify the outlines and omit small wings. The last level keeps three large outlines. It also keeps the largest qualifying raised volume on those outlines.
Each measured outline has an ownership record for the regional building layer.

## Inspection

1. Build `//assets/landmarks:hospital_footprints` to inspect the campus names, bounds, and mapped outlines.
2. Build a campus survey to inspect its source tiles and measurements.
3. Run `//assets/landmarks:hospitals_test` to check the meshes against the map and the cost limits.
4. Run `//gallery:hospital_views` to draw the daytime views at 300 m and 5 km.

A footprint is the horizontal outline of a building, including its courtyards.
An eave is the edge where the roof meets a wall.

A parking deck can have a raised concrete enclosure. Its roof must stand at least 3.1 m above the deck and meet the same width and sample requirements as a terrace.

## Roof height checks

The survey reports the roof elevation in NAVD 88. It converts the roof point from WGS 84 to NAD 83(2011) and subtracts GEOID18. The model also reports height above the lowest, mean, and highest ground along the mapped rings. The mean weights each edge by length.

* At Vallejo, FAA obstacle 06-038716 gives 47 ft above ground and 82 ft above sea level. The test allows 3 m for each comparison.
* At Parnassus, the pinned FAA file has no building position in the mapped outline. The largest overlapping city footprint, ID 201006.0000390, gives a peak first-return elevation of 194.04 m NAVD 88. The test allows 5 m between a peak return and a supported roof terrace. [San Francisco building footprint record](https://data.sfgov.org/resource/ynuv-fyni.json?sf16_bldgid=201006.0000390)
* At 300 Pasteur Drive, the city gives an approximate height of 50 ft for the original hospital complex. This height excludes roof equipment. Twelve evenly spaced samples along the outer ring give a mean ground elevation of 26.365 m NAVD 88. The samples start at the first mapped vertex and use the USGS one-metre DEM of March 2020. The test compares the main roof to 41.61 m and allows 3 m for the approximate grade and the roof level. [City project description](https://www.paloalto.gov/files/assets/public/v/1/planning-amp-development-services/file-migration/development-projects/sumc/stanford-deir.pdf#page=161) · [USGS ground elevation service](https://epqs.nationalmap.gov/v1/json?x=-122.1762174&y=37.4341149&wkid=4326&units=Meters&includeDate=true)
* At 500 Pasteur Drive, the west rooftop reference is 244 ft MSL. The test allows 3 m for differences between the roof surface and its fitted level. FAA obstacle 06-038281 on this building is 269 ft MSL. The test allows the obstacle to stand up to 10 m above the roof. The original hospital at 300 Pasteur Drive has a separate footprint. [Caltrans roof elevations](https://heliplates.dot.ca.gov/pdfs/Stanford_Hospital_HP.pdf) · [Stanford building identification](https://med.stanford.edu/news/insights/2019/11/the-new-stanford-hospital-welcomes-its-first-patients.html)

Each mapped height tag gives a secondary comparison. Buildings with a surveyed or published control use that control for the test. The remaining mapped heights retain the 6 m campus median error limit.
