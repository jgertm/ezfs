# San Francisco vegetation corridor

The prototype covers 37.755–37.805° N and 122.466–122.477° W, about 5.55 km north–south by 970 m east–west. The Richmond and Sunset street grids, Golden Gate Park and the Presidio share one build-time population.

## Reproducing the inputs

Snapshots were retrieved on 2026-12-02. Both municipal sources use the Open Data Commons Public Domain Dedication and License 1.0. Coordinates in the exports are geographic longitude and latitude in degrees. Neither municipal export specifies a WGS 84 realization or coordinate epoch.

| Input | Snapshot and use | SHA-256 of checked-in file |
|---|---|---|
| [San Francisco Public Works Street Tree Inventory](https://data.sfgov.org/resource/tkzw-k3nq.csv) | 3,857 records with planttype Tree in the closed corridor box, ordered by treeid. Fields are treeid, species, latitude, longitude, mapdbh in inches, and data_as_of (2026-09-30 through 2026-11-25). | f3c1c20988fd80aaf688f46a4576c08b43794d06816faa1856cf39b6f21eb06f |
| [San Francisco Planning Urban Tree Canopy](https://data.sfgov.org/resource/ni2e-vpbg.geojson) | Aerial canopy baseline prepared for the 2013 Urban Forest Plan. All 8,505 multipolygons intersecting the corridor, exported as GeoJSON CRS84 and compressed with gzip -n -9. | ed1954318f3adea7a4e06d2ddb0bc5f50ae575a263e201ab624611f2106ee56b |
| [GOGA San Mateo County and San Francisco Fine Scale Vegetation](https://www.arcgis.com/home/item.html?id=8ed77a3ec5f44f16adbb0b9058244674) | 2018 forest communities, NPS Southlands service layer 0. Envelope intersection, inSR/outSR 4326, ordered by OBJECTID. Fields OBJECTID, MAP_CLASS_, LIFEFORM_1, STAND_HT_M, SOURCE. All 164 stand-height values in this extract are missing. The publisher provides NPS use and warranty terms on the item page. | e4194b9b7051472b049f3fcebbbe3981d5cc181e6aeee99e44aeca9770919785 |
| OpenStreetMap | Existing Northern California snapshot of 2026-01-01, WGS 84, Open Database License 1.0. The sf_tree_map extract supplies individual trees and ground exclusions. | See third_party/openstreetmap/MODULE.bazel |

The regional vegetation map credits the Golden Gate National Parks Conservancy, Tukman Geospatial, Aerial Information Systems, National Park Service, Midpeninsula Regional Open Space District, County of San Mateo, San Francisco Public Utilities Commission, Peninsula Open Space Trust and San Mateo City/County Association of Governments.

## Placement and rendering

The canopy build scan-converts outlines and holes onto a 275 by 1,250 grid at 0.00004° intervals. Community polygons classify occupied pixels. A fixed noise stream selects candidates within that cover. Inventory trunks take priority, followed by OSM trunks, then canopy candidates. Inferred crowns keep 8 m from earlier trunks. Tree dimensions are estimates. Known species select the model family, with diameter controlling size where recorded. Trees lacking a mapped community or recognized species use the broadleaf model. The build samples root heights from the flight terrain and computes bounds from the transformed crown and trunk vertices.

Plane trees, yew pines and pears use different estimated height and spread proportions within the street-tree batches. Each root deterministically varies crown width, aspect ratio and tint. Redwoods taper to a spire, cypress and eucalyptus have offset shoulders, and the crown palette ranges from deep conifer green to silvery eucalyptus.

The landmark index streams ten broadleaf latitude bands and five species groups. Each level stores a shared prototype plus per-tree translation, rotation and scale. The near level includes trunks, the middle level retains the crown shoulders, and the far level uses six triangles per crown or dense stand patch. Inferred crowns in a 24 m cell merge when at least three occupy the cell and their estimated crown area reaches 45% of its area. Patch height preserves the highest crown. The runtime draws these with the existing instanced landmark and shadow passes. Tree shadows use the three nearest cascades, out to 900 m. Up to two tree batches can be in flight. A vegetation upload budget of 256 KiB per frame defers ready batches while terrain continues to stream.

## Flight checks

A reproducible PC-21 pass starts at the address below. At 125 m/s it crosses from the Presidio through the Richmond, Golden Gate Park and the Sunset in about 40 seconds. Append `&vegetation=none` for the same pass with corridor vegetation disabled. Both the native and web application parse these settings.

```text
?aircraft=pc21&carried&lat=37.801&lon=-122.4715&heading=180&agl=90&pitch=-5&speed=125&date=2026-09-18&time=22:00&camera=cockpit&pixels=1280x800
```

The benchmark address `/bench?set=sf-vegetation&steps=vegetation%3Dnone&sizes=screen&frames=300` compares fixed ground, pass and climb views in the browser at the window resolution.

The asset test checks transform equality across levels, duplicate roots, packed sizes, dimensions and triangle counts. The gallery tests capture an overhead view and a dusk silhouette and time matched 1280×800 low-pass views. The fixed benchmark view measures steady-state drawing. The moving route exercises streaming across band boundaries.

```sh
bazelisk test //assets/landmarks:sf_vegetation_test //noise:noise_test
bazelisk test //gallery:sf_trees_view_test
bazelisk test --config=bench //gallery:sf_vegetation_test
```

Wind, seasonality, lidar-derived crown heights and physical Deck calibration remain open. Road widths use OSM widths or lane counts where available. Missing widths use class defaults. Closed-way masks omit multipolygon-only outlines.

## Hardware measurement

On 2026-12-02 the dedicated GeForce RTX 3060 worker timed 120 settled frames per configuration of the Richmond low pass at 1280×800. Both configurations reported 406 MiB for the whole scene at the renderer's reporting precision.

| Time in ms | Vegetation on | Vegetation off |
|---|---:|---:|
| Median CPU | 10.10 | 8.30 |
| Median GPU | 6.45 | 5.34 |
| Median frame interval | 11.30 | 9.85 |
| p95 frame interval | 12.20 | 13.20 |
| Longest frame interval | 17.10 | 18.40 |

The median GPU cost was 1.11 ms in this view. This is one stationary PC-21 view on desktop hardware. Streaming bursts during a moving pass and physical Deck frame times still need measurement.

## Regional coverage

Outside the surveyed San Francisco corridor, the regional build uses the pinned Northern California OpenStreetMap extract. Individual `natural=tree` nodes retain mapped coordinates and use species or genus where available. Wood and forest polygons supply sparse, representative crowns with independent, repeatable positions and a varying number of trees per sampling cell. Polygon holes stay open. A park boundary alone supplies no evidence of canopy. Heights and forest trunk locations are estimates. Coverage varies with mapping density.

Trees are clipped to regional terrain and its water mask. Cells are 1/32 degree on a side, with local coordinates, separate model families, three detail levels, and at most 4,096 instances per batch. The original corridor keeps precedence. The same vegetation toggle and upload throttling apply to both populations.

## Ground vegetation

The build covers 37.0–38.125° N, 123.0625–121.6875° W. Inside San Mateo
County it uses the 2018 Fine Scale Vegetation Map, release 2022-03-30.
Elsewhere it uses explicit habitat tags in the same 2026-01-01 OpenStreetMap
snapshot as the regional trees. Coverage outside the county follows mapping
density. A park or waterway by itself contributes no habitat.

- Layer 0 of the San Mateo Fine Scale Vegetation Map supplies 35,006
  features. The pinned download `san_mateo_habitats.json.gz`, retrieved
  2026-12-03, has SHA-256
  `9d9aa7159f63a8dcdd1c4cda3797077394e3b3726a12b564d0f159e13d068b96`.
  Credits go to the Golden Gate National
  Parks Conservancy, Tukman Geospatial, Aerial Information Systems, National
  Park Service, Midpeninsula Regional Open Space District, County of San
  Mateo, San Francisco Public Utilities Commission, Peninsula Open Space
  Trust, and San Mateo City/County Association of Governments.
  [Feature service](https://services5.arcgis.com/tdQLEzq0fgVElWN3/ArcGIS/rest/services/san_mateo_fine_scale_veg_3_30_22/FeatureServer/0)
  · [Survey and publisher terms](https://www.arcgis.com/home/item.html?id=c1d1ea74e5014dcba6331e8ce01e7d49)
- The snapshot is an ordered ArcGIS `query` export in GeoJSON
  (`outSR=4326`, `geometryPrecision=5`, `maxAllowableOffset=0.00002`,
  `outFields=OBJECTID,LIFEFORM_18`, `orderByFields=OBJECTID`). The filter
  selects Shrub, Herbaceous, Tidal Wetland, Freshwater Herbaceous Wetland and
  Riparian Forest. The compact snapshot stores `[OBJECTID, class, polygons]`
  with class IDs 1 through 5 in that order, polygon rings in longitude,
  latitude order, and no feature metadata. Polygon holes are retained.
- OpenStreetMap contributes mapped scrub, meadow, grassland, specified marsh,
  swamp and reedbeds, plus managed grass and hedge lines. A planted median
  needs a mapped grass polygon or hedge and ground clear of the carriageways.
  Mudflats, tidal flats and salt ponds do not imply plants.
  [© OpenStreetMap contributors](https://www.openstreetmap.org/copyright)

`//assets/vegetation:habitats` scan-converts the polygons to an approximately
11 × 14 m WGS 84 grid. Survey classes take precedence over OSM in overlapping
habitat, and OSM woodland suppresses the OSM-only grass and shrub fallback.
Mapped pavement, buildings, industrial/commercial parcels, and roads mask
cover and near roots. Road widths use the road renderer's rules. Closed ways
supply developed footprints. The source resolution, incomplete mapping, and
closed-way mask leave small gaps and occasional imperfect clipping.

`//assets/land:bay_area` mixes class and seasonal reflectance into the
existing monthly land-color tiles, using the same coordinates on adjacent
tile edges. The detail tiles carry only RGB in the existing format.
`//assets/landmarks:ground_vegetation`
places selective jittered shrub masses, grass fans, low salt-marsh cover,
emergent reeds, riparian shrubs and mapped hedge segments. It samples the
flight terrain and drops roots in water. If the terrain treats a mapped
intertidal patch as water, that patch shows water. Clumps share instanced
meshes, have no shadow pass, and drop out at about two pixels of projected
width. Their sizes and spacing are estimates. Near grass geometry has a dry
palette year-round. The existing `vegetation=none` switch hides the meshes
while the baked ground colors stay visible.

```sh
bazelisk test -c opt --renderer=software //land:convert_test //assets/land:land_test
bazelisk test -c opt --renderer=software //gallery:habitat_view_test
```

### Coverage and local validation

The built raster covers about 1,463 km² after mapped road and development
exclusions, before the terrain's water material is applied. The resolved
near geometry has 1,075,752 clumps in 11,219 streamed batches.

| Habitat | Approximate raster area | Near clumps after terrain masking |
|---|---:|---:|
| Scrub / chaparral | 389 km² | 512,039 |
| Grassland / meadow | 825 km² | 258,146 |
| Salt marsh | 72 km² | 98,360 |
| Freshwater marsh / reedbed | 125 km² | 120,546 |
| Riparian | 32 km² | 38,206 |
| Managed grass | 20 km² | 2,561 |
| Mapped hedge | — | 45,894 |

The encoded meshes total 33.4 MiB, streamed as needed. Habitat color appears
in 2,121 land tiles. The whole regional land color set grows from 876 to
2,904 tiles and adds 29.3 MiB of encoded color data against the release
baseline. The landmark index adds 14.6 MiB uncompressed, or about 2.5 MiB
when measured with gzip. The gallery check isolates the clump draws over
the same baked colors, terrain, and trees.

The packed browser comparison passed at Montara, Bair Island and the
mapped San Francisco hedges. In the 640 × 400 hedge view, clumps added
3,920 triangles and one draw call. Both renders submitted 289,563
shadow triangles. These counts came from local SwiftShader rendering.

## Street-tree density outside the corridor

`street_density.json` records a one-time estimate from the [San Francisco Public Works Street Tree Inventory](https://data.sf.gov/City-Infrastructure/San-Francisco-Street-Tree-Inventory/tkzw-k3nq) and the [City of San José Street Trees inventory](https://geo.sanjoseca.gov/server/rest/services/OPN/OPN_OpenDataService/MapServer/510), fetched on 2026-12-03. Eight windows fit two rates per profile, one for residential and living streets and one for primary, secondary, tertiary and unclassified streets. Three windows were held out. Survey snapshots, counts and measured lengths are distinguished by sample in the data file. Raw municipal tree positions do not enter the tile build.

One kilometre of street with two usable sides contributes two curb kilometres. The survey estimate assigns street-side inventory points to the nearest plausible curb on the pinned OSM centreline geometry. It counts occupied sites, screens out identifiable medians, and clips curb length to the sample windows after a 7 m allowance near junctions and road ends. The pooled rates weight each window by its measured curb length. The build excludes whole areas, surveyed vacant stretches and median-side curb from the planting budget. It screens individual sites for footprints and pavement, allowing other sites on the same block to meet the target where space permits. A small set of San José stretches with at least three nearby vacant sites and no inventoried live tree within 25 m on the same way supplies observed bare curb. No-tree OSM records and gaps in inventory coverage supply no such evidence.

The SF profile targets 44 residential and 54 arterial trees per usable curb kilometre. It covers the city end of the peninsula. The San José profile targets 55 residential and 26 arterial trees per usable curb kilometre and is the regional fallback across the Bay Area between 37.0–38.65° N and 123.0–121.55° W. Regional arterial placement also requires a residential street within 160 m. The estimates reflect public street trees in the sampled neighborhoods. Transferring the San José rate is an approximation in the North and East Bay and in lower-density or newer districts. Inventory coverage, sidewalk remodeling and historical tree removals all contribute uncertainty.

For compact mesh files, the build rounds synthetic translations to 1/16 m, crown dimensions to 1/8 m and headings to one of 32 angles. Existing root transforms retain their precision. The build subtracts existing roots assigned to the local curb, keeps newly inferred trunks at least 6.5 m from existing and other inferred roots, and varies the target count, along-street spacing and offset from the paved edge deterministically. It places new roots before partitioning the existing regional streaming cells. Road offsets use the same California pavement width rules as the road tiles. The build excludes the surveyed corridor and a narrow edge buffer, and avoids mapped buildings, parking areas, woods, industrial sites, runways, water, and the interior of detected divided roads. Its exclusions are limited by OSM completeness, especially unmarked medians and building outlines tagged only as relations. Unmapped curb cuts and individual planting beds are beyond this model's resolution.

Held-out inventory and baked level-zero roots were assigned to curbs with the same matching rule. Counts below use the survey's geometric curb length on both runs, so an area with blocked planting sites shows up as a shortfall.

| Held-out curb | Surveyed trees/km | Baked trees/km |
|---|---:|---:|
| Market Street arterial | 58.0 | 24.7 |
| Outer Richmond residential | 44.4 | 41.0 |
| Outer Richmond arterial | 43.6 | 37.3 |
| Rose Garden residential | 42.9 | 38.3 |
| Rose Garden arterial | 39.3 | 19.6 |

The holdouts show better agreement on residential streets. Market Street and the Rose Garden arterials still have fewer trees than the inventories show. Pavement and building exclusions, approximate street widths and the pooled arterial rate contribute to the shortfall. The December 3 bake kept all 1,045,165 pre-existing regional transforms and added 2,495,581 street trees. Across all three levels the regional payload grew from 115.7 MB to 225.8 MB. The final uncached Bazel action took about 91 seconds on this machine, above the repository's 45-second action budget.
