# San Francisco vegetation

The survey corridor covers 37.755–37.805° N and 122.466–122.477° W.
It extends approximately 5.55 km from the Presidio through Golden Gate Park to the Sunset.

## Source data

The two San Francisco municipal sources use the Open Data Commons Public Domain Dedication and License 1.0.
The coordinates have no published WGS 84 realization or epoch.

| Input | Snapshot and use | SHA-256 of checked-in file |
|---|---|---|
| [San Francisco Public Works Street Tree Inventory](https://data.sfgov.org/resource/tkzw-k3nq.csv) | 3,857 records with planttype Tree in the closed corridor box, ordered by treeid. Fields are treeid, species, latitude, longitude, mapdbh in inches, and data_as_of (2026-09-30 through 2026-11-25). | f3c1c20988fd80aaf688f46a4576c08b43794d06816faa1856cf39b6f21eb06f |
| [San Francisco Planning Urban Tree Canopy](https://data.sfgov.org/resource/ni2e-vpbg.geojson) | Aerial canopy baseline prepared for the 2013 Urban Forest Plan. All 8,505 multipolygons intersecting the corridor, exported as GeoJSON CRS84 and compressed with gzip -n -9. | ed1954318f3adea7a4e06d2ddb0bc5f50ae575a263e201ab624611f2106ee56b |
| [GOGA San Mateo County and San Francisco Fine Scale Vegetation](https://www.arcgis.com/home/item.html?id=8ed77a3ec5f44f16adbb0b9058244674) | 2018 forest communities, NPS Southlands service layer 0. Envelope intersection, inSR/outSR 4326, ordered by OBJECTID. Fields OBJECTID, MAP_CLASS_, LIFEFORM_1, STAND_HT_M, SOURCE. All 164 stand-height values in this extract are missing. The publisher provides NPS use and warranty terms on the item page. | e4194b9b7051472b049f3fcebbbe3981d5cc181e6aeee99e44aeca9770919785 |
| OpenStreetMap | Existing Northern California snapshot of 2026-01-01, WGS 84, Open Database License 1.0. The sf_tree_map extract supplies individual trees and ground exclusions. | See third_party/openstreetmap/MODULE.bazel |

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
The shared seed makes placement repeatable. Near models include trunks. Far models combine crowns where their detail is too small to see.
The build writes the trees of each tile in the order of a Hilbert curve on the ground. Each run of 32 consecutive trees then stands close together, so the renderer culls shadow casters in small groups. Each group's bounds include the level's tolerance, because a shadow map can draw a coarser level than the view.

Regional ground vegetation uses land cover and habitat classes. Its appearance depends on source coverage and classification.
The regional street-tree model uses rates per kilometre of usable curb. See [street_density.json](street_density.json) for sample windows and rates.
Mapped exclusions protect roads, buildings, runways, and water. Unmapped medians, driveways, and individual beds can still contain inferred trees.
Residential validation streets agree more closely with inventory density than the selected arterial streets.
The corridor uses measured locations where available. Outside it, a plausible location does not establish the position of a real tree.

## Tiles

The build cuts all trees into tiles of 1/128 degree of latitude and longitude. A tile is approximately 870 m north to south.
Each tile is one landmark with three levels of detail. The page selects a level at the nearest point of the tile's box.
Small tiles thus let far trees use a coarse level. The renderer draws all tiles with the same tree mesh in one draw for each crown shape, so more tiles add no draws.
The renderer omits each group of 32 trees that is out of the picture.
It draws each tree of a group while the widest crown is three pixels wide or more. Farther away, it draws fewer trees of the group.
The remaining trees grow, so that the group covers the same area of the picture. [thin.rs](../../render/src/thin.rs) gives the rule.
The last trees shrink to nothing between 0.65 and 0.5 pixels. A crown 8 m wide thus disappears at approximately 9 km on a Steam Deck at full resolution.
`FAR_CROWN` in thin.rs and in [index.rs](../../landmark/src/index.rs) set this limit. The build fails if they differ.
It draws each remaining group with the coarsest of three crowns that differs from the finest by half a pixel or less.
The two coarser crowns have five sides and four sides, and no trunk. `Model::crowns` in [mesh.rs](../../landmark/src/mesh.rs) makes them, so the tile files do not contain them.
A coarser crown has the same mean area in the picture as the finest crown. The groups cast shadows with the crown of their level.
A tree with a crown less than eight pixels wide gets shadows without the solar penumbra. `FAR_PLANT` in [landmark.wgsl](../../render/shaders/landmark.wgsl) sets this limit.
The grid uses degrees, so tiles become narrower near the poles. `TILES` in [main.rs](../../landmark/vegetation/main.rs) sets the grid.
The corridor trees use one tile set for each band of species. The regional trees use one tile set for each crown form.

A crown takes the light of a round crown: its top faces the sky and its widest ring faces out. Its foot gets half of the sky's light, which is an estimate. `crown_facing` in [mesh.rs](../../landmark/src/mesh.rs) sets both as the page loads a tile.

## Check the flight

1. Use this address for the repeatable southbound pass.

```text
?aircraft=pc21&carried&lat=37.801&lon=-122.4715&heading=180&agl=90&pitch=-5&speed=125&date=2026-09-18&time=22:00&camera=cockpit&pixels=1280x800
```

2. Add `&vegetation=none` for the same flight without corridor vegetation.
3. Run `bazelisk test //assets/landmarks:sf_vegetation_test //noise:noise_test`.
4. Run `bazelisk test //gallery:sf_trees_view_test` to check the image.

A stationary view measures drawing cost. The moving flight also exercises streaming.
Wind, seasonal change, and individual crown heights have limited coverage.

## Additional sources

- [Feature service](https://services5.arcgis.com/tdQLEzq0fgVElWN3/ArcGIS/rest/services/san_mateo_fine_scale_veg_3_30_22/FeatureServer/0)
- [Survey and publisher terms](https://www.arcgis.com/home/item.html?id=c1d1ea74e5014dcba6331e8ce01e7d49)
- [© OpenStreetMap contributors](https://www.openstreetmap.org/copyright)
- [San Francisco Public Works Street Tree Inventory](https://data.sf.gov/City-Infrastructure/San-Francisco-Street-Tree-Inventory/tkzw-k3nq)
- [City of San José Street Trees inventory](https://geo.sanjoseca.gov/server/rest/services/OPN/OPN_OpenDataService/MapServer/510)
