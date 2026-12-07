# Mountain View Cemetery

Three masonry monuments face downslope on Millionaires’ Row in Oakland.
Their centres, entrance bearings, and dimensions come from mapped footprints, aerial images, and photographs.
Bearings use true north. Plinth dimensions exclude the steps.

| Monument | Centre latitude, longitude | Entrance bearing | Model dimensions |
| --- | --- | ---: | --- |
| Frederick Delger | 37.834942, −122.238182 | 247° | 5.7 × 5.9 m plinth, 10.9 m to spire |
| Charles Crocker | 37.834763, −122.238092 | 234° | 13.6 m terrace diameter, 17.1 m to finial above terrace |
| Samuel Merritt | 37.834678, −122.237939 | 213° | 7.4 × 8.2 m plinth, 10.3 m to roof |

The Delger chapel has cross gables and an octagonal lantern. Its mapped footprint has no name.
The Crocker rotunda has a dome on a circular terrace. The Merritt tomb has a stepped roof and bronze-green grille.
Local terrain varies beneath each terrace. The model extends the skirt below ground.
The model simplifies carvings, mouldings, recesses, and walls. It uses procedural geometry and shares the regional stone and copper materials.

| Source | What it establishes |
| --- | --- |
| [Mountain View Cemetery Association, Map and Guide to Historical Figures](https://s3.amazonaws.com/fh-content/release/Content/Media/PiedmontFuneralServicesandMountainViewCemetery/2015_MVC_Notables.pdf) | Merritt (#29) and Crocker (#30) on the upper drive. |
| [Mountain View Cemetery Association, Grounds Map](https://www.mountainviewcemetery.org/content/media/PiedmontFuneralServicesandMountainViewCemetery/map-grounds.pdf) | Plot boundaries, the shape of the drive, and the surrounding cemetery layout. |
| [Historic American Landscapes Survey CA-39](https://www.loc.gov/pictures/item/ca3670/), photo by Chris Pattillo | Delger and Crocker on the same terrace, with San Francisco Bay behind them. |
| [Central Pacific Railroad Photographic History Museum, photos by Bruce C. Cooper](https://cprr.org/Museum/Mt_View_Tombs.html) | Crocker’s engaged columns, drum and dome, circular retaining terrace, and the scale of Merritt beside it. |
| [KQED, photos by Martin do Nascimento](https://www.kqed.org/news/12106596/a-park-for-the-living-rest-for-the-dead-the-shared-space-of-mountain-view-cemetery) | Merritt’s stair, pale courses and bronze-green grille, and Crocker’s reported height. |
| [Eugene Zelenko, Delger family tomb photograph](https://commons.wikimedia.org/wiki/File:USA-Oakland-Mountain_View_Cemetery-Tomb_of_Delger_family-1.jpg) | Cross gables, octagonal lantern, corner pinnacles, and dark entry. |
| [Esri World Imagery](https://services.arcgisonline.com/ArcGIS/rest/services/World_Imagery/MapServer), and OpenStreetMap contributors ([Delger](https://www.openstreetmap.org/way/998050812), [Crocker](https://www.openstreetmap.org/way/476181318), [Merritt](https://www.openstreetmap.org/way/476181319)) | Approximate footprint scale, position and orientation relative to the downslope drive. OSM geometry comes from the existing pinned extract under ODbL 1.0. |

Run `bazelisk test //assets/landmarks:cemeteries_test` to check placement and geometry.
Build `//gallery:mountain-view-cemetery` to inspect the group from the air.
