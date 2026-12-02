# Bay Area Costco inventory and scenery

Checked **2026-12-02** against Costco's live official warehouse locator:
<https://ecom-api.costco.com/core/warehouse-locator/v1/salesLocations.json?latitude=37.8&longitude=-122.2&limit=100>.
The response returned 100 nearest locations, including all 34 below and
out-of-region locations as far as southern California. The California directory
<https://www.costco.com/sitemaps/warehouses-by-state/CA> was cross-checked for
retail sites. The locator includes Business Centers absent from that directory.
`inventory.json` retains the location numbers, addresses, coordinates, type,
opening dates, source URLs, and source footprint versions needed to audit coverage.
It is an intentionally pinned factual inventory; builds never query live services.

| County | Retail | Business centers | Total |
|---|---:|---:|---:|
| Alameda | 6 | 1 | 7 |
| Contra Costa | 5 | 0 | 5 |
| Marin | 1 | 0 | 1 |
| Napa | 1 | 0 | 1 |
| San Francisco | 1 | 0 | 1 |
| San Mateo | 4 | 1 | 5 |
| Santa Clara | 8 | 1 | 9 |
| Solano | 3 | 0 | 3 |
| Sonoma | 2 | 0 | 2 |
| **Total** | **31** | **3** | **34** |

Newer sites include Newark #1660 (2023), Napa #1679 and Pleasanton #1341
(2024), Brentwood #1662 (2025), and relocated Vallejo #1684 (2026).
The three Business Centers are Hayward #823, South San Francisco #654 and
San Jose #848. There is no operating Oakland warehouse in the official result.
Tracy, Santa Cruz, Salinas and Ukiah are outside the nine counties and excluded.
Proposed Westgate/Prospect Road San Jose is absent from the operating directory
and is not included.

## Location inventory

