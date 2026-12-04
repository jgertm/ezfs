# Highway billboards

The inventory in [billboards.bzl](billboards.bzl) covers eight US 101
sites from San Francisco's Alemany interchange to Snow Drive in south
San José. The sites are spaced along the corridor, with gaps through
the middle Peninsula and beyond either endpoint.

Positions and pavement checks use the simulator's pinned OpenStreetMap
extract (2026-01-01). Bearings are clockwise from true north and describe
the face normal. A second face, where present, is 180° from the listed
bearing. Heights to the bottom of the face, post details, and cabinet
depth are estimates unless specified below.

| Site | Position and dimensions | Face bearing |
| --- | --- | --- |
| Alemany, San Francisco | Midpoint and span of [OSM way 1164068270](https://www.openstreetmap.org/way/1164068270), matched to the 25 × 67 ft north-facing bulletin in the [operator sheet](https://cco.my.salesforce-sites.com/slickspdf?ids=169936&specsheet=0). | 015°, derived from the mapped face line and the published facing. One face. |
| Paul Avenue, San Francisco | [OSM node 13019253100](https://www.openstreetmap.org/node/13019253100). The 14 × 48 ft size is representative. | 350°/170°, from the mapped directions. |
| Terminal Court, South San Francisco | [OSM node 8925303975](https://www.openstreetmap.org/node/8925303975) agrees with the [city's project record](https://ceqanet.lci.ca.gov/2013062062). Uses the original 14 × 48 ft face and 70 ft total design envelope. The [2026 city filing](https://ceqanet.lci.ca.gov/2026100055) identifies the existing board and proposes its relocation. | 355°/175°, estimated from the local freeway tangent. |
| Shoreway Road, Belmont | [OSM node 10138146056](https://www.openstreetmap.org/node/10138146056), moved 4 m northeast to clear a path and frontage road. Uses the 14 × 48 ft panel in the [2023 operator sheet](https://storage.googleapis.com/midpeninsulawater-org/uploads/FC_Agenda_Packet_Nov30_2023C.pdf). | 139°/319°, estimated from the local freeway tangent and the published south-facing panel. |
| Holly Street, San Carlos | The [14 × 48 ft two-face listing](https://adsemble.com/digital-billboards-california-san-carlos-holly-st) gives a more precise pin than the 2023 operator sheet. Moved 4 m southeast to clear the Bransten Road edge. | 310°/130°, estimated to read toward the freeway approaches from the west shoulder. |
| Duane Avenue, Santa Clara | [OSM node 6970001747](https://www.openstreetmap.org/node/6970001747), moved 4 m northeast to clear the building corner. Uses a common 30 × 16 ft cabinet as an approximation of the [different front and rear face heights](https://adco-outdoor.com/billboard/16/). | 286°/106°, estimated from the local freeway tangent and the mapped west-facing side. |
| North Marburg Way, San José | The [65 × 16 ft operator pair](https://adco-outdoor.com/billboard/14/) shares a site. The inventory pin falls in North Marburg Way, so the post is set about 9 m northeast of it. The elevated face reaches over the frontage verge. | 150°/330°, estimated from the freeway approaches. |
| Snow Drive, San José | The [operator's pin and 31 × 16 ft face](https://adco-outdoor.com/billboard/11/) are used directly. | 340°, estimated from the nearby freeway tangent and the published north-facing panel. One face. |

Placement checks compare the cabinet footprint to mapped buildings and
the freeway and ramp widths, and each post to local streets. Estimated
cabinet clearance from the freeway or a ramp ranges from 1 m at Holly
Street to 27 m at Alemany. The two
largest frontage overhangs, Terminal Court and North Marburg Way, put
the lower edge about 17 m and 12 m above the post's grade respectively.
The build samples the shipped terrain under the panels and at each post.
Posts extend into the surface so a slope can meet the steelwork.

The ordinary landmark index draws and culls each sign individually.
Single-sided boards use a second mesh without rear rails when those
details become subpixel. Double-sided cabinets have one mesh. The
renderer keeps one shared sRGB texture and samples it on display faces
only. It is filtered with mipmaps at a distance and uses the
same daylight and shadows as the steelwork.

Replace [billboard.png](../../render/artwork/billboard.png) with an
RGB or RGBA sRGB PNG with power-of-two dimensions, then rebuild the
simulator. The opaque face uses RGB, with the full image mapped upright
across each display. The geometry and placement assets are independent
of the PNG.
