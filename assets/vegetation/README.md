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