| County | Warehouse | Address |
|---|---|---|
| Alameda | [Fremont #778](https://www.costco.com/warehouse-locations-778.html) | 43621 PACIFIC COMMONS BLVD, Fremont |
| Alameda | [Hayward #1061](https://www.costco.com/warehouse-locations-1061.html) | 28505 HESPERIAN BLVD, Hayward |
| Alameda | [Hayward Bus Ctr #823](https://www.costco.com/warehouse-locations-823.html) | 22330 HATHAWAY AVE, Hayward |
| Alameda | [Livermore #146](https://www.costco.com/warehouse-locations-146.html) | 2800 INDEPENDENCE DR, Livermore |
| Alameda | [Newark #1660](https://www.costco.com/warehouse-locations-1660.html) | 350 NEWPARK MALL, Newark |
| Alameda | [Pleasanton #1341](https://www.costco.com/warehouse-locations-1341.html) | 7200 JOHNSON DRIVE, Pleasanton |
| Alameda | [San Leandro #118](https://www.costco.com/warehouse-locations-118.html) | 1900 DAVIS ST, San Leandro |
| Contra Costa | [Antioch #1002](https://www.costco.com/warehouse-locations-1002.html) | 2201 VERNE ROBERTS CIR, Antioch |
| Contra Costa | [Brentwood CA #1662](https://www.costco.com/warehouse-locations-1662.html) | 5151 HEIDORN RANCH RD, Brentwood |
| Contra Costa | [Concord #663](https://www.costco.com/warehouse-locations-663.html) | 2400 MONUMENT BLVD, Concord |
| Contra Costa | [Danville #21](https://www.costco.com/warehouse-locations-21.html) | 3150 FOSTORIA WAY, Danville |
| Contra Costa | [Richmond CA #482](https://www.costco.com/warehouse-locations-482.html) | 4801 CENTRAL AVENUE, Richmond |
| Marin | [Novato #141](https://www.costco.com/warehouse-locations-141.html) | 300 VINTAGE WAY, Novato |
| Napa | [Napa #1679](https://www.costco.com/warehouse-locations-1679.html) | 280 RIVERSOUND WAY, Napa |
| San Francisco | [San Francisco #144](https://www.costco.com/warehouse-locations-144.html) | 450 10TH ST, San Francisco |
| San Mateo | [El Camino #475](https://www.costco.com/warehouse-locations-475.html) | 1600 EL CAMINO REAL, South San Francisco |
| San Mateo | [Foster City #147](https://www.costco.com/warehouse-locations-147.html) | 1001 METRO CENTER BLVD, Foster City |
| San Mateo | [Redwood City #1042](https://www.costco.com/warehouse-locations-1042.html) | 2300 MIDDLEFIELD RD, Redwood City |
| San Mateo | [S San Francisco #422](https://www.costco.com/warehouse-locations-422.html) | 451 S AIRPORT BLVD, South San Francisco |
| San Mateo | [S San Francisco Bus Ctr #654](https://www.costco.com/warehouse-locations-654.html) | 900 DUBUQUE AVE, South San Francisco |
| Santa Clara | [Almaden #470](https://www.costco.com/warehouse-locations-470.html) | 5301 ALMADEN EXPY, San Jose |
| Santa Clara | [Gilroy #760](https://www.costco.com/warehouse-locations-760.html) | 7251 CAMINO ARROYO, Gilroy |
| Santa Clara | [Great Oaks #1267](https://www.costco.com/warehouse-locations-1267.html) | 6898 RALEIGH ROAD, San Jose |
| Santa Clara | [Mountain View #143](https://www.costco.com/warehouse-locations-143.html) | 1000 N RENGSTORFF AVE, Mountain View |
| Santa Clara | [NE San Jose #1004](https://www.costco.com/warehouse-locations-1004.html) | 1709 AUTOMATION PKWY, San Jose |
| Santa Clara | [San Jose #148](https://www.costco.com/warehouse-locations-148.html) | 2201 SENTER RD, San Jose |
| Santa Clara | [San Jose Bus Ctr #848](https://www.costco.com/warehouse-locations-848.html) | 2376 S EVERGREEN LOOP, San Jose |
| Santa Clara | [Santa Clara #129](https://www.costco.com/warehouse-locations-129.html) | 1601 COLEMAN AVE, Santa Clara |
| Santa Clara | [Sunnyvale #423](https://www.costco.com/warehouse-locations-423.html) | 150 LAWRENCE STATION RD, Sunnyvale |
| Solano | [Fairfield #453](https://www.costco.com/warehouse-locations-453.html) | 5101 BUSINESS CENTER DR, Fairfield |
| Solano | [Vacaville #694](https://www.costco.com/warehouse-locations-694.html) | 1051 HUME WAY, Vacaville |
| Solano | [Vallejo #1684](https://www.costco.com/warehouse-locations-1684.html) | 860 ADMIRAL CALLAGHAN LANE, Vallejo |
| Sonoma | [Rohnert Park #659](https://www.costco.com/warehouse-locations-659.html) | 5901 REDWOOD DR, Rohnert Park |
| Sonoma | [Santa Rosa #41](https://www.costco.com/warehouse-locations-41.html) | 1900 SANTA ROSA AVE, Santa Rosa |

## Data and accuracy

33 outlines are from the OpenStreetMap map API, downloaded 2026-12-02,
matched using warehouse ref/address or the official locator and mapped shop point.
Each records its way ID, version and edit timestamp. They are **not generic
rectangles**: loading bays, tire-center annexes and the source orientations survive
all levels. The San Francisco warehouse retains its mapped parking roof treatment.

© OpenStreetMap contributors, **Open Database License 1.0**:
<https://www.openstreetmap.org/copyright>.
This JSON's OSM-derived geometry is an ODbL adapted database, available here
as the editable source; the downloaded map XML and third-party imagery are not
redistributed. OSM's normal few-metre plan uncertainty applies; these coordinates
are treated as WGS 84 under the existing scenery convention.

**Vallejo is provisional, not an as-built footprint verification.** OSM still
maps the new site as construction. Its outline was measured from factual site
geometry in California's Fairview EIR, Figure 2, PDF page 80:
<https://files.ceqanet.lci.ca.gov/90230-2/attachment/Kjx9IAKr2lx2bzN-zk0BOPEJAnwafai23zXwR5syHPZ6ipwjumdX3Ix-KPFJfLIsSbG1uLnOiK2UxkDM0>.
The plan was registered to OSM parcel way 121199345 using its NW, NE and SE
corners. It provides the orientation and irregular west-facing outline; the 2019
proposal predates later building changes. The approved permit BP22-01661 lists
157,672 square feet, whereas the earlier plan lists about 152,000 square feet.
No claim of final surveyed accuracy is made. Only factual measured coordinates
are included, not a copy of the architectural drawing or its artwork.
The actual opening and relocation are verified by Costco:
<https://www.costco.com/f/-/new-opening-vallejo> (November 6, 2026).
The original store at **198 Plaza Drive is closed** and receives no Costco model.
Costco's locator retained the original 1989 opening date; the inventory explicitly
corrects that field to the relocation date and explains it.

Only mapped height tags are treated as measurements. Other sites use an explicit
10.5 m representative warehouse height. Entrance positions use mapped entrances
where present, otherwise the facade nearest mapped surface parking. The facade
wordmark (slanted red COSTCO, blue WHOLESALE and three bars) and backing are illustrative identification, not a
survey of every site's sign installation. No logos are placed on roofs. Costco and its wordmark identify the real-world
Costco Wholesale Corporation; the sign uses authored vector strokes rather than
a downloaded logo image or font. Red and blue enamel finishes are shared across
all sites. The complete sign is retained through 2 m LOD and removed together
at 10 m, preventing individual letter rows from vanishing.

## Build, coverage and rendering

`costco.bzl` registers all 34 independently generated landmarks. The Rust
`surveyor_warehouses` build step converts geographic corners to an exact local
ECEF frame, reads the existing terrain, and embeds walls below its lowest corner.
It changes no road or terrain data. The existing `roofs` shell compiler reuses
compact LMK1 sweeps and sign-enamel materials. Fine detail is removed at 2 m and
10 m tolerances; each source boundary is retained at all flight distances.
The main building remains one continuous exterior outline rather than overlapping boxes.

Each landmark publishes footprint ownership into the regional generic-building
exclusion pipeline. Its coarsest mesh also suppresses intersecting Microsoft or
older OSM footprints through the existing geographic ownership test, including
where the pinned regional map predates a newer source ID.

`//assets/landmarks:costco_test` builds and decodes all 102 delivered meshes,
checks all nine county totals, three Business Center IDs, unique warehouse IDs,
Vallejo's relocated address/date, source ownership, every footprint corner at every
LOD, finite bounds, non-increasing triangle counts and download/triangle budgets.
`//assets/buildings:costco_test` also checks the final regional generic-building
database for retained OSM IDs or building centers underneath every warehouse.
Representative actual-renderer views are `//gallery:costco-richmond`,
`//gallery:costco-newark`, `//gallery:costco-business`, `//gallery:costco-vallejo`, and the close facade
check `//gallery:costco-logo`.

Refresh by fetching the official locator and comparing all regional addresses and
IDs (especially relocations), then downloading small OSM map windows at each site.
Retain source versions and check closed rings against official shop positions.
Replace Vallejo's provisional shape only when an appropriately licensed as-built
outline becomes available. Updating an address alone is insufficient: moving
warehouses must move the geometry and ownership too.
