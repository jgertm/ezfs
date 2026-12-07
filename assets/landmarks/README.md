# Landmark accuracy

Lidar measures visible surfaces. A gap in a survey needs a separate source or a geometric estimate.
The site tests in this directory identify the source and the allowed error for each measured feature.
Facade materials, occupied windows, weathering, and small fixtures usually use estimates.

## Structures and terrain

| Site | Limit visible in the simulator |
|---|---|
| NVIDIA and Meta | Roof glazing and office bays use representative dimensions. Tree crowns can combine several survey returns. Paths and species are approximate. |
| Shoreline Amphitheatre and Ames wind tunnel | The venue omits seats, rigging, and event lights. The inlet grille omits fine mesh and horizontal supports. |
| de Young Museum and California Academy of Sciences | The survey defines the roofs. The models omit individual perforations, panes, and some canopy detail. |
| Caltrain stations | Platforms use a straight grade. Canopies omit columns and wires. Lamps and interiors use representative values. The models omit trains and platform furniture. |
| Stanford Dish | The reflector stays at one measured tilt. The distant model replaces the open grid with a solid bowl. |
| Downtown Palo Alto | Floor bands, balcony edges, and window divisions repeat. The model groups small roof fittings. |
| Marin County Civic Center | The model repeats arcade bays. Spire height above the last lidar return uses the mapped height. Bridges, ornament, and landscaping have limited detail. |
| Ferry Building | The clock faces omit hands and numerals. Slips, passenger bridges, and boats use the regional scenery. |
| Candlestick Point | The survey cannot separate all pier piles. The shore omits riprap, individual planks, and trees. |
| Mount Diablo | The summit beacon uses an estimated pulse and vertical beam spread. The lookout omits small antennas, stairs, and rails. |
| Lick Observatory | Five domes remain closed. Shutter seams, roof divisions, and windows have limited detail. |
| Mount Umunhum | The tower omits individual sealed openings and restoration details. |
| Hoover Tower and SLAC | Carved ornament is unresolved. The western 285 m of the accelerator extend beyond the survey. |
| Hangar One | The model omits panel seams, window strips, and door tracks. The airfield supplies the night light. |
| Coit Tower | Flutes disappear with distance. The model omits entrance relief, glazing, the interior, and special-event light colours. |
| Sutro Tower | The antenna profiles follow the 2010 survey. Regular lattice panels replace unresolved members. The model omits small dishes and stays. |
| Palace of Fine Arts | Shafts and planters use representative dimensions. The model omits capitals, sculptures, and trees. Architectural light uses estimated reflected luminance. |
| Pillar Point and Mount Tamalpais | Neither dome has local lidar coverage. Pedestal dimensions use photographs. The regional terrain rounds cliffs and breakwaters at Pillar Point. |
| Alcatraz | The cellhouse repeats a roof section. The tank bottom and braces use estimates. The lighthouse uses an assumed pulse. The terrain rounds the cliffs. |
| Port of Oakland | Crane positions follow the survey. Frame proportions and unresolved rail gauges use typical dimensions. Container stacks represent plausible storage. They omit actual yard inventory. |
| Pier 80 | Dimensions from two crane types represent all four machines. The apron has one surface. The model omits ships, cables, and machinery detail. |
| Cow Palace | The hall cross-sections stay constant along the ridges. The model omits interior framing and individual fittings. |
| Transamerica Pyramid | Windows use a repeating pattern. A steady light represents the spire. The night scene omits special-event colours. |
| Salesforce Tower | The crown has steady luminance. The model omits individual sunshades, crown perforations, and the animated artwork. |
| Apple Park and KGO towers | The campus uses uniform floor heights and glazing. The antenna towers use regular bracing and estimated paint. |

## Bridges

| Crossing | Limit |
|---|---|
| Dumbarton road bridge | The survey omits the central 440 m. Interpolation can give a deck height error of 1.75 m. Most pier positions use design rules. |
| Dumbarton and Newark Slough rail bridges | Both swing spans stay open. The western trestle has incomplete lidar coverage. Cabins, submerged piles, and steel sections use estimates. |
| Richmond–San Rafael | Survey gaps require mirrored trusses and interpolated grades. The piers and steel sections omit local detail. |
| San Mateo–Hayward | The channel uses charted clearance and a local tide benchmark. The low trestle and girders use typical sections beyond the surveyed approaches. |
| San Francisco–Oakland Bay | The roadway crosses a lidar gap. Some towers and cables use measurements from their counterparts. The separate crossings use different source coverage. |
| Golden Gate | Towers use rectangular portal sections. One member represents each hanger pair. Side cables follow parabolas. The model omits fine trusses and the Fort Point arch. |

A regional bridge uses design rules for missing pier locations, girder depth, and section shape.
The road joins the terrain over the last 10 m of the deck.
OpenStreetMap has no coordinate epoch. The 2010 Dumbarton check treats NAD 83(NSRS2007) as NAD 83(2011).
That approximation can shift a position by a decimetre. Local clearance checks approximate mean sea level with EGM2008.

## Stadiums

Terrain cells include the banks around recessed fields. The model raises the field to clear those cells.
Banks can intersect lower stands. Stands have no individual spectators, live screens, or event lights.
The table gives the difference between the drawn field and the surveyed turf in metres.

| Venue | Height difference (m) |
|---|---:|
| Stanford | 5.11 |
| California Memorial | 5.22 |
| PayPal Park | 1.31 |
| CEFCU | 4.36 |
| Kezar | 3.61 |
| Oakland Coliseum | 2.50 |
| Oracle Park | 0.92 |
| Levi’s Stadium | 0.91 |

Unresolved rows use representative seat depths. CEFCU uses an estimated facade height and plaza level.
Oakland Arena omits entrances, stairs, and the court. Chase Center divides the entrance glass equally between its entrances.
The Oakland parking lots use the regional ground material. Oracle Park omits chalk and bases.
Levi’s Stadium omits open steel concourses. Its display housings follow the survey footprint.

## Source references

- [Architectural Record stadium design study](https://www.usmodernist.org/AR/AR-1931-01-06.pdf)
- [roof engineer](https://abbae.com/project/sap-center/)
- [Harbour photograph](https://www.shltrip.com/Devil_Slide_To_Half_Moon_Bay.html)
- [Coast Pilot 7, chapter 6, paragraph 285](https://nauticalcharts.noaa.gov/publications/coast-pilot/files/cp7/CPB7_C06_WEB.pdf#page=15)
- [Coastal Commission visual review, page 7](https://documents.coastal.ca.gov/reports/2008/5/F19a-5-2008.pdf#page=7)
- [Landscape photograph](https://gotbooks.miracosta.edu/gonp/3Dbayarea/html/MtTamalpais.htm)
- [PNNL’s bridge lighting measurements](https://www.pnnl.gov/main/publications/external/technical_reports/PNNL-21894.pdf)
- [Port inventory](https://www.portofoakland.com/wp-content/uploads/2025/07/FY-2026-Port-of-Oakland-Budget-Summary-Secured.pdf)
- [TraPac commissioning](https://www.portofoakland.com/port-of-oakland-and-trapac-celebrate-new-electric-cranes)
- [SSA yard lighting](https://www.awlighting.com/projects/ssa-marine)
