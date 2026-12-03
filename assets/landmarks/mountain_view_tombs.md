# Millionaires’ Row, Mountain View Cemetery

The upper drive at Oakland’s Mountain View Cemetery has three new masonry
landmarks. From northwest to southeast they are Frederick Delger’s Gothic
chapel, Charles Crocker’s domed rotunda and Samuel Merritt’s stepped tomb.
They sit above the same bend in the drive and face downslope. Crocker’s dome
is the tallest feature in the group.

| Monument | Centre latitude, longitude | Entrance bearing | Model dimensions |
| --- | --- | ---: | --- |
| Frederick Delger | 37.834942, −122.238182 | 247° | 5.7 × 5.9 m plinth, 10.9 m to spire |
| Charles Crocker | 37.834763, −122.238092 | 234° | 13.6 m terrace diameter, 17.1 m to finial above terrace |
| Samuel Merritt | 37.834678, −122.237939 | 213° | 7.4 × 8.2 m plinth, 10.3 m to roof |

Bearings are clockwise from true north. Dimensions are flight-scale estimates
from mapped footprints, aerial imagery, and photographs. The plinth dimensions
exclude the approach steps. KQED reports Crocker at about 60 ft (18.3 m) tall.
The model reaches about 18–20 m from local grade to the finial, depending on
the side of the terrace. The Delger footprint is unnamed in the pinned map.
Its identification comes from matching the Gothic roof, the uphill neighbor
in the HALS photo, and the position northwest of the Crocker rotunda in
the aerial image.

| Source | What it establishes |
| --- | --- |
| [Mountain View Cemetery Association, Map and Guide to Historical Figures](https://s3.amazonaws.com/fh-content/release/Content/Media/PiedmontFuneralServicesandMountainViewCemetery/2015_MVC_Notables.pdf) | Merritt (#29) and Crocker (#30) on the upper drive. |
| [Mountain View Cemetery Association, Grounds Map](https://www.mountainviewcemetery.org/content/media/PiedmontFuneralServicesandMountainViewCemetery/map-grounds.pdf) | Plot boundaries, the shape of the drive, and the surrounding cemetery layout. |
| [Historic American Landscapes Survey CA-39](https://www.loc.gov/pictures/item/ca3670/), photo by Chris Pattillo | Delger and Crocker on the same terrace, with San Francisco Bay behind them. |
| [Central Pacific Railroad Photographic History Museum, photos by Bruce C. Cooper](https://cprr.org/Museum/Mt_View_Tombs.html) | Crocker’s engaged columns, drum and dome, circular retaining terrace, and the scale of Merritt beside it. |
| [KQED, photos by Martin do Nascimento](https://www.kqed.org/news/12106596/a-park-for-the-living-rest-for-the-dead-the-shared-space-of-mountain-view-cemetery) | Merritt’s stair, pale courses and bronze-green grille, and Crocker’s reported height. |
| [Eugene Zelenko, Delger family tomb photograph](https://commons.wikimedia.org/wiki/File:USA-Oakland-Mountain_View_Cemetery-Tomb_of_Delger_family-1.jpg) | Cross gables, octagonal lantern, corner pinnacles, and dark entry. |
| [Esri World Imagery](https://services.arcgisonline.com/ArcGIS/rest/services/World_Imagery/MapServer), and OpenStreetMap contributors ([Delger](https://www.openstreetmap.org/way/998050812), [Crocker](https://www.openstreetmap.org/way/476181318), [Merritt](https://www.openstreetmap.org/way/476181319)) | Approximate footprint scale, position and orientation relative to the downslope drive. OSM geometry comes from the existing pinned extract under ODbL 1.0. |

The models use the existing rough stone, concrete and weathered copper
finishes. Molding, carved detail, window recesses and terrace walls are
simplified, with the emphasis on the forms that read in a low pass. All
geometry is procedural. Source photographs and aerial imagery are visual
references.

## Terrain and scenery

The generator places level stone terraces over the finest built terrain and
samples the skirt perimeter below grade. Local relief beneath these three
terraces is about 1.3–2.4 m. The approaches step down toward the drive. Only
the three mapped tomb ways are claimed explicitly in building ownership.
Illustrative plot strips that cross a tomb platform or its approach stairs
are excluded. Colma has no named tomb geometry.

The cemetery’s existing three LODs retain a dome, a stepped roof and a spire.
The farther meshes use fewer drum facets and roof steps, and omit shallow
ornament. The platform outlines keep the same terrain contact at each LOD.

## Flyover checks

Use the same camera, date and time on release `dca10be0` and the integrated
scenery. The local native renderer can capture either pose with
`--headless --query '<query>' --size 1280x720 --picture <file>`.

| View | Latitude, longitude | AGL | Heading | Pitch |
| --- | --- | ---: | ---: | ---: |
| Close from the southwest | 37.83434, −122.23858 | 38 m | 36° | −9° |
| Oblique across the drive | 37.83505, −122.24008 | 85 m | 98° | −15° |

Use `?paused&bare&still&hide-aircraft&camera=cockpit&date=2026-06-15&time=21:00&clouds=SKC&marine=none`
with the view’s `lat`, `lon`, `agl`, `heading` and `pitch`.
`//assets/landmarks:cemeteries_test` checks the decoded geometry, grounds,
scale, footprint ownership, LODs and triangle budgets.

### Built mesh cost

The triangle totals below include the existing cemetery scenery. The byte
deltas are the encoded LMK sizes against the release build. The checked
building block at level 10, x 328, y 727 receives all three OSM ownership
IDs from the normal footprint resolver.

| LOD tolerance | Release triangles | Updated triangles | Added encoded bytes |
| ---: | ---: | ---: | ---: |
| 0.5 m | 28,049 | 30,415 | 29,936 |
| 2 m | 28,049 | 29,839 | 23,491 |
| 8 m | 23,961 | 24,617 | 9,135 |

The close and oblique captures use the same local headless Vulkan renderer
and base scenery. The updated capture substitutes the built landmark index
and the three cemetery meshes. These counts measure asset cost.
