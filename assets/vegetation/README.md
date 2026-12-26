# Vegetation

[regional.rs](../../landmark/vegetation/regional.rs) plants the trees of the terrain's box. It uses these sources, the most accurate first.

| Source | Trees |
|---|---|
| [Surveyed areas](#surveyed-areas) | Each tree at its measured place, with its measured height and crown. |
| The [San Francisco corridor](#the-corridor) | The street trees of the city's inventory, then mapped trees, then the crowns of a canopy map. |
| OpenStreetMap | Each mapped tree. `species`, `genus` or `leaf_type` gives its kind. |
| The street-tree model | Trees along the streets of towns. |
| [LANDFIRE](../../third_party/landfire/MODULE.bazel) 2025 | The woods, in cells of 30 m: the plant community, the cover and the height. |
| Garden trees | An estimated share of the cells of a town. |

## Kinds

[trees.rs](../../landmark/src/trees.rs) gives the kinds and their shapes. A kind has a height, a crown width, a foot of the crown, an outline and a colour.
[woods.json](woods.json) gives the mix of kinds of each LANDFIRE community. [planted.json](planted.json) gives the mix of gardens and streets for each climate.
Both mixes are estimates. Trees of one kind stand in groups, because three trees in four take the kind of their group.
Redwoods seed only near the redwood forests that LANDFIRE has. People plant them in all towns of a Mediterranean climate.
An OpenStreetMap wood in redwood country is a redwood forest, although LANDFIRE has scrub there after a fire.

Most trees of a wood are near the height that LANDFIRE gives. One conifer in twelve is an old tree that stands higher.
No tree stands on a road, a building, water, or a bridge approach. None stands in a stadium or on the yard of a port.
The map lacks some bare ground. [`unmapped.rs`](../../landmark/vegetation/unmapped.rs) reads it for paved landmarks, warehouses, and the ways in to a tunnel. A tree near the end of a runway stays below a slope of 1 in 20.

## Limits

- A place without LANDFIRE data has only mapped trees, street trees, and garden trees. LANDFIRE covers the United States.
- Only the box of the Bay Area has trees. The climates of `planted.json` cover the world by latitude, so they are coarse.
- Trees can stand on a closed airfield or on a new building that neither the map nor `unmapped.rs` has.
- The place of a garden tree is not the place of a real tree. The share of conifers is an estimate.
- A wood has a maximum of 57 trees on a hectare. A real young redwood forest has many more, narrower trees.
- The floor of a wood has points approximately 500 m apart. Its edge is not the edge of the trees.
- Orchards and vineyards have no trees.
- Trees have no seasons. An oak that loses its leaves always has them.

## The corridor

The survey corridor covers 37.755–37.805° N and 122.466–122.477° W.
It extends approximately 5.55 km from the Presidio through Golden Gate Park to the Sunset.
[corridor.rs](../../landmark/vegetation/corridor.rs) plants its trees.

## Source data

The two San Francisco municipal sources use the Open Data Commons Public Domain Dedication and License 1.0.
The coordinates have no published WGS 84 realization or epoch.

| Input | Snapshot and use | SHA-256 of checked-in file |
|---|---|---|
| [San Francisco Public Works Street Tree Inventory](https://data.sfgov.org/resource/tkzw-k3nq.csv) | 3,857 records with planttype Tree in the closed corridor box, ordered by treeid. Fields are treeid, species, latitude, longitude, mapdbh in inches, and data_as_of (2026-09-30 through 2026-11-25). | f3c1c20988fd80aaf688f46a4576c08b43794d06816faa1856cf39b6f21eb06f |
| [San Francisco Planning Urban Tree Canopy](https://data.sfgov.org/resource/ni2e-vpbg.geojson) | Aerial canopy baseline prepared for the 2013 Urban Forest Plan. All 8,505 multipolygons intersecting the corridor, exported as GeoJSON CRS84 and compressed with gzip -n -9. | ed1954318f3adea7a4e06d2ddb0bc5f50ae575a263e201ab624611f2106ee56b |
| [GOGA San Mateo County and San Francisco Fine Scale Vegetation](https://www.arcgis.com/home/item.html?id=8ed77a3ec5f44f16adbb0b9058244674) | 2018 forest communities, NPS Southlands service layer 0. Envelope intersection, inSR/outSR 4326, ordered by OBJECTID. Fields OBJECTID, MAP_CLASS_, LIFEFORM_1, STAND_HT_M, SOURCE. All 164 stand-height values in this extract are missing. The publisher provides NPS use and warranty terms on the item page. | e4194b9b7051472b049f3fcebbbe3981d5cc181e6aeee99e44aeca9770919785 |
| OpenStreetMap | Existing Northern California snapshot of 2026-01-01, WGS 84, Open Database License 1.0. It supplies individual trees, woods and ground exclusions. | See third_party/openstreetmap/MODULE.bazel |

The regional vegetation map credits the following organizations.

- the Golden Gate National Parks Conservancy
- Tukman Geospatial
- Aerial Information Systems
- National Park Service
- Midpeninsula Regional Open Space District
- County of San Mateo
- San Francisco Public Utilities Commission
- Peninsula Open Space Trust
- San Mateo City/County Association of Governments

## Placement

The build rasterizes the canopy outlines and holes. It uses the community polygons to classify covered cells.
Inventory trunks take priority, followed by mapped trees and inferred canopy positions.
Crown dimensions, colour, orientation, and species shape use estimates.
The shared seed makes placement repeatable.

Regional ground vegetation uses land cover and habitat classes. Its appearance depends on source coverage and classification.
The regional street-tree model uses rates per kilometre of usable curb. See [street_density.json](street_density.json) for sample windows and rates.
Mapped exclusions protect roads, buildings, runways, and water. Unmapped medians, driveways, and individual beds can still contain inferred trees.
Residential validation streets agree more closely with inventory density than the selected arterial streets.
The corridor uses measured locations where available. Outside it, a plausible location does not establish the position of a real tree.

## Surveyed areas

In a surveyed area, lidar gives each tree. The measured trees replace all estimated and mapped trees of that ground.
[areas.bzl](areas.bzl) lists the areas. Each area has a table in [areas/](areas/) with its ground and its rules for kinds.
[crowns.rs](../../surveyor/src/crowns.rs) describes the table and measures the crowns. The regional tiles then hold the measured trees with all others.

| Term | Meaning |
|---|---|
| Crown | The part of the canopy surface that falls away from one top. |
| Mask | The ground on which the measured trees replace all others. |
| Kind | The crown shape: palm, redwood, eucalyptus, conifer, live oak, broadleaf, cactus or agave. |
| Grain | The size of the plants against trees. It scales the lengths that the survey uses to find crowns. |
| Basis | How the build knows the kind: mapped, measured or estimated. |

To add an area, do these steps.

1. Write the table `areas/<name>.json`. Do not put ground in two areas. The build stops if a tree stands in the masks of two areas.
2. Add the area to `areas.bzl` with a map extract and lidar tiles that cover the ground.
3. Run `bazelisk build //assets/vegetation:<name>_trees`.

A mapped species has priority over the rules. The first rule that agrees with a crown gives its kind.
The rules cannot tell an oak from a different broad tree of the same height. Small trees below a larger crown are not visible to the survey.
The survey of the Stanford Arboretum is from 2020. OpenStreetMap has 153 palms near the axis of Palm Drive, and the survey finds 145 of them.
The Arizona Cactus Garden has approximately 500 plants in 58 beds. The survey shows 82 plants or groups of plants, because the others are too low.
There, height alone gives the kind. The model of a cactus is a clump of columns. The model of an agave is a rosette of blades, which also represents yuccas and aloes.
The nearest level of a palm shows its fronds. The other levels have a plain crown.
The ground below the trees has the satellite colour of the land, which has points approximately 500 m apart. It is thus browner than the dry grass between real trees.

## Tiles

The build cuts all trees into tiles of 1/64 degree of latitude and longitude. A tile is approximately 1.7 km north to south.
Each tile is one landmark with all its kinds, in two levels of detail. [trees.rs](../../landmark/src/trees.rs) gives the file format.
A tree of a wood takes one bit for its place, because it stands on a lattice that the noise disturbs.
The shapes are in the program, not in the files. The renderer draws all tiles with the same shapes.

A coarser level has a quarter of the trees of the finer level. They are the trees that the renderer still draws at that distance, so a change of level does not show.
Thirty-two trees that stand close together are a run. The renderer omits a run that is out of the picture.
It draws all trees of a run while the widest crown is `NEAR_CROWN` pixels wide or more. In a closed wood the limit is `CLOSED_CROWN`.
Farther away, it draws fewer trees, and the remaining trees grow wider. [thin.rs](../../render/src/thin.rs) gives the rule.
No tree grows taller. A tree grows to 2.2 times its width at most, and in a closed wood to 1.6 times.
The last trees shrink to nothing between 2.4 and 1.5 pixels, and in a closed wood between 6 and 3 pixels.
The pixels are those of the detail that [scale.rs](../../render/src/scale.rs) selects, so a slow GPU draws fewer trees. A tree that is not drawn casts no shadow.
The limits in thin.rs and in [index.rs](../../landmark/src/index.rs) must agree. The build fails if they differ.

Beyond its last trees, a closed wood is the ground alone. Where the colour of the land is dark and green, [terrain.wgsl](../../render/shaders/terrain.wgsl) draws the lumps of a canopy.
The lumps are 14 m apart, and they are lighter on the side of the Sun. The [colour of the land](../land/BUILD.bazel) has the floor of the woods in it. [floor.rs](../../landmark/vegetation/floor.rs) measures it from LANDFIRE.

Each kind has three shapes, and a conifer has a fourth, which is one cone. The renderer uses the coarsest that differs from the finest by half a pixel or less.
The coarser shapes have no trunk. Their crowns have the same mean area in the picture as the finest crown.
A shadow uses the coarsest shape that differs by four texels of the shadow map or less.
Farther than 150 m from the camera, only the larger half of the trees casts a shadow, and in a closed wood the largest quarter. They are always the same trees, so no shadow comes or goes. `SPARSE` in [gpu.rs](../../render/src/gpu.rs) sets this number.
A tree with a crown less than 16 pixels wide gets shadows without the solar penumbra. `HARD_PLANT` in [landmark.wgsl](../../render/shaders/landmark.wgsl) sets this limit.
A run of trees less than 8 pixels wide gets its light at the corners of the triangles, not at each pixel. `FAR_PLANT` in [gpu.rs](../../render/src/gpu.rs) sets this limit.

A crown 16 pixels wide or more is in the solid pass, with one sample for each pixel. The renderer draws it before the ground, so it does not shade the ground behind it.
The full tree has the distance of its middle there. Each outline is thus a jump in distance, which the edge pass smooths. The trunk keeps four samples. `PLANT_PIXELS` in [gpu.rs](../../render/src/gpu.rs) sets this limit.
A crown 32 pixels wide or more gets a finer shape from [foliage.rs](../../render/src/foliage.rs). A broad tree gets lumps. A redwood, a fir or a cedar gets layers of branches that droop.
Palms, cacti and agaves have their fronds and blades in the finest shape.

The grid uses degrees, so tiles become narrower near the poles.

## Check the flight

1. Use this address for the repeatable southbound pass.

```text
?aircraft=pc21&carried&lat=37.801&lon=-122.4715&heading=180&agl=90&pitch=-5&speed=125&date=2026-09-18&time=22:00&camera=cockpit&pixels=1280x800
```

2. Add `&vegetation=none` for the same flight without vegetation.
3. Run `bazelisk test //assets/landmarks:regional_trees_test //landmark/vegetation:regional_test`.
4. Run `bazelisk test --config=rbe //gallery:trees_palo_alto_view_test` to draw a town. `TREES_VIEWS` in [gallery/BUILD.bazel](../../gallery/BUILD.bazel) lists the views.

A stationary view measures drawing cost. The moving flight also exercises streaming.

## Additional sources

- [Feature service](https://services5.arcgis.com/tdQLEzq0fgVElWN3/ArcGIS/rest/services/san_mateo_fine_scale_veg_3_30_22/FeatureServer/0)
- [Survey and publisher terms](https://www.arcgis.com/home/item.html?id=c1d1ea74e5014dcba6331e8ce01e7d49)
- [© OpenStreetMap contributors](https://www.openstreetmap.org/copyright)
- [San Francisco Public Works Street Tree Inventory](https://data.sf.gov/City-Infrastructure/San-Francisco-Street-Tree-Inventory/tkzw-k3nq)
- [City of San José Street Trees inventory](https://geo.sanjoseca.gov/server/rest/services/OPN/OPN_OpenDataService/MapServer/510)
