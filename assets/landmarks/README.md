# Landmark accuracy

Lidar measures visible surfaces. A gap in a survey needs a separate source or a geometric estimate.
The site tests in this directory identify the source and the allowed error for each measured feature.
Facade materials, occupied windows, weathering, and small fixtures usually use estimates.

## Cost budget

The build of the landmark list checks the cost of each landmark. A landmark above its budget stops the build.
The error gives the landmark name, the measure, and the budget.

The budget limits these measures:

- Triangles in each level of detail
- Draws in view: one for the mesh, one for each pavement chunk, and one for the far field
- Bytes in the largest level, mesh and pavement together
- Lights

The [budget source](../../landmark/src/budget.rs) gives the limits, each exception, and its reason.
Four airports, Naval Air Station Alameda and the region tree tiles have exceptions. Make a new landmark cheaper before you add an exception.

## Structures and terrain

| Site | Limit visible in the simulator |
|---|---|
| NVIDIA | Roof glazing and office bays use representative dimensions. |
| Googleplex | The model includes buildings 40 through 43. The map gives the solar arrays. Each office has a level deck. The paths, windows and lamps have estimated widths or positions. |
| Google Charleston East | The roof follows the lidar samples on each side of the upper windows. The panel size, joints and glass colour are estimates. |
| Google Bay View | The model includes two offices and the event centre. The model omits the low structures in the plaza. The regional map supplies the ponds. |
| Google Caribbean | The survey shows the terraces before final completion. The paths have estimated positions. One crown can represent several plants. The model omits handrails. |
| Meta | The model groups small skylights and equipment on level decks. Column positions, glazing, ramps, lamps and roof slopes use estimates. One crown can represent several trees. The Classic Campus has the historic thumb sign. Photographs give the wall colours but each panel has an estimated position. The model omits cars, the underground passage and interiors. |
| Shoreline Amphitheatre | The venue omits seats, rigging, and event lights. |
| Ames wind tunnel | The frames outside the walls have a regular spacing and one bracing pattern. Window positions and finishes come from photographs. The crane stays where the survey saw it. The inlet omits the fine mesh and the horizontal supports. The test section doors stay closed. The model omits stairs, pipes, and the electrical yard. |
| de Young Museum and California Academy of Sciences | The survey defines the roofs. The models omit individual perforations, panes, and some canopy detail. |
| Caltrain stations | Platforms use a straight grade. Canopies omit columns and wires. Lamps and interiors use representative values. The models omit trains and platform furniture. |
| Stanford Dish | The reflector stays at one measured tilt. The distant model replaces the open grid with a solid bowl. |
| Downtown Palo Alto | Floor bands, balcony edges, and window divisions repeat. The model groups small roof fittings. |
| San Francisco Civic Center | City Hall has two light courts and a dome with a colonnade. Steady lamps on the main facades and the dome cornices use representative positions and output. The copper panels have gilt ribs. The office wing has a rusticated base, arched bays and an attic. The plaza pavement follows mapped paths around the lawns. |
| Civic Center performance halls, museum, and library | The Opera House and Veterans Building have paired columns. Level roof regions have one height and vertical sides. The raised roofs on Davies Hall and the auditorium follow radial sections of the lidar survey. Facade glass and stone use representative finishes. The regional vegetation model supplies the trees. |
| Marin County Civic Center | The model repeats arcade bays. Spire height above the last lidar return uses the mapped height. Bridges, ornament, and landscaping have limited detail. |
| Ferry Building | The clock faces omit hands and numerals. Slips, passenger bridges, and boats use the regional scenery. |
| Candlestick Point | The survey cannot separate all pier piles. The shore omits riprap, individual planks, and trees. |
| Mount Diablo | The summit beacon uses an estimated pulse and vertical beam spread. The lookout omits small antennas, stairs, and rails. |
| Lick Observatory | Five domes remain closed. Shutter seams, roof divisions, and windows have limited detail. |
| Mount Umunhum | The tower omits individual sealed openings and restoration details. |
| Stanford Main Quad | The survey gives each roof, each gate and most piers. Hidden piers follow the measured spacing. Windows repeat, and the model omits carved ornament and the inscriptions. The beds of the inner court are flat. |
| Stanford Memorial Church | The mosaic is a set of plain fields with its mean colours. It does not show the figures. Window positions on the sides and the back use estimates. The night light uses an estimated output. |
| Hoover Tower | The model omits the carved ornament and the bells. The top 2 m of the finial use the published height. The night light uses an estimated output. |
| Stanford Mausoleum | The survey gives the roof, the podium, the steps and the sphinxes. Photographs give the columns and the door. The model omits the carving and the inscription. All four sphinxes have one shape. |
| Green Library, Bing Wing | The survey gives the roofs. Photographs give the west front. Window positions on the other sides use estimates. The newer east wing uses the regional model. |
| Memorial Auditorium | The survey gives the roofs. Photographs give the portal. The windows of the wings use estimates. The fountain uses the regional model. |
| Encina Hall and Encina Commons | Photographs give the porch and the rows of windows on the north front. Other windows repeat these rows. |
| Old Union | The model includes the cloister, the Clubhouse and the Nitery. Photographs give the front and the tops of the towers. The carved ornament and the belfry urns are absent. |
| Cantor Arts Center | Photographs give the portico. The model omits the statues, the inscription and the mosaics. Window positions on the wings use estimates. |
| Bing Concert Hall | An ellipse fits the drum within 0.6 m. The survey gives the height of its rim. The columns of the low roof are absent. |
| Huang Engineering Center | Photographs give the openings of the pavilion. The model has one level of ground on each side. It omits the railings and the stairs to the lower court. |
| SLAC | The western 285 m of the accelerator extend beyond the survey. The Klystron Gallery is a fly-through tunnel, a game element ([SLAC tunnel](../../landmark/tunnel/README.md)). |
| Hangar One | The survey gives the shape. The walls and the roof have the silver cladding of 2025. Photographs give the height of each window band. The doors stay closed, and the model omits their tracks. From a distance, some door ribs show faint dark dashes. The airfield supplies the night light. |
| Coit Tower | Flutes disappear with distance. The model omits entrance relief, glazing, the interior, and special-event light colours. |
| Sutro Tower | The antenna profiles follow the 2010 survey. Regular lattice panels replace unresolved members. The model omits small dishes and stays. |
| Palace of Fine Arts | Shafts and planters use representative dimensions. The model omits capitals, sculptures, and trees. Architectural light uses estimated reflected luminance. |
| Pillar Point and Mount Tamalpais | Neither dome has local lidar coverage. Pedestal dimensions use photographs. The regional terrain rounds cliffs and breakwaters at Pillar Point. |
| Alcatraz | The cellhouse repeats a roof section. The tank bottom and braces use estimates. The lighthouse uses an assumed pulse. The terrain rounds the cliffs. |
| Port of Oakland | Crane positions follow the survey. Frame proportions and unresolved rail gauges use typical dimensions. Container stacks represent plausible storage. They omit actual yard inventory. |
| Pier 80 | Dimensions from two crane types represent all four machines. The apron has one surface. The model omits ships, cables, and machinery detail. |
| Naval Air Station Alameda | The survey gives the hangars, the control tower, the air terminal, the piers and the closed runways. Window courses repeat. The paint follows the brightness of the lidar returns, so worn marks have gaps. The terrain keeps an earth bank around each pier. The model omits the Ready Reserve ships. The regional map supplies the other base buildings. |
| USS Hornet | The survey gives the flight deck, the island, the mast, the radars and the parked aircraft. The hull below the deck uses published dimensions and an estimated shape. Each aircraft is its outline from above. The model omits the walkways, gun mounts, brows and mooring lines. |
| Cow Palace | The hall cross-sections stay constant along the ridges. The model omits interior framing and individual fittings. |
| Transamerica Pyramid | Windows use a repeating pattern. A steady light represents the spire. The night scene omits special-event colours. |
| San Francisco Financial District | One mesh contains 37 towers and the One Market Plaza podium. The survey groups roof equipment. Crown slopes, facade divisions, braces, fins and the light from offices use estimates. |
| Salesforce Tower | The crown has steady luminance. The model omits individual sunshades, crown perforations, and the animated artwork. |
| Wind turbines | USWTDB v9.1 gives each position and size. A rule sizes a turbine without inventory dimensions from its FAA tip height. One prototype serves each project, model, and size. Rotor speeds without a manufacturer figure use a tip-speed rule. |
| Wind turbine lights | The FAA lighting code selects the lit turbines. The Altamont cycle uses a pilot's description: 10 s individual flashes, a 3 s pause, one 2 s flash of all lights, and a 3 s pause. In the individual part, each light flashes once in 4 to 6 s. The 2 s length and the 4 to 6 s period are estimates. Other farms flash in synchrony. |
| Apple Park and KGO towers | The campus uses uniform floor heights and glazing. The antenna towers use regular bracing and estimated paint. |
| Parked airliners | [Rules](../../landmark/airliners/README.md#rules) choose the stands and the types at San Francisco, Oakland and San José. The 737-800 and the CRJ-700 have the shapes of the [playable aircraft](../../landmark/parked/README.md). The makers' documents give the sizes of the 787-9 and the 777-300ER. The paints show no airline. Mapped jet bridges go to their doors. The model omits ground vehicles and other aircraft types. |
| Parked light aircraft | [Rules](../../landmark/tiedowns/README.md#rules) choose the places and the types from the map and the FAA distances. The number of aircraft is plausible, not actual. |
| Richmond refinery | Tank and unlisted chimney heights use [rules](../../landmark/refinery/README.md#rules). The model omits process units, pipes, flares, and ships. Lamp positions use a grid. |
| San Mateo power line | The channel towers continue the shape of a lower tower that the lidar shows. The widths of steel parts and wires are estimates. ([power lines](../../landmark/power/README.md#limits)) |
| Other obstruction lights | The FAA file lists 157 lit power line towers, 250 other lit towers, and 92 lit poles in the region. Most have no model, so their lights have no visible support. |
| Hospital campuses at night | One share of lit windows, from a prototype hospital schedule, applies to every wall. The models have no entrance or emergency canopy lights. |
| Hospital heliports | Pad sizes come from FAA NASR records and Caltrans plates, so only California hospitals have pads. Pads omit beacons, wind cones, the weight and size box, and FATO markings. Perimeter lights are on all night. Magnetic variations come from old NASR epochs. The UC Davis tower obstacle lights stand at the filed heights. The Kaiser Santa Clara roof obstruction lights have no published position and are omitted. ([hospital heliports](hospitals.md#heliports)) |

## San Francisco Financial District

A shaft is the main upright part of a tower. A bay is the space between two adjacent window frames.

The [inventory](financial.json) selects OpenStreetMap ways and parts. Each row specifies a shape, a wall finish and an estimated bay width in metres.
The map gives each plan and most heights. The [tower list and photographs](https://en.wikipedia.org/wiki/List_of_tallest_buildings_in_San_Francisco) supply missing floor counts and show the facades.
The [SOM photographs](https://www.som.com/projects/555-california-street/) show the folded bays at 555 California Street.

The survey uses the median ground elevation within 65 m of each site.
The 2025 Bay-Delta survey covers the district. The 2010 Golden Gate survey covers the two hotels on Nob Hill.
The surveyor applies NADCON5 to the older coordinates. It uses GEOID18 for both surveys.
For 33 Tehama and 140 New Montgomery, the 99th percentile of the roof returns gives the height.

A setback is a step in the wall where the upper floors have a smaller plan.
The terrace heights in the inventory mark peaks in the number of lidar returns per metre above grade.
At each setback, the surveyor measures the upper outline in 16 directions.
It excludes the outer 0.33 percent of the returns in each direction. The outline cannot show a recess between two wings.
Separate map parts define the slabs of Embarcadero Center and the wings at 345 California Center.

Each of the four levels uses one draw per view. The shadow maps use the coarsest level.
The nearest level includes facade relief. The intermediate levels keep the setbacks and crowns.
At 555 California Street, the model removes shared edges between the four bay strips and the core.
The nearest level adds stone piers. The next level keeps the folds. The upper screen has its own plan.
At the Hyatt Regency, the north wall sets the direction of the steps. The roof returns above 75 m give the restaurant centre and radius.

The district uses the regional light level for a home. The model lights 35 percent of the windows.
At a distance, the same filter as for regional buildings puts the light of groups of windows into points.
The [181 Fremont photograph](https://181fremont.com/wp-content/uploads/2022/03/181_FactSheet_Digital_030122.pdf) shows light at the crown.
The regional obstacle set supplies lights where the FAA lists them. The regional building model excludes each selected way and its parts.

## Stanford colours

These values are the reflectance of a surface in linear sRGB. The finishes are in [materials.wgsl](../../render/shaders/materials.wgsl).

| Surface | Red | Green | Blue |
|---|---|---|---|
| Buff sandstone | 0.35 | 0.265 | 0.145 |
| Red clay tile | 0.24 | 0.105 | 0.065 |
| Paving of the inner court | 0.164 | 0.124 | 0.096 |
| Concrete of Hoover Tower | 0.42 | 0.345 | 0.265 |
| Buff stucco | 0.42 | 0.335 | 0.22 |
| Limestone of the Huang Center | 0.55 | 0.51 | 0.44 |
| Watered lawn | 0.048 | 0.082 | 0.034 |

1. The paving is the median of six clear Sentinel-2 L2A scenes from May and June of 2023 to 2025.
2. A [photograph from Hoover Tower](https://commons.wikimedia.org/wiki/File:Stanford_Quad_and_Oval.jpg) (CC BY 2.0) shows the paving, the stone and the tile in one light.
3. The paving gives the scale of the photograph. The position of the sun corrects each wall and each roof slope.
4. The tile agrees with the Sentinel-2 value of the roofs, 0.19, 0.11 and 0.07 at the 75th percentile.

A second photograph of the stone differs by 10 percent in green and by 40 percent in blue.
An [aerial photograph of 2024](https://commons.wikimedia.org/wiki/File:Stanford_University_Aerial_View.jpg) (CC BY 4.0) shows Hoover Tower, the auditorium, Old Union and the concert hall in one light.
The ratio of each wall to the tower wall with the same direction gives the stucco. The sandstone and the tile of the Quad agree within 10 percent in red and green, and within 20 percent in blue.
The drum of the concert hall agrees with the tower within 10 percent in red and green. Its blue is 33 percent lower there.
Other daylight photographs show a paler drum. Thus the drum has the finish of the tower.
The walls of the Cantor Arts Center agree with the stucco within 15 percent, relative to the marble statues in one [photograph of its front](https://commons.wikimedia.org/wiki/File:Iris_%26_B._Gerald_Cantor_Center_for_Visual_Arts,_Stanford,_California_-_20060728.jpg).
The hue of the limestone comes from a [photograph in sunlight](https://commons.wikimedia.org/wiki/File:Jen-Hsun_Huang_Engineering_Center_in_2016.jpg). Its brightness is an estimate.
The lawn is a ratio to the pale path beside it in a [photograph of Old Union](https://commons.wikimedia.org/wiki/File:Stanford_University_(2018)_-_31.jpg). The reflectance of the path, 0.2, is an estimate.
The hue of the tower comes from three photographs. Its brightness is an estimate.
The granite of the Mausoleum measures 0.55 to 0.60 of its white marble in the same light, in a [photograph of the front](https://commons.wikimedia.org/wiki/File:Stanford_Mausoleum_front.JPG).
The mosaic colours are ratios to the stone in one [photograph of the front](https://commons.wikimedia.org/wiki/File:Exterior_of_Stanford_Memorial_Church,_Stanford,_California_01.jpg).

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
One road profile with Caltrans grades and vertical curves runs over the deck and its approaches.
The build shapes the terrain to the approaches. A road on the ground within 60 m of a deck keeps its ground.
The grades use the Caltrans rules in every region until a region has its own rules.
Beyond a deck end, the road comes down to the ground. Where the ground falls away faster than the rule allows, the road comes down with the ground.
A ground road that the map tags as concrete stays pale. The deck takes the surface tag of the roads at its ends. If neither road has a tag, the deck keeps its own tag.
The terrain lattice cannot hold a raised road and a road on the ground within one cell of each other.
There the road on the ground keeps its ground, and a walled ramp carries the raised road on its own profile down to the ground.
A walled ramp has upright retaining walls to the ground and no parapet. A footbridge that ends in the air comes down on a walled ramp at 1:12.
Approximately 1.5 % of deck ends are more than 3 cm off the terrain, by up to 6.5 m.
At these ends, the end is under another deck, or the map ends the way in the air at a structure that the build does not join.
A footbridge whose walled ramp cannot come down within 120 m past its mapped end also stays in the air.
The carve bends approximately 0.1 % of the ground under main roads by more than the test limit, by up to 5.8 m.
The worst bends are at a deck end on a steep river bank and at a deck end within one cell of a motorway.
The terrain lattice has 10 m between samples. Within 12 m of a deck end, the ground can be less than 1 m below the roadway.
The side of an embankment stays under water. Only the roadway comes up out of the water.
The piers move clear of what passes under. A pier that would crowd the next is removed. Some short decks still have spans shorter than 10 m.
Under a surveyed deck, the build samples the height of what passes under from the ground. Four crossings show less than their clearance.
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

The lidar gives the top of each display, because a map does not say from which level it measures.
Two columns of estimated width carry a display if the map shows none.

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

### Survey and design sources

| Feature | Sources |
|---|---|
| Landmarks | [Holy Cross section map](https://holycrosscemeteries.com/wp-content/uploads/2019/12/HCC-Colma-Map.pdf), [Oakland's Mountain View environmental review](https://oaklandca.s3.us-west-1.amazonaws.com/government/o/PBN/OurServices/Application/oak059237.pdf), [Mitsubishi specification, §3.1](https://www.usedwindturbines.co.uk/wp-content/uploads/2011/06/Mitsubishi-Main-MWT100062A-Specification.pdf), [Vestas V47 specification](https://www.ledsjovind.se/ventosum/Vestas_V47.pdf), [Siemens SWT-2.3-101 specification](https://patternenergy.com/wp-content/uploads/2021/08/09_South_Kent_Wind_Turbine_Specification_Report.pdf), [GE 1.x-100 specification](https://www.livingstoncounty-il.org/wordpress/wp-content/uploads/2014/11/PR-Ex.-13-GE-1.79-100-specs.pdf), [GE 2.3-116 specification](https://documents.dps.ny.gov/public/Common/ViewDoc.aspx?DocRefId=%7B16846E85-3E3C-451B-AB23-CC3789412160%7D), [GE 2.0–2.7-116 specification](https://cerrogordo.gov/files/meeting_assets/kevinlyndon_sutcliffe_garydonna_sutcliffe_special_use_2019-05-28_96750.pdf), [FAA AC 70/7460-1M, wind turbine lighting diagram](https://www.faa.gov/documentLibrary/media/Advisory_Circular/AC_70-7460-1M_Change_1_POST.pdf#page=106), [FAA AIP, ENR 5.3](https://www.faa.gov/air_traffic/publications/atpubs/aip_html/part2_enr_section_5.3.html), [Vasco Winds environmental report](https://www.contracosta.ca.gov/DocumentCenter/View/5349/Vasco-Winds-Repowering-DEIR?bidId=), [Mulqueeney Ranch Draft Subsequent EIR, table 2-2](https://www.alamedacountyca.gov/cda/planning/landuseprojects/documents/MulqueeneyRanch/MulqueeneyDraftSEIRasposted.pdf), [FAA AC 70/7460-1L, chapter 13](https://americas.rwe.com/-/media/RWE/RWE-USA/documents/cassadaga/article-10-application/appendices/cassadaga-appendix-p-chapter-13-from-faa-advisory-circular.pdf), [ICAO Doc 9328, paragraph 6.6.6](https://amc.namem.gov.mn/wp-content/uploads/ICAO1/9328_cons_en_2018.pdf) |
| Stadium bowls | [ballpark history](https://www.mlb.com/giants/history/ballpark), [The 49ers’ 2025 screen replacement](https://www.anc.com/project/levis-stadium-san-francisco-49ers), [the stadium's green roof](https://levisstadium.com/sustainability/), [Field contractor’s aerial photograph](https://mcguireandhester.com/oakland-roots-sc-coliseum-field-conversion/), [Roots field orientation](https://www.oaklandrootssc.com/news/2024/08/22/oakland-roots-sports-club-announces-field-orientation-and-general-capacity-for-2025-at-the-oakland-coliseum/), [architect’s project](https://www.som.com/projects/oakland-alameda-county-coliseum/), [Sharks arena guide and exterior photograph](https://media.d3.nhle.com/image/private/t_document/prd/g6mcjieqwnynj1sjailm.pdf), [Stanford Athletics](https://gostanford.com/facilities/stanford-stadium), [California Memorial Stadium, Structural Engineers Association of Northern California](https://legacy.seaonc.org/structure/uc-berkeley-california-memorial-stadium/), [Earthquakes venue photographs](https://www.sjearthquakes.com/paypalpark/) |
| Naval Air Station Alameda | [National Register nomination](https://npgallery.nps.gov/GetAsset/686693c1-b856-4b8f-a9bf-2d17a3164724) |
| USS Hornet | [National Historic Landmark nomination](https://npgallery.nps.gov/NRHP/GetAsset/NHLS/91002065_text), [SCB-125 class dimensions](https://ibiblio.org/hyperwar/OnlineLibrary/photos/usnshtp/cv/scb125cl.htm), [photographs](https://commons.wikimedia.org/wiki/Category:USS_Hornet_(CV-12)) |
| Googleplex | [Campus plan and aerial photograph](https://sist.sathyabama.ac.in/sist_naac/documents/1.3.4/b.arch-arch-batchno-31.pdf#page=14), [Google solar project](https://blog.google/company-news/outreach-and-initiatives/sustainability/corporate-solar-is-coming/) |
| Google Charleston East and Bay View | [Gradient Canopy](https://heatherwick.com/project/google-charleston-east/), [Google roof and pond photographs](https://blog.google/company-news/inside-google/life-at-google/bay-view-campus-grand-opening/), [Bay View roof panels](https://california-architects.com/en/projects/view/google-bay-view) |
| Google Caribbean | [Roof gardens and cycle paths](https://css.big.dk/projects/google-caribbean-3648), [Roof access and completion date](https://www.pyxis-partners.com/google-caribbean-pyxis-partners-commissioning-sustainability), [City of Sunnyvale design drawings](https://files.ceqanet.lci.ca.gov/38889-7/attachment/xwv65cOjyx0no2q9HBDq9DAJr4N6l2qegXymfMO62eveIxcXkGDcc5caW1SbESfBWnI0NQsiVTCgW2NH0#page=53) |
| Meta headquarters | [MPK 20 roof and parking](https://asla-ncc.org/portfolio-items/facebook-mpk20/), [metal panels](https://mgmcgrath.com/projects/facebook-mpk20/), [MPK 21 garden and courts](https://about.fb.com/news/2018/09/expanding-our-home-in-menlo-park/), [MPK 22 and garage](https://www.truebeck.com/project/facebook-mpk-22/), [pedestrian bridges](https://forell.com/projects/facebook-mpk-22), [Classic Campus roofs](https://www.businessinsider.com/facebooks-disneyland-inspired-campus-2013-10), [wall finishes](https://alpharestoration.com/project/facebook-menlo-park/), [historic sign position](https://www.waymarking.com/waymarks/WMTXVQ_Facebook_Thumbs_Up_Sign_Menlo_Park_California), [entrance sign](https://www.almanacnews.com/news/2021/10/29/facebook-changes-its-name-to-meta/) |
| NVIDIA headquarters | [Structural grid](https://www.aisc.org/awards-and-honors/ideas-awards-archive/nvidia-phase-ii-voyager/), [NVIDIA fact sheet](https://media.iprsoftware.com/219/files/20174/NVIDIA%20New%20Corporate%20Campus%20Fact%20Sheet.pdf), [Gensler photographs](https://www.gensler.com/projects/nvidia) |
| Shoreline Amphitheatre | [venue photographs](https://specialevents.livenation.com/venues/shoreline-amphitheatre) |
| Ames wind tunnel | [Inlet opening, p. 9](https://ntrs.nasa.gov/citations/20190000815), [vanes and cowling](https://ntrs.nasa.gov/citations/20210000290), [vane chord, p. 67](https://rotorcraft.arc.nasa.gov/Ken_Mort_Final_4.12.21.pdf), [aerial photograph](https://commons.wikimedia.org/wiki/File:Aerial_of_the_National_Full-Scale_Aerodynamics_Complex_(ACD84-0712-15).jpg) |
| Oracle at Redwood Shores | [Oracle campus plan](https://www.oracle.com/a/ocom/docs/olsc24-na-sf-driving-directions.pdf), [Engineer’s description and photograph](https://imegcorp.com/project/high-profile-headquarters-campus/), [leasing floor plans](https://www.loopnet.com/Listing/100-Oracle-Pky-Redwood-City-CA/33616621/), [council staff report, p. 11](https://cms6.revize.com/revize/burlingamecity/document_center/Planning/CC%20Staff%20Report%20-%2006.18.12.pdf#page=11) |
| Stanford Dish | [SRI’s description and photograph](https://www.sri.com/press/story/sris-the-dish-and-its-long-history/) |
| Downtown Palo Alto towers | [City historic resource evaluation](https://www.cityofpaloalto.org/files/assets/public/v/1/planning-amp-development-services/historic-preservation/historic-inventory/universityavenue_525.pdf), [commission minutes](https://www.cityofpaloalto.org/files/assets/public/v/1/agendas-minutes-reports/agendas-minutes/planning-and-transportation-commission/00-archived-agendas-minutes-and-reports/2012-agendas-minutes-staff-reports/oct24mins.pdf) |
| San Francisco Civic Center | [City Hall dimensions](https://www.sf.gov/sites/default/files/2021-12/12746-DocentPresentation.pdf), [colonnade](https://sfch.budryerson.com/sfch_dome.html), [War Memorial facade](https://sfplanninggis.org/docs/landmarks_and_districts/LM84.pdf), [district photographs and landscape plans](https://sfplanning.org/civic-center-cultural-landscape-inventory) |
| Marin County Civic Center | [County architectural history](https://www.marincounty.gov/departments/cultural-services/frank-lloyd-wright/history-frank-lloyd-wright-marin), [roof restoration photographs](https://rainbow415.com/projects/marin-county-civic-center/) |
| The Music Concourse | [architect’s photographs](https://www.herzogdemeuron.com/projects/173-de-young-museum/), [Academy living roof](https://www.calacademy.org/exhibits/living-roof), [engineer’s description](https://www.arup.com/en-us/projects/california-academy-of-sciences/) |
| Stanford Main Quad, Memorial Church and Hoover Tower | 2020 Santa Clara County lidar, [height of Hoover Tower](https://architectplanning.stanford.edu/hoover-tower), [size of the church](https://orsl.stanford.edu/sites/g/files/sbiybj15891/files/media/file/memchuself-guidedtourfy23.docx.pdf). The [models](../../landmark/stanford/) cite the photographs. |
| Other buildings of Stanford University | 2020 Santa Clara County lidar. The [models](../../landmark/stanford/) cite the photographs. |
| Stanford Mausoleum | 2020 Santa Clara County lidar. The [model](../../landmark/stanford/mausoleum.rs) cites the photographs. |
| Hoover Tower and the Stanford linear accelerator | [Stanford night photographs](https://arts.stanford.edu/artwork/hoover-tower-day-and-night/), [SLAC's length measurement](https://ahro.slac.stanford.edu/resources/slac-history/history-bits), [SLAC archival aerial photograph](https://ahro.slac.stanford.edu/resources/images) |
| Hangar One at Moffett Field | [NASA restoration photographs](https://www.nasa.gov/centers-and-facilities/ames/hangar-one-restoration-project/), [Historic American Engineering Record, pp. 15–18](https://historicproperties.arc.nasa.gov/downloads/hangar1_haer_ca335.pdf) |
| Coit Tower | [city height](https://sfrecpark.org/m/newsflash/Archive/Item/539?arcId=520), [preservation report](https://commissions.sfplanning.org/hpcpackets/2017-015688FED.pdf), [exterior photograph](https://www.loc.gov/item/2011632122/) |
| San Francisco–Oakland Bay Bridge | [Caltrans account of the original span's removal](https://dot.ca.gov/news-releases/news-release-2018-067) |
| Palace of Fine Arts | [footlighting described by Architectural Lighting](https://www.usmodernist.org/AL/AL-1991-04.pdf) |
| Alcatraz | [Water tower](https://www.nps.gov/places/000/alcatraz-water-tower.htm), [lighthouse](https://www.nps.gov/places/000/alcatraz-lighthouse.htm), [US Coast Guard Light List, volume VI](https://navcen.uscg.gov/sites/default/files/pdf/lightLists/LightList_V6_2025.pdf#page=29), [IALA R0202](https://www.iala.int/product/r0202/) |
| Transamerica Pyramid | [lighting designer](https://www.lightstyleus.com/transamerica) |
| Apple Park | [Ring facade engineer](https://www.eocengineers.com/projects/apple-campus/), [theater facade contractor](https://www.frener-reifer.com/references/steve-jobs-theater/) |
| Airports | [FAA Order JO 6850.2C, chapter 2](https://www.faa.gov/documentLibrary/media/Order/FAA_Order_6850.2C.pdf), [FAA airport diagram](https://aeronav.faa.gov/d-tpp/2612/09219ad.pdf), [SamTrans existing conditions, chapter 4](https://www.samtrans.com/files/samtrans/Assets/Dumbarton%2BRail%2BCorridor/PDFs/171120%2BDTCS%2B-%2BFull%2BReport.pdf#page=62), [the Dumbarton Rail Corridor archive](https://www.sjsu.edu/metropolitanstudies/initiatives/dumbarton-rail-corridor-archive/bibliography-and-other-resources.php), [Schneider's original elevation](https://upload.wikimedia.org/wikipedia/commons/b/bc/Proceedings39amer_0211.jpg), [Go and colleagues’ field inspection](https://www.arema.org/files/library/2009_Conference_Proceedings/Retrofit_and_Replacement_of_Dumbarton_Railroad_Bridges.pdf), [USCG notice 24/26](https://navcen.uscg.gov/sites/default/files/pdf/lnms/lnm11242026.pdf#page=12), [33 CFR 118.70](https://www.ecfr.gov/current/title-33/chapter-I/subchapter-J/part-118/subpart-B/section-118.70) |
| Bridges | [Engineering elevation and pier sections](https://pubs.usgs.gov/pp/1552b/report.pdf#page=131) |

The [hospital survey](hospitals.md) selects large campuses from the regional map and measures their roofs.
