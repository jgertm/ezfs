<img src="assets/icon.svg" width="64" height="64" alt="">

# ezfs

ezfs is a flight simulator for the browser and for native systems.
The browser uses WebGPU. The native program uses wgpu with the graphics API of the host.
The two programs share the flight model, the renderer, and the aircraft data.

[Open the simulator](https://ezfs.fly).

## Run a local flight

1. Install [Bazelisk](https://github.com/bazelbuild/bazelisk).
2. Start the server from the repository root.

   ```sh
   bazelisk run //server -- --address 127.0.0.1
   ```

3. Open <http://127.0.0.1:8765> in a browser with WebGPU.

Bazel downloads the compilers and the source data.
To serve other devices on your network, omit `--address 127.0.0.1`.
For a list of server options, run `bazelisk run //server -- --help`.

## Build and test

| Task | Command |
|---|---|
| Build the server and its site | `bazelisk build //server` |
| Restart the local server after a source change | `tools/ibazel run //server` |
| Run the automated tests | `bazelisk test //...` |
| Measure the flight model | `bazelisk run -c opt //flightlab:bench` |

The browser tests and the gallery use a remote GPU by default.
See the [build rules](CLAUDE.md#running) for worker access and the software renderer.

## Flight controls

Press `?` to show the controls. Open the pause menu to select an aircraft, change the weather, or set up a gamepad.
Use the [flight settings](app/flight-settings.md) to share a flight by address.

| Control | Key |
|---|---|
| Pitch forward or back | W or S |
| Roll left or right | A or D |
| Apply left or right rudder | Q or E |
| Increase or decrease throttle | R or F |
| Apply the wheel brakes | Hold Space |
| Change the camera | C |
| Pause or resume | P |

The [bindings table](input/src/bindings.rs) supplies the controls shown in the simulator.

## Native program

Run `bazelisk run -c opt //native -- --windowed` to fly in a window.
See the [native guide](native/README.txt) for sound, gamepads, and benchmarks.
See the [Steam Deck guide](deck/README.txt) for installation.

## Development

- For image tests, clips, or GPU benchmarks, see the [gallery guide](gallery/README.md).
- For the build queue and worker rules, see the [project rules](CLAUDE.md).
- For build profiles, see the [profile tools](tools/agents/README.md).
- For releases and telemetry, see the [deployment guide](deploy/README.md).
- For the world seed and noise streams, see the [randomness guide](noise/README.md).

## World

The flight model uses Earth-centred, Earth-fixed coordinates.
Terrain heights use the WGS 84 ellipsoid. The altimeter uses the EGM2008 geoid for mean sea level.
See the [datum conversions](geodesy/README.md).

The model includes Earth rotation and normal gravity. It uses the U.S. Standard Atmosphere 1976.
The simulation clock uses UTC. Specify the date and time in the [flight settings](app/flight-settings.md) to repeat a flight.

The [scene data guide](assets/README.md) lists build and test targets for terrain, airports, roads, bridges, and landmarks.

### What is still simplified

- **Dumbarton and Newark Slough rail bridges.** Both swing spans stand open.
  The estuary lidar reaches Newark and the eastern fixed spans at Dumbarton.
  At the main pivot, the height of the steel comes from the proportions
  of the original elevation and photographs. The cabins, trestle bents,
  steel sections and weathered colours are approximations. Across the
  553 m gap in the western approach the model has 58 pile heads where
  isolated lidar returns rise above the tidal flat. The heights of submerged piles
  and the complete count of surviving piles are unknown. The navigation
  lights follow the Coast Guard notice below, with estimated mounting heights.

- **Sound** (Sound). The exhaust's figures for the PT6A and the whole of
  the piston exhaust's model are estimates; core noise's spectrum is
  the method's 400 Hz peak for every engine, and the jet's peak Strouhal
  number (0.2) is an estimate. The cockpit's drone and broadband are sized by two
  fitted transfers, not by a model of the structure, the canopy's
  panels or the slipstream striking the windscreen; its drone has its
  fundamental and its harmonics falling 17 dB each where a cabin's fall
  3 to 4: no model of the slipstream on the windscreen or of the
  structure's response is had. The 172S takes the PC-21's transfers
  for want of published levels for its cabin. The steady loading's
  radial distribution is an estimate, and its point forces put more of
  it near the tip's path than a blade does: on the Commander's fuselage
  the near field comes out 2 to 5 dB above the measurement; the
  fuselage's boundary layer, which turns some of it away, is not
  modelled either. The propeller's unsteady loading is only the
  once-a-turn part of a uniform crossflow round a cylindrical cowling:
  the inflow's higher circumferential harmonics (the wing root, the
  intake, the exhaust stacks), which radiate along the axis, and the
  slipstream striking the windscreen and wing are left out. Behind the
  propeller, where both cameras are, the model's tones are therefore
  weak and the broadband dominates; real turboprops are more tonal
  there. Also left out: the formulas' near field (they hold to
  about a diameter, and the cockpit is about 1.5 diameters from the
  disc), noise carried by the structure into the cockpit, a helmet's
  attenuation, the canopy's stiffness below its first resonance (the
  mass law is taken down to 0 dB), the boundary layer's own transmission
  physics beyond its correlation area, the exhaust's jet noise, a
  piston engine's firing (the 172S has its propeller's sound and the
  wind's, no engine of its own), atmospheric absorption (under a
  decibel over the cameras' distances; to add for a flyby) and the
  ground's reflection. The gas generator's speed is derived from its
  power by an estimated law, its compressor's blade count and its
  whine's level are estimates, and so are the blades' thickness and
  the canopy's mass, area and run. Vortex noise is Schlegel's for
  helicopter rotors, good to about 10 dB.
- With four samples a pixel (`samples=4`) a light's quad is hidden by
  the scene's depth pixel by pixel, sample by sample, and the ground
  beside a light, nearer than it, cuts its veil: on kpao-final-night's
  final the meter reads two fifths less of the runway lights' veils
  than are seen, and the night's exposure is 1.1 EV darker than in the
  hybrid scene, which hides each light by what is at its own place
  (Rendering, "The hybrid scene"). The four-sample pass writes its
  depth as it draws, and holds it in four samples, so its lights cannot
  read it; they would need a pass of their own after it, reading a copy
  of the scene's distance.
- The airports a flight can start at (`//assets/airports:airports`)
  are only those of the conterminous United States. The FAA's data
  gives positions in NAD 83 and elevations above NAVD 88; the build has
  GEOID18 for NAVD 88 and the 2011 adjustment of NAD 83 for the
  positions, which hold there. Alaska needs GEOID12B, Hawaii and the
  Pacific territories NAD 83 (PA11) and (MA11), Puerto Rico and the
  Virgin Islands GEOID18's own grid of them, and the airports of other
  countries in the data say nothing of their datums; until each is
  converted, they are left out, not placed in the wrong one.
- At NVIDIA the survey resolves patches of glass, including some that merge or
  split at the 0.6 m sampling interval. The structural grid sets the scale of
  the roof facets. Panel seams, the side glazing and occupied office bays are
  representative. The separate shade structure uses the regional building.
- At Meta the lidar supplies the rooftop canopy heights. The model groups
  neighbouring returns into crowns and uses one garden surface beneath them.
  Individual paths, species and the pattern of office occupancy are approximate.
  Regional buildings supply the older campus across Bayfront Expressway.
- At Shoreline the canopy and seating follow the surveyed surfaces. The model
  omits individual seats, rigging and event lighting. The night view shows
  the venue between performances.
- At Ames the inlet grille resolves vertical vanes at close range. Its fine
  mesh screen, horizontal framing and any working lights are omitted. The FAA
  obstacle record gives the lighting as unknown.
- At the de Young the 2010 survey sets the crown and gallery roof elevations.
  The tower skin joins mapped horizontal outlines. The individual copper
  perforations and facade lighting are unresolved. The Academy’s roof follows
  the same survey, with representative glazing in place of individual panes
  around the building. The park’s tree canopy is absent from the regional terrain.
- At Caltrain stations, platforms follow a straight grade
  between the lidar samples at either end. Canopies are thin open-sided
  sheets. The model omits canopy columns, wires, trains and passenger furniture.
  Platform lamps use representative LED photometry and terminal windows use
  the regional lit-window fraction where the facade has glazing. The elevated
  Millbrae concourse has a surveyed roof and an open underside. The historic
  depots have measured roof surfaces and representative finishes. Their arches,
  signs and individual windows are unresolved. Three mapped roof outlines
  (one at San Mateo and two at Santa Clara) lack a trustworthy height. One
  shelter point each at Menlo Park and San Antonio lacks a measurable roof.
- At the Stanford Dish the 2020 survey fixes the reflector at one tilt.
  Its open grid, feed stays and mount use representative member sizes.
  When the grid falls below the mesh tolerance, a continuous bowl supplies
  the distant silhouette. There is no site-specific floodlighting.
- Landmark wall and roof finishes use the ordinary buildings’ linear colour
  tables for glass, brick, metal, stucco and tile. Quartz and Colusa sandstone
  have their own estimated reflectances. Pane proportions, occupancy at night,
  joint widths and surface weathering are representative. Glass reflects the
  sky and ground using the same lighting calculation as other buildings.
- At 525 University Avenue and 101 Alma Street the mapped floors divide
  the surveyed facade into repeated bands. Balcony edges, piers and the
  window divisions are representative. Night windows use the regional lit fraction. Small rooftop
  fittings are grouped into the penthouse envelope.
- At the Marin County Civic Center the lidar resolves the exterior library
  roof to a diameter of 42 m. The county describes an 80 ft (24.38 m)
  dome. These figures describe different extents in the exterior model.
  The mapped spire completes the 2.87 m above the last lidar echo.
  Each wing repeats a representative arcade bay and skylight. The sand-beige
  stucco frames the recessed glass on the surveyed storeys. The
  bridges across the ravines, ornament and landscaping are simplified.
- At the Ferry Building the model keeps the hall, arcades, tower stages,
  clock faces and flagstaff. Greenish-brown Colusa sandstone surrounds
  the recessed glazing on the 22-bay hall. The clock faces glow at night. The dials omit
  hands and numerals, and the gallery lights use representative luminance.
  Ferry slips, passenger bridges and boats use the surrounding scenery.
- At Candlestick Point the August 2025 lidar resolves the walkways, widened
  fishing heads and rail heights of both mapped piers. Under the Old Pier
  the returns do not separate individual piles. The deck and rail use
  representative weathered materials. The former ballpark is open ground.
  The regional terrain gives the redeveloping site its ground cover and
  omits shoreline riprap, timber planks and the park's trees.
- Mount Diablo's Summit Building uses the mapped stone hall and octagonal
  lookout. January 2019 lidar places the observation roof and exposed beacon.
  The model groups the lookout windows into one band and omits the spiral
  stair, small antennas and railing. The historic white beam turns on the
  night of December 7 local time, through dawn on December 8. Its ten-second
  rotation and nominal ten-million-candlepower beam follow published accounts.
  Its 0.1-second pass and vertical beam spread approximate a period airway
  beacon. The calendar omits exceptional ceremonies.
- At Lick Observatory the April 2020 survey gives the axes and radial
  profiles of five domes, including the Great Refractor, Nickel and Shane
  telescopes. The model shows closed white shells and simplifies shutter
  seams, the several roofs of the main building and their windows. The
  remaining mapped buildings and lights come from the regional layers.
- On Mount Umunhum the April 2020 lidar measures the concrete tower and
  the raised antenna pedestal on its roof. The 2019 structural assessment
  supplies the three bays and projecting pilasters on each face. The
  exterior omits the individually sealed openings and restoration details.
  The former antenna has been removed.

Each of these is a limit on where the simulation is right. None is
hidden in the code: the module named says the same.

- **The college and soccer fields.** The regional terrain still includes
  the banks around recessed fields. Until the terrain is cut, the drawn turf
  clears the highest terrain cell touching the field opening (the track at
  Kezar). The uncut banks can also intersect the lower stands. The table gives metres. The last three columns compare terrain
  and lidar *within the mapped playing field*.

  | Venue | Drawn turf above lidar | Minimum terrain minus turf | Median | Maximum |
  |---|---:|---:|---:|---:|
  | Stanford | 5.11 | −0.08 | +0.01 | +0.26 |
  | California Memorial | 5.22 | −4.87 | +0.04 | +0.53 |
  | PayPal Park | 1.31 | −1.50 | 0.00 | +0.77 |
  | CEFCU | 4.36 | −0.07 | +0.03 | +2.13 |
  | Kezar | 3.61 | −2.98 | −0.04 | +0.07 |

  The venues show empty stands. Event floodlights, team lettering, screens
  in use and individual seats are omitted. Row shading follows the surveyed
  rake. Where the survey does not resolve treads, it uses representative
  backed and bench row depths of 30 and 28 inches from the
  [Architectural Record stadium design study](https://www.usmodernist.org/AR/AR-1931-01-06.pdf).
  The exposed tread fraction, roof weathering, glass mullion and sheet joint spacing, and finish
  colours are estimates. Stadium concrete uses representative formwork joints,
  and Oracle Park’s brick exterior has staggered bed and end joints. The
  suites use the same glazing finish as the unoccupied arenas. SAP Center’s pale single-ply roof is documented by
  its [roof engineer](https://abbae.com/project/sap-center/). SAP Center has a continuous
  metal facade without the separate glazed entrance structures. At CEFCU
  the Spartan Athletics Center opened after the lidar flight. Its footprint
  is mapped, its 9.4 m facade height is estimated from the university
  photograph, and its plaza is assumed level with the surveyed rear access
  road. The model omits the window bays and ramp.
- **Oakland Coliseum.** The August 2025 survey shows a soccer pitch. The
  two goals determine its length and bearing. Its width comes from the
  club's preseason announcement. The model shows the empty venue with
  event lights off. The regional FAA lights supply the two recorded red
  obstructions. The drawn field is 2.50 m above the lidar turf to clear
  the terrain at the edges of the grass opening. At 13,613 sampled square
  metres the terrain minus the lidar runs from −0.43 to +0.75 m, with a
  median of −0.06 m. Bringing the field back down requires a terrain cut.
  The parking aisles outside the Oakland venues lie on the regional ground
  material. The paved lots appear grassy. Individual seats, video displays,
  netting and portable seating are omitted.
- **Oakland Arena.** The roof includes the later central cap. The concrete
  X frames share one apparent width fitted to returns at their crossings.
  The glass wall and the base below the public concourse are continuous
  bands. Entrances, stairs and the indoor court are omitted.
- **Chase Center.** The upper roof, its lower terrace and the metal drums
  follow the lidar. The facade uses fourteen height bands. A mapped wall
  supplies the outline behind overhangs where there are too few returns.
  The two glazed entrances share the contractor's total curtain-wall area
  in equal arc lengths. Their individual panel edges, signage and event
  lighting are omitted. The neighbouring offices are regional buildings.
- **Oracle Park.** The gallery shows the empty ballpark. Sloping sections
  represent banks of seats, with no individual seats, spectators or video.
  The drawn field is 0.92 m too high. Across 10,017 sampled square metres
  of the mapped playing field, terrain minus lidar ranges from +0.06 to
  +0.76 m (median +0.12 m).
  The field shows the mapped clay and grass. Chalk and bases are omitted.
  The five floodlight banks have simplified steel supports. Event floodlights
  are off in the night view.
- **Levi’s Stadium.** The seating and suite roof follow the 2020 survey.
  The drawn field is 0.91 m too high. Across 6,117 sampled square metres
  of the playing field, terrain minus lidar ranges from −0.08 to +0.21 m
  (median −0.02 m). Both stadiums clear the wider field opening and adjacent
  terrain grid corners. To place their turf at its surveyed elevation, the
  regional ground needs the playing surface carved into its height tiles,
  including the transition at the field edge, as for a runway cut into a hill.
  The exterior represents the envelope of the stands. Open steel concourses,
  individual seats, advertising, field lettering, live screens and
  event lighting are omitted. The two dark display housings follow their mapped
  outlines. The 2025 enlargement is outside the 2020 survey. Two regional FAA
  records supply the red obstruction lights.
- **Stanford.** The 2020 lidar resolves Hoover Tower's stepped exterior.
  The eight belfry openings share a measured clear span. One lower roof
  uses its mapped 21.9 m height. The tower has pigmented cement stucco and a red
  clay-tile roof. Three paired openings sit near the head of each shaft face.
  The detailed carved ornament is unresolved. Warm light represents floodlighting;
  the FAA beacon is positioned at the measured top. SLAC's westernmost
  285 m are outside that survey. The gallery continues there at its
  published grade. Roof ventilators and separate service buildings are
  unresolved by the landmark model.

- **Hangar One.** The closed airship hangar follows the September 2025
  scan made during restoration. The metal sides meet a membrane crown where
  the measured vault changes curvature. The panel seams, window strips
  and door tracks are unresolved.
  Night lighting comes from the surrounding airfield.

- **Coit Tower.** From the terrace to the crown the 2025 lidar measures
  52.09 m. A separate 2010 flight measures 52.16 m. The city quotes 210 ft
  (64.0 m) and its preservation report quotes 182 ft (55.5 m). Their base
  elevations are unspecified. The model follows the measured exterior. The
  shallow flutes disappear with distance. It omits the entrance relief, glazing
  and interior. White architectural floodlighting uses representative reflected
  luminance. Individual fixtures and special-event colours are unresolved.

- **Sutro Tower.** The three antenna silhouettes and the legs and platforms
  follow the June 2010 scan. It predates the antenna replacements. The model
  uses regular lattice panels where the scan cannot resolve individual members.
  It omits the small dishes and antenna stays. The leg paint follows mapped
  bands. Paint on the three antennas follows the FAA alternating-band rule.
  The lights follow the installation approved in 2020.

- **Palace of Fine Arts.** The rotunda has its eight open arches and the
  colonnades follow their mapped lintels. Fluting, capitals, sculptures,
  and trees are unresolved. The shaft widths and planter corner offsets are
  representative. The night view approximates light reflected from the buff
  masonry by the architectural footlights. Individual fixture positions,
  output and the russet finish on the paired outer shafts are unresolved.

- **Pillar Point.** From the Half Moon Bay harbour approach the white dome
  stands on the bluff west of the breakwaters. Its approximate position is
  the named cape rounded to a 0.002-degree grid, on the regional 3DEP
  terrain. The pinned NOAA point-cloud tiles stop short of the headland.
  The public coastal review describes a 62 ft shell and an overall
  height of about 109 ft. The shell above its mounting ring is estimated
  at seven eighths of its diameter from a harbour photograph. The pedestal
  fills the remaining height. White follows the Coast Pilot, with an estimated matte
  finish. Smaller structures and lights use the regional scenery. The terrain
  resolves the harbour mouth and outer arms, and only parts of the inner arms.
  It draws a rounded grass slope along the water where the photograph shows
  an exposed cliff, and grass across the stone breakwaters.
  [Harbour photograph](https://www.shltrip.com/Devil_Slide_To_Half_Moon_Bay.html).
  [Coast Pilot 7, chapter 6, paragraph 285](https://nauticalcharts.noaa.gov/publications/coast-pilot/files/cp7/CPB7_C06_WEB.pdf#page=15).
  [Coastal Commission visual review, page 7](https://documents.coastal.ca.gov/reports/2008/5/F19a-5-2008.pdf#page=7).

- **Mount Tamalpais.** The pinned lidar surveys stop short of West Peak.
  Its skyline uses the centre and diameter of the mapped dome on the
  regional terrain. The shell uses the height-to-diameter
  ratio of the published 56.5 ft S57-73 type. The pedestal is assumed to be
  half the mapped diameter from the landscape photograph; trees obscure its
  foot. The regional lights use the FAA obstacle file. The neighbouring
  structures and East Peak lookout are unresolved.
  [Landscape photograph](https://gotbooks.miracosta.edu/gonp/3Dbayarea/html/MtTamalpais.htm).

- **Alcatraz.** The cellhouse roof is a measured transverse section repeated
  along its ridge. The warden’s ruined house has an open courtyard and
  measured wall crests. Its masonry is represented as 45 cm thick. Window
  openings, lettering on the water tank and the lighthouse finial are
  unresolved. Tank braces have representative widths and orientation.
  The hidden tank bottom is a half-ellipsoid fitted to nominal capacity,
  assuming water reaches the eaves. The lighthouse uses its listed white
  flash and nominal range, an assumed half-second pulse and the DCB-24 vertical
  beam from the Coast Guard’s technical manual (table 6-13). Temporary changes
  to the aid are outside this fixed scene. Dock buildings use the regional
  height and roof rules. The regional tile includes Building 64 and the
  powerhouse. Some footprints are represented by their mapped building parts.
  The roughly 10 m terrain grid rounds the cliffs where rock meets the water.
  Its shared grassy ground material also covers Alcatraz’s exposed rock.

- **Ordinary buildings** (Buildings, below). They are not obstacles: the
  flight model's ground is the terrain alone, and an aircraft flies
  through them. Only four level-10 tiles have them yet, over San
  Francisco and the peninsula from Palo Alto to Cupertino. Outside the
  few square kilometres of lidar the build has pinned, a building's
  height is the map's, the FAA's, its levels', Microsoft's or a rule's:
  Microsoft's are low for anything over about 12 m and none is over
  35 m, so a mid-rise the map and the FAA do not know (most of Oakland's,
  Berkeley's and Walnut Creek's) stands too low. Roofs other than flat,
  gabled, hipped and pyramidal are drawn flat; a pitched roof is drawn on
  outlines of four nearly square corners only; `min_height`, the height
  a part of a building begins above the ground, is not read, so a part
  stands from the ground. Landmarks supply mapped towers and masts such as
  Sutro Tower. Buildings the terrain
  has over water, on piers and houseboats, are left out. Walls see the
  whole sky: no light is baked between them, so a street canyon is too
  bright. Lit windows are a fixed share all night. A building's light at
  night is the land's rule for its footprint, shared out within a block
  of the build by floor area; the ground's points beside it leave out
  that rule's share for the footprints the map has, which for
  Microsoft's footprints and the map's parts is not the same set.

- **Richmond–San Rafael Bridge.** The lasers cover the shore approaches,
  half of the western cantilever and part of the dip between channels.
  The unseen half mirrors the measured truss and the eastern twin uses
  the same steel profile above its own charted channel. Grades between
  survey strips are interpolated. The truss members use simple sections.
  The regional piers stand at the drawing’s stations through the truss;
  the generic pier shape stands in for the shafts, steel towers below
  deck and outer approach bents. The night view includes 37 western roadway
  heads and 11 eastern ones. The open-water roadway lights have no
  surveyed mounts. The channel lights follow the fixed-bridge convention;
  the red pier lights are placed two metres above mean high water.

- **Airports' pavement as a mesh** (`landmark_paving`). A side of the
  outline that runs along a line of the lattice and was cut there can
  lose its fringe and be anti-aliased by the four samples of a pixel
  alone: 8 sides of Palo Alto's 37,173 at its finest level, and 12 of
  683 at its coarsest, drawn from 18 km. Far off and seen edge-on, an
  outline whose sides are short against a pixel's footprint along the
  view (170 m at KSFO's far strips from 3 km and 36 m up) was drawn in
  blocks, each side's fringe covering its own side's half of the pixel;
  there each airport's far field draws it instead (below), but for
  what a pixel still resolves across the view. The far field's texels
  are 2 m, and it holds the area paved, light and painted, not each
  mark: the marks it draws are their means. Paint is laid over
  asphalt's look whatever the pavement under it is. The pavement lies
  on the terrain's ground, carved to the lidar's under a surveyed
  airport (Terrain tiles, "Carves"). San Carlos's pavement and Pier 80's apron
  are meshes the same way (`paved`, `landmark/defs.bzl`, lays any
  landmark's `pavement.json`); the tiles of roads hold roads alone. An
  airport's own lamps do not light its pavement. Paint thinner than a
  pixel is drawn 6.5% under its area: San Carlos's taxiway lines 100 to
  300 m from short final cover 43.0 pixels of the picture where their
  triangles cover 46.0 (`//app:paint_test`, which reads the paint's
  cover back with the page's `paint-cover` view). About two points are
  the blur's edge, where the pushed fringe leaves some of a pixel's
  samples uncovered; the rest is not found (the test's notes say what
  is ruled out). The tiles of roads drew the same lines with some 30%
  more paint than the mesh, too much.
- **San Mateo–Hayward Bridge.** Lidar covers the two shore approaches.
  The channel elevation uses the local tide benchmark and the published
  navigation clearance. Vertical curves join that elevation to the shore
  survey. The unsurveyed low trestle follows its measured eastern height.
  The two box girders use their typical section throughout, including at
  their deeper channel supports. The model simplifies the pile caps,
  omits marine fenders, and repeats the measured lamp spacing across the
  water. Sodium fixture photometry stands in for a fixture inventory.
  The FAA lists the bridge as unlit for aircraft.

- **San Francisco–Oakland Bay Bridge.** On the west crossing the 2010
  lidar gives both outer pier caps and W2's crown. W6 takes W2's shaft
  height above its own measured cap. W3 and W5 take the 44 ft additional
  rise in the historical drawings. The central anchorage uses its mapped
  footprint and the published hood elevation. The roadway interpolates
  through the lidar gap. The inner side cables use the measured outer side
  curvature. Truss members and grouped suspenders have simple sections.
  The tunnel mouths have ribs, but the island terrain still fills the bore.
  The eastern tower and its looped cable use drawings. Its tower shaft
  bevels, shear links and deviation saddles have simplified sections.
  The white rectangles visible in daylight between the two eastern
  carriageways are the 10 m wide steel crossbeams joining the boxes.
  The regional skyway and its approaches outside the suspension structure
  follow the ordinary bridge grade and pier rules. The west upper roadway
  lamps use the measured pitch to fill gaps between laser returns. The
  400 east cable fixtures use uniform stations and typical roadway
  photometry. Lower-deck lamps, east approach pole arrays and the west
  *Bay Lights* artwork are omitted. Bridge tiles receive no light from
  these fixtures. Lamp heads and their light on the steel are visible.

- **Golden Gate Bridge.** Each stepped portal part is a rectangular section
  around the mapped outline. Each hanger pair is represented by one member.
  The side cables follow parabolas with a level tangent at the outer tie.
  The anchorage housings are rectangular, with the southern roof below
  the roadway. The deck tiles retain their regional approach girders and
  piers; fine stiffening trusses, the Fort Point arch, reinforcing ribs and
  safety nets have no separate mesh. The 128 lamps use uniform spacing, a
  23 ft 3 in mounting height and amber-lens photometry from
  [PNNL’s bridge lighting measurements](https://www.pnnl.gov/main/publications/external/technical_reports/PNNL-21894.pdf).
  Each angular zone uses its average intensity in azimuth. The two tower
  beacons flash independently through their two-second cycles.
  At night the simulator draws a bridge’s roadway lamps and the parts of
  its landmark they illuminate. The roadway in a regional bridge tile
  stays dark beneath its own lamps. Decorative floodlighting, sidewalk
  lamps and marine navigation lights are omitted.

- **Port of Oakland.** The crane stations and boom attitudes are a snapshot
  of the August 31, 2025 lidar. Rail-mounted machines move, and the Port
  commissioned two new electric cranes at TraPac in July 2026. The survey
  resolves the portal legs, trolley runways, masts, backstays and lowered or
  raised booms. The different manufacturers share the fleet's median frame
  proportions. Where lidar does not resolve both bogies at the ground,
  the model uses the Outer Harbor drawing’s 100-foot rail gauge. This
  applies to all 33 cranes in the 2025 cloud. Individual ropes, machinery
  cabins and ships are omitted. Container stacks are a deterministic plausible
  arrangement, rather than a dated inventory: mapped terminal parcels supply
  aligned storage grids with operating lanes, varied fill and one-to-four
  tiers. Howard Terminal is excluded. Mapped buildings, roads, railway
  corridors and an 85 m shipside apron remain clear. Unmapped yard equipment
  and internal lanes are not surveyed; generated gaps approximate them.
  Stack bases use the fleet’s mean surveyed ellipsoid ground height; local
  yard grading is not resolved. Near containers have individual tiers and
  ribbed muted paint; far stacks use one box each with shared profiles.
  Separate terminal groups let the camera and shadow cascades cull other yards.
  The index nominates the one-box-per-stack level as an aggregate shadow caster;
  the visible near level retains individually colored tiers. The optional
  `shadow_levels` map preserves visible LOD selection for all landmarks.
  `shadow_max_texel` omits containers where their width falls below half a
  shadow texel (beyond the 900 m cascade); the finer cascade blends them out.
  Their full visible geometry remains selected independently. The index builder
  collects per-entry `shadow_level` and `shadow_max_texel` into those maps.
  `CONTAINER_STORAGE` hashes earth-fixed lattice cells through the world seed.
  The apron follows
  the water's edge from the quay to the landside rail. Inland, 3.21 km² of terminal yards still
  show the terrain material. Their three joined outlines are available as
  `oakland.pavement.json`. Carrying them in the road grid exceeded one
  tile’s 2 MiB budget. Ordinary sheds and warehouses belong to
  the regional buildings. At night the roads and industrial land contribute
  their regional lighting. The FAA crane records include regularly spaced
  positions along the rails and maximum operating heights. The regional
  lights include 22 red crane records and one synchronized-red record in the
  extract. The FAA marks one unlit and two unknown. Cranes can move along
  the tracks between the recorded beacon positions. The yards' individual
  high-mast luminaires and their pools of light are missing. [Port inventory](https://www.portofoakland.com/wp-content/uploads/2025/07/FY-2026-Port-of-Oakland-Budget-Summary-Secured.pdf),
  [TraPac commissioning](https://www.portofoakland.com/port-of-oakland-and-trapac-celebrate-new-electric-cranes),
  [SSA yard lighting](https://www.awlighting.com/projects/ssa-marine).
- **Pier 80.** The two similar tall cranes on the south berth use the
  Hyundai/Paceco dimensions. Both north-berth cranes use the Port’s
  Paceco dimensions as a proxy. The survey measures each raised tip
  independently and does not identify individual makes or serial numbers.
  The frame omits wheels, cables, spreaders and lattice diagonals. Ships
  and vehicles move between visits and are omitted. The apron uses one
  asphalt material and the existing regional night lighting.
- **Cow Palace.** Each hall has a constant cross-section along the
  ridge. The model omits the separate box office, roof ribs, entrance
  lettering and event lighting. The pale painted-metal material
  approximates the light roof in the operator’s aerial photograph.
  The base uses median nearby ground.
- **Transamerica Pyramid.** The white quartz-aggregate cladding surrounds a grid of
  pivot windows. Its mean pitch divides the surveyed perimeters of 48
  occupied floors among 3,678 windows. The projecting shafts are solid.
  The model omits individual spire louvers and the open street-level truss. The spire has a representative steady white
  glow. The ceremonial Crown Jewel and special-event colours are omitted
  from the ordinary night scene. The red obstruction lights follow the FAA
  record.
- **Salesforce Tower.** The facade represents the curving envelope. The
  150 ft crown uses the existing emissive facade material at a steady
  luminance. The shaft has reflective curtain glass, 10 ft high in
  a typical 14 ft 9 in storey. The 45 ft structural bays repeat around the
  surveyed perimeter. The shaft stays dark after dusk. The model omits the
  individual sunshades, the perforations in the crown and the changing
  images in Jim Campbell’s *Day for Night* installation.
- **Roofs in unclassified lidar.** For an airport survey without a building class, the surveyor can fit the
  same flat, shed, gabled and arched roofs to single-return non-ground
  returns. Supply the survey's horizontal 95% accuracy and vertical RMSE
  in metres. Half-metre cells must be wholly inside the mapped footprint
  by the horizontal accuracy. The existing fit takes the mean height in
  each occupied cell. At least twelve interior cells and surrounding ground
  are required. The surveyor rejects an occupied-cell centroid displaced
  from the footprint centroid by more than the horizontal accuracy and
  a fit whose RMS residual exceeds 0.15 m (the existing flat-fit noise
  threshold) or whose shape is irregular. It also rejects an eave whose
  extrapolation across the inset could exceed the vertical RMSE and a roof
  indistinguishable from ground. The build reports the way and reason for
  each omission. These checks can omit real pitched roofs, small structures
  and control towers. The classified airport surveys keep their original
  measurements. The KPAO and KSQL comparison exercises both methods on
  every mapped building and checks the accepted shape, eave and top.
- **Gravity** is that of the ellipsoid, not the real earth's: no gravity
  anomalies (a few parts in ten thousand) and no deflection of the
  vertical, although sea level is the EGM2008 geoid.
- **Air.** The wind is steady and the same everywhere, down to the
  ground: no boundary layer, no gusts, no turbulence, no wind shear. No
  humidity. A non-standard day is one temperature offset at every
  pressure altitude and a sea-level pressure that shifts the standard's
  profile in height, as an altimeter set to QNH reckons; it is not
  hydrostatically consistent. Above 86 km the top layer is carried on,
  which is wrong there.
- **Cumulus.** A layer's oktas are taken as the share of the ground its
  clouds cover seen from straight above (`Layer::cover`,
  `field::threshold`). An observer's oktas are of the sky dome, which
  near the horizon sees the clouds' sides as well, so cumulus are drawn
  denser than the report: BKN covers three quarters of the ground under
  the layer, leaving clouds close-packed. The conversion between the
  two, from a published relation, is to come. And the strongest
  hundredth of the columns are cut flat at the layer's top
  (`field::cumulus`, its crown clamped at the ceiling), where a tower
  should dome below it; the columns' sizes (`tables`, Worley cells of
  320 m to 1.28 km) are not yet fitted to a measured distribution.
- **The land's colour** (The land's colour, above):
  - It is 2004's: the fields, the fires' scars and the cities' edges
    of that year, and its seasons, not the date's year's. 2004's spring
    was dry: its April hills are khaki (red over green about 1.0, as
    MODIS saw them on 24 and 26 April 2004), where a wet spring's, as
    2024's, are green (0.7). A climatology of many years' monthly
    reflectance (MODIS's MCD43, behind NASA's Earthdata login) would
    give the usual year.
  - Beyond the Bay Area it is the Blue Marble's 8 km images, points
    9.8 km apart: the colour of a region, not of a valley.
  - Three bands stand for the spectrum: straight between their
    centres and level beyond 645 nm, where vegetation's reflectance
    rises steeply above 700 nm; the colour-matching functions have
    under 0.5% of their weight there.
  - The reflectance is the ground's toward Terra, about straight down,
    not its albedo over the hemisphere, and the ground is lit as matt:
    no hot spot, and forest is as bright seen at a slant as from above.
  - The C-correction's c is fitted over the whole window, every cover
    together; where cover follows aspect, as in the Bay Area's hills,
    whose north faces are wooded and south faces grass, part of what it
    takes out is the cover, not the light. From April to September its
    fit finds nothing, and the sun's shading, small then, stays in.
  - The atmosphere's ground albedo is a fixed 0.15 everywhere and does
    not follow the land's reflectance
    (`sky::scattering::GROUND_ALBEDO`: the multiple scattering, the sky
    below the horizon, the haze, and the light the ground sends up onto
    what is above it), so haze over dark land is too bright: seen in
    `pacific-edge-of-space`, where the coast all but fades into the sea,
    and `bay-area-high`. The land drawn is 0.03 (forest) to 0.12
    (cities) in the Bay Area. It could follow the land's tiles about the
    camera.
  - Salt ponds, tidal flats and salt marsh are what the tiles say
    (Shores, below): the ponds water, drawn blue; the flats and marsh
    land, and coloured now by the Blue Marble's mean of the shore about
    them.
- **The ground's mottling** (`noise` in `render/shaders/terrain.wgsl`)
  is older than the rules for randomness (Conventions, below) and does
  not keep them: its lattice lies in the plane tangent to the earth at
  the airport, not on the earth, it jumps when the camera crosses a
  multiple of 65.536 km from there, and its hash is not the `noise`
  crate's. It is right around one airport. Moving it to the crate
  changes every picture of the ground, so it waits for the ground's
  next change of look.
- **The land's lights seen as points** (`land_octave` in
  `render/shaders/roads.wgsl`) lose light where the vertical lies
  between two axes of the noise's lattice, as at 45 N on the prime
  meridian, seen where a cell is about two pixels across: the 27 cells
  about the point reach along the level plane as little as 0.7 of a
  cell one way, and the tails of the lights' blur beyond it are not
  drawn. There the points average 0.91 of the land's light; elsewhere
  `//render:land_points_wgsl_test` holds them to it within its
  sampling. Fixing it takes more cells a fragment, or a lattice laid
  on the ground; one laid on the faces of a cube about the earth, as
  bright and as strewn, cost the M1 as much as this one does
  (`t3/land-faces-lattice`, 2026-11-30).
- **Aerodynamics** (`sim/src/aero.rs`, `section.rs`, `vortex.rs`):
  - Sections are subsonic: lift and moment get the Prandtl-Glauert
    factor up to a critical Mach number and no more beyond. Sound to
    about Mach 0.6. There is no shock stall, wave drag or shift of the
    centre of pressure, so **transonic and supersonic flight are not
    modelled**; a supersonic aircraft needs a new variant of
    `section::Section`, which is where it goes.
  - The lifting line holds for wings of moderate to high aspect ratio
    and little sweep. Low aspect ratios are corrected in lift slope
    only (Helmbold). A delta or a strongly swept wing needs a
    lifting-surface method.
  - The wake is rigid along the body's x axis: it does not move
    relative to the tail with angle of attack, and a stalled wing's
    wake does not blanket the tail.
  - Section parameters are for one range of Reynolds number. There is
    no unsteady lift beyond a first-order lag on circulation and on
    separation.
  - Ground effect takes the ground as a level plane at the height of
    the terrain under the centre of gravity, and mirrors strips in
    groups of three.
  - The slipstream is a tube of fixed radius straight behind the
    propeller. A fuselage pushes sideways flow aside for the wing but
    not flow from below, and casts no sidewash on the fin.
- **Propulsion** (`sim/src/propulsion.rs`): the propeller's induced
  velocity is uniform over the disc, without swirl in its own inflow,
  and its tips have only the sections' compressibility rule: no wave
  drag past their critical Mach number, which a turboprop's tips reach
  (the PC-21's are at Mach 0.74 standing still and 0.85 at its top
  speed, so its propeller comes out too efficient and the fit makes up
  for it). The piston engine runs at best-power mixture always; its fuel
  flow is that of a leaned engine in cruise. The turboprop is one lagged
  state, with a ground idle and a ground fine pitch chosen by weight on
  the wheels: no beta range under the pilot's hand and no reverse, no start, no torque, ITT
  or gas generator limits beyond its power limits, and its low-speed
  power limit is a straight line in airspeed between two fitted speeds.
  A governed propeller keeps its blades where they are when the fuel is
  cut, rather than feathering. Fuel burnt does not lighten the aircraft
  or empty the tanks (Loading, below); an engine can be starved
  (`Controls::cutoff`) but not stopped or started otherwise: with the
  fuel back on it relights at once, without a starter or a light-off,
  and the gas generator's speed (Ng) is not modelled, only its power
  (`State::core`). The turboprop's power turbine and gearbox have no
  friction, so cut off its propeller runs down only as the air brakes
  it (from 1,320 rev/min at ground idle to 280 in two minutes) and
  never quite stops. The PC-21's governor's gain and rate are
  estimated: going to full power its propeller overshoots to 2,110
  rev/min, 6 % over the 2,000 limit, for a second before the blades
  catch it; the PT6A-68B's overspeed governor, which would hold it
  nearer, and its setting are not in our sources. The flight model has
  one engine and one propeller: a twin needs a state and a shaft for
  each (the renderer draws two rotors already, `MAX_ROTORS`).
- **Rotors as drawn** (Aircraft, "The model that is drawn"): the blades' triangles
  are built at the low pitch stop and stay there; the governor's pitch
  (`State::blade_pitch`) turns the flight model's blades, not the drawn
  ones, nor the disc, whose blades are flat plates at the drawn pitch.
  The disc is flat, in the plane of rotation: seen nearly edge on (more
  than about 87 degrees off the axis, which the chase camera never is)
  it is too thin, the blades' own depth along the axis left out. With
  four samples a pixel (`samples=4`), not the hybrid scene, the clouds
  are laid over the disc. Only a node driven by `propeller` turns blurred
  (`scene::sweep`); a rotor of another kind needs its speed named
  there.
- **Landing gear** (`sim/src/ground.rs`): a strut is a linear spring, or
  two in series for a two-stage one, with linear damping, not a gas
  spring. Retractable gear carries load only down and locked; its drag
  goes in proportion to its position, without the doors'. A gear-up
  landing is a crash. A wheel's brake is one friction coefficient
  (`mu_brake`), fitted to a landing roll, that serves for the parking
  brake too: a real parking brake holds by its torque up to the tyre's
  static friction, which is higher. So the PC-21 at ground idle on its
  parking brake slides down a slope steeper than about 16%. Facing up
  one steeper than about 15% its brakes hold and it sits back onto its
  tail, its main wheels being 0.37 m behind its centre of gravity and
  1.46 m below it in its flight model. The 172 holds
  on the steepest runway there is, Courchevel's 18.6%
  (`//session:takeoff_test`).
- **Controls** (`sim/src/controls.rs`). A surface is where the forces
  on it balance, at once: it has no inertia, the control system no
  friction or breakout (NASA TN D-3726 measured about 6 lb in pitch, 2
  in roll and 20 in yaw on the light aircraft it tested; a pad's stick
  has an angular deadzone that stands in for it in roll and pitch,
  Controls, "Sticks"), the elevator
  no weight to swing under g and no bobweight or downspring, and an
  actuator no rate limit. A boosted control's actuator holds whatever
  its moment allows at once. The hinge moments are linear in the
  surface's angle of attack and deflection, with no change at the stall
  of the surface or the wing, and their compressibility is Prandtl and
  Glauert's to the critical Mach number and held there: the shock
  induced changes of a transonic surface's hinge moments, which is why
  fast aircraft have powered controls, are not modelled. A linkage's
  differential travel (the ailerons') changes its gearing only at the
  centre, and the float is taken with the gearing there. The roll
  spoilers' and the trim tabs' own hinge moments, a tab's own lift
  (but its float of the surface is flown), and the airframe's twist
  under aileron load (aileron reversal) are left out. Every hinge
  moment coefficient but the 172's elevator's and ailerons', every
  gearing, the PC-21's servo tab ratio and its booster are estimates
  (each aircraft's flight.toml and README); the 172's wheel travel is
  what owners measure, not a document's. The keys' and gamepad's force
  goes to the nose wheel's steering as it went before, as the pedals'
  share of their travel. The PC-21's automatic yaw compensation is a
  law of our own (tab angle in proportion to torque over dynamic
  pressure), as its real one is not published; its gain and both
  aircraft's rigging are set by `flight_rig` for one cruise (and the
  PC-21's climb), and the conditions they are rigged in are estimates
  for the PC-21. Geared (Flettner) tabs are flown as part of their
  surface's hinge moments, not each on its own, and the tab that moves
  with an airbrake is drawn but not flown. An airbrake is drag only,
  with no pitching moment of its own.
- **The 172's pitch and yaw** (`assets/aircraft/c172sp/handling_test.rs`,
  its README's Handling). Against the derivatives NASA Langley and the
  University of Kansas identified from flight, each at its own loading,
  the model's tail is too stiff in pitch (Cm_alpha +85 % against
  Langley's), its elevator too strong (+56 %), its fin too stiff in yaw
  (Cn_beta +78 %) with too little side force (-39 %); its pitch and yaw
  damping are right. Flight's own trim curves, which need no inertia,
  agree with its identified figures, so the gap is the airframe's, not
  the identification's. Taken apart, the model agrees with a handbook
  build-up and with NASA's full-scale tunnel test of a high-wing single
  (TN D-7149): the wing's and tail's lift slopes, the downwash at the
  tail (dε/dα 0.32, DATCOM 0.31) and the fuselage's moment (Munk's, which
  matches the tunnel's tail-off measurement; Multhopp's, about half of
  it, does not and was tried and taken out). The propeller's power
  makes the tunnel's airplane less stable (0.07 of the chord in
  -dCm/dCL from no thrust to climb), and the model hardly at all (0.004):
  the wing's turning of the slipstream is not modelled; at cruise it is
  worth a few per cent of the chord, by the tunnel's figures and by
  Langley's own idle-against-cruise runs, not the gap. The elevator's
  and rudder's effectiveness are Lowry and Polhamus's (NACA TN 3911) for
  their chord ratios, extrapolated past the chart; the fin's sideslip is
  DATCOM's sidewash correlation's (`Aircraft::sidewash`). The tests hold
  each gap at its present size.
- **Loading** (`sim/src/loading.rs`). Loads are point masses at their
  stations (a pair of seats or tanks two half masses). So the two sides
  always carry the same: a pilot alone in the 172S's left seat, which
  in the real airplane weighs the left wing down by about 180 N m (a
  77 kg pilot 0.24 m left of the centreline, half the engine's torque
  in cruise), and fuel burnt from one tank, are not modelled. The inertia of a
  loading is the reference loading's with its loads swapped for the new
  ones, so the empty airframe's own inertia never enters, but the
  reference's is Roskam's for a 172 at 2645 lb and the stations' heights
  and spans are estimates. The empty weight and arm are those of the
  handbook's sample airplane. Fuel is a load the pilot sets: the engine's
  burn does not lighten the aircraft or empty the tanks.
  `Aircraft::loaded`, which the handbook tests use, scales the inertia
  with the mass instead.
- **Integration** is semi-implicit Euler at 250 steps a second.
- **Instruments.** The airspeed shown (`ias`, and the HUD's) is
  calibrated airspeed, what an instrument without errors would show: the
  pitot-static system has no position error. A real one does, and it is
  largest slow and with flap: the 172S's indicator reads 51 knots at 57.6
  KCAS with 10 degrees of flap (POH figure 5-1). A handbook's KIAS must be
  converted with its calibration table before a test flies to it, as
  `handbook.rs` and `//session:takeoff_test` do.
- **The sky** (`sky/`, `render/shaders/atmosphere.wgsl`):
  - The haze is the same everywhere, falling off with height
    above sea level rather than above the ground, one layer of one
    OPAC type: no free-tropospheric or stratospheric background
    aerosol (OPAC's 0.018 of optical depth), no humidity growth of
    the particles, and its albedo and asymmetry are OPAC's at 550 nm
    at every wavelength.
  - The atmosphere is a sphere fitted to the ellipsoid at the camera, not
    the ellipsoid. Along a line of sight to the horizon from anywhere up
    to 100 km the two part by under 0.03 degrees of dip, under a pixel.
  - Light through the air is carried at sixteen wavelengths, within
    0.2% of the whole spectrum (Spectral accuracy, above), but surfaces
    are in three channels: their reflectance is taken as even across
    each channel, and the light a surface sends through the haze as a
    grey surface's would be. Light that is not the sun's (the moon's,
    the stars', the night sky's) is weighted across the wavelengths as
    sunlight is.
  - Scattering is single, plus Hillaire's approximation of all higher
    orders as isotropic. The ozone layer has Bruneton's triangular
    profile, not a measured one; above 86 km the air's density is the
    standard atmosphere's top layer carried on.
  - The ground the sky sees, for light it sends back up and below the
    horizon where no terrain is drawn, is a sphere at sea level of
    reflectance 0.15, not the terrain.
  - Refraction bends only the sun's and the moon's directions, and is the
    formula for an observer looking up through the whole atmosphere; it
    is held at its value one degree below the level for what is seen
    lower, as from an aircraft. Sunlight is not bent on its way through
    the air, and the sun's disc is neither flattened at the horizon nor
    darker at its limb.
  - The night sky's own light is Krisciunas and Schaefer's dark sky of
    22.0 V mag per square arcsecond at the zenith, grey: no Milky Way, no
    zodiacal light, and no airglow varying with the solar cycle. The air
    it lights is taken as lit evenly by it, and as scattering all it
    takes out. Light pollution is the sky's glow over the land's own
    lights (Night, below), within 64 km of the camera.
  - The moon is lit by the sun alone: no earthshine on its dark part, and
    no lunar eclipse. Moonlight has the sun's colour. Its brightness law
    leaves out the surge within 7 degrees of full. The moon casts no
    shadows.
  - A solar eclipse dims the sunlight everywhere by what is covered as
    seen from the camera, not by what is covered as seen from each point.
  - Stars are placed without annual aberration (20 arcseconds) or
    refraction, and their colours are black bodies.
  - Time before 1972 takes TAI - UTC as 10 s, and UT1 as UTC: errors of
    seconds in time, a few arcseconds in the sky. Polar motion is left out.
- **Clouds** (`clouds/`, `render/shaders/clouds.wgsl`,
  `cloud_march.wgsl`; World, "Clouds"):
  - Layers are the same everywhere, as a METAR's are: no fronts, no
    weather from data, no layer that lowers towards the coast. Only
    cumulus, stratocumulus, stratus and cirrus: no cumulonimbus, no
    towering cumulus, no altostratus or altocumulus by name, no rain,
    snow, virga or icing, and nothing of the cloud acts on the flight
    model: no updraughts under cumulus, no turbulence in them.
  - The water in a cloud grows at one rate for every kind, from one
    droplet size, and cirrus has one optical depth; a cloud's shape is
    noise held to its kind by a profile in height, not the outcome of
    convection: cumulus do not grow, rain or die by their own physics,
    only by the epochs of the noise.
  - The noise textures repeat, every 128 texels (5 km of columns for
    cumulus, 1.5 km of billows, 96 m of detail); each layer and epoch
    sees them from elsewhere, and the weather map, which does not repeat,
    decides where cloud is. A cumulus's tower stands along the camera's
    vertical, not each place's: 12 m of lean at the top of a 1.5 km tower
    50 km away. The weather map is 300 km across; beyond it a layer is
    its mean cover everywhere.
  - The CPU's field, which the visibility, the ceiling and the sun at
    the aircraft come from, has no erosion: the drawn cloud is less at
    its edges than the reported one, the same inside it. And the CPU's
    sun at the aircraft is marched through the whole field, the GPU's
    light through the columns read linearly: the two differ at an edge.
  - The light is approximated: the march towards the light is four
    samples over 240 m and one at 1.5 km standing for a kilometre (two
    and that one where less than 0.7 of what is behind still shows), and
    sees nothing else; the moon's light is marched along the sun's path;
    the light from around a sample is worked out again only every 30 m
    of height or 300 m of the ray, and taken as even, from the layers above and below on average and not
    from the clouds there; and there is no light from one cloud onto
    another but through those averages. A layer does not shadow another
    except through the sun-shadow table where it falls on the ground.
  - The light from the layers above on the sky, the haze, mirrors and
    the ground's diffuse light is the layers' average, not where the
    clouds are: a hole in a broken layer does not brighten the sky's
    light on the ground below it, though the sun through it does.
  - Cloud shadows on the ground come from the heightfield's ground,
    60 m apart within 7.7 km of the camera and 480 m beyond, 61 km out,
    marched without the detail: their edges are softer than the clouds'.
    Beyond the heightfield the ground is lit by the layers' average.
  - The marine layer is worked out over the heightfield's coarse level
    around the camera, 123 km across and 480 m apart: a gap narrower
    than a couple of points is not seen, and beyond the level there is
    no marine layer at all, so from high up its deck ends 61 km off. Its
    sea is water the wind has crossed 40 km of, so on a wind off the
    land it has none. The heating that burns it off is one figure for
    every land and every coast, the bay's water counts a fifth of land,
    and its inversion and thickness are one day's, not a forecast.
  - The clouds are kept from frame to frame (`cloud_resolve.wgsl`): a
    pixel's own ray comes every 16 frames, and in between it is what
    the frames before saw there, moved with the camera and the wind but
    not as the clouds change: a cloud changing faster than in a quarter
    of a second lags. Where the camera has just come to see past
    something nearer, or turned to see what it has not seen, the clouds
    are this frame's quarter-size rays spread over the pixels until each
    pixel's own ray comes, up to 16 frames: in a fast turn a band at the
    side it turns to is softer. A thin cloud before another is moved by
    one distance for both, and lags a little as the camera passes it.
    Where something near moves across the clouds, a propeller, what it
    uncovers is this frame's rays around until the pixel's own ray
    comes: faint lighter blades trail it.
  - The march's steps begin a share of a step in that changes from
    pixel to pixel and turn to turn, which the accumulation averages
    out; on a still the thin edges of near clouds keep a faint grain.
  - The noise is bytes and a GPU's filter weighs texels to its own
    precision, a part in a few hundred of a texel; the CPU's field
    filters the same bytes exactly: the instruments' visibility at a
    cloud's edge may differ from what is drawn by a few percent.
- **Water** (`render/src/water.rs`, `render/shaders/water.wgsl`):
  - Waves are normals on a flat surface, not displaced geometry: the
    horizon is a straight line however high the sea, a crest does not
    hide what is behind it except as the seen-slope remap stands for it
    on average, and from a few metres the surface does not rise and
    fall. Displacing it would take the terrain's water drawn as a mesh
    of its own, fine near the camera and coarse away (a projected grid
    or a quadtree of its own), evaluating the same bands in the vertex
    shader, with the land's skirts and the aircraft's shadow made to
    meet it; the shading would stay as it is.
  - Waves shorter than 25 cm are never drawn, only shaded statistically:
    no single capillary ripple or sparkle close by.
  - No swell: waves from distant storms are not a function of the local
    wind, and there is no data for them. With weather from data, swell
    would come as a height, period and direction and be added as a
    narrow spectrum of its own (Ochi and Hubble, 1976).
  - The water is deep: waves do not feel the bottom, though the south
    bay is a few metres deep, where they would be shorter and steeper
    (TMA, Bouws et al., 1985); the tiles give no depth.
  - The spectrum is Elfouhaily et al.'s, its short-wave part multiplied
    by the Pierson-Moskowitz cut-off as published implementations do (as
    printed it grows without bound towards long waves), and scaled to
    Bréon and Henriot's slope variance: below 3 m/s the spectrum alone
    would have up to twice as much. The waves' directions are folded to
    travel downwind; the spectrum's spreading is the same both ways. They
    move by the dispersion relation with standard gravity everywhere,
    0.14% off the true speeds at the equator and poles, so that a
    wave's phase is the same wherever it is worked out.
  - The fetch is counted on the heightfield's coarse level, 480 m
    apart, over the tiles' water, straight upwind, and out to 2,000 km;
    beyond the level, 61 km from the camera, the sea is fully developed,
    where nothing is drawn anyway. Waves are drawn for the wind at 10 m,
    which is the weather's one wind down to the ground.
  - The statistics' slopes are a Gaussian fit: Bréon and Henriot's
    skewness and peakedness are left out (a few percent of the glitter).
    The drawn waves' slopes are a sum of some 300 waves a band, near
    Gaussian, and the mixing of two regions at a face leaves out the
    slope of the mixing itself, small over 16 of the band's longest
    waves. A band's waves move as one wave of its middle wavenumber
    would, to first order: those across the wind keep half their speed
    and more, too slow.
  - Drawn waves shade the sky they mirror darker than the statistics
    do close to the horizon and brighter looking down: over a patch of
    them, 10.3 m/s, -24% at 3° below the horizon, -13% at 6°, +5% at
    20° (the waves summed as plane waves before the tiles: -22%, -10%,
    +8%). `seen` moves the slopes towards the eye for the crests in
    front, but the drawn waves' shadows on each other and the
    statistics' masking are not the same at grazing views; the
    patch's test holds 20° and 45° only, and `//app:water_test` holds
    the page to within 15%.
  - Above about 15 m/s the slope and whitecap fits are carried beyond the
    winds they were measured in. Whitecaps are where the sea is highest,
    taken as Gaussian, not where waves break; they neither drift nor
    fade behind a breaking crest, and foam is the same white at every
    age, Koepke's average. A calm sea keeps Bréon and Henriot's
    intercept, σ² = 0.004, the roughness their calmest seas had; no other
    floor is added.
  - Every water is open ocean of 0.2 mg/m³ of chlorophyll, at 35 ‰ and
    15 °C: the tiles do not say which water is a turbid bay, a lake or
    the sea, so San Francisco Bay is drawn blue, not its real greenish
    brown, and lakes salt. The water is deep: no bottom shows through.
    The light from below is taken as even in direction under the surface.
  - Nothing but the sky is mirrored: no terrain, no aircraft, and no
    stars as points. Near a shore or under hills the water mirrors sky
    where it would mirror land. To have the terrain, the scene would
    need its water drawn in a pass after the rest, reading the resolved
    scene and its depth (screen-space reflection, which misses what is
    off the picture), or a second drawing of the terrain mirrored in the
    sea's plane, which doubles the triangles, a budget of about 1.4
    million more; both blurred by the slopes as the sky is.
  - The quadrature mirrors a sky that varies with direction to within
    about 10% of the integral over the slopes (2% for the glow about the
    sun); the total share of the sky is exact but for taking the slopes
    as even with their spread along the line of sight (under 1%).
  - Facets that would mirror the water itself are counted as hidden, as
    single-scattering microfacet theory has it: light bounced from wave
    to wave is lost, a few percent of the reflection in strong wind.
  - The sky the water mirrors is that of the atmosphere's sphere at the
    camera, as everything else's is, with the water's height above sea
    level; the sun's and the moon's light on the water is worked out at
    the terrain's vertices, as the land's is.
- **Shores** (`tiler/src/hydro.rs`; Terrain tiles, "Water"):
  - There is no tide. The sea stands at mean sea level, taken as the
    EGM2008 geoid, which on this coast is true to a decimetre or two.
    What the tide covers and uncovers is drawn as it is at mean sea
    level, always.
  - A tile's sample is ground or water and nothing else. Tidal flats,
    salt marsh and salt ponds are landmarks to a pilot, and are drawn
    as grass, grass and blue water. OpenStreetMap has them
    (`wetland=tidalflat`, `wetland=saltmarsh`, `landuse=salt_pond`; in
    the bay only 112 flats are mapped, so mud would rather come from
    "on the sea's side and above sea level"), and the shore file could
    carry them. Drawing them needs a kind for every sample: a third
    plane in the tile format (`terrain/src/codec.rs`), a rule for
    halving a plane that cannot be averaged, four more bytes in the
    terrain's vertex, and colours in `terrain.wgsl`, the ponds' from
    their salinity, which nothing mapped gives.
  - A still water's level is one survey's, on the day it flew: a
    reservoir is drawn as full as it was then. A water whose outline
    holds no surveyed sample, smaller than 10 m or outside the survey,
    is left out (712 of 11,679 in the bay area), as are 8 whose
    outlines do not close.
  - A tidal slough or river mapped as an outline on the land's side of
    the coastline, and not tagged tidal, keeps the level the survey
    flattened it at, which at low tide is up to a metre below the sea
    it opens into: a step in the water where they meet. Only 53 waters
    in the bay area are tagged tidal. Raising such water to sea level
    needs to know that it connects to the sea, which the outlines do
    not say and a search over the grid would.
  - A running water takes the survey's heights under the map's outline.
    Where the outline is wider than the water was, it runs up the bank
    or over the foot of a levee.
  - The `world` set knows none of this: its water is ETOPO's ocean and
    the lakes of a table, 600 m to a sample, and everywhere outside the
    bay area a lake is land.
  - Three islands of the Delta, 78 km², are dry ground metres below
    sea level with nothing a sample wide between them and the river:
    right as drawn, but the flight model's ground has no levee there
    either.
- **What buildings are made of** (`building::look`; Buildings, "What
  they are made of") is chosen by region, from `assets/buildings/
  styles.json`, a region a box of latitude and longitude with its
  shares. There is one region, `default`, everywhere: its homes' walls
  and roofs are the Pacific census division's (EIA's RECS 2024), its
  low-sloped roofs fitted to what Berkeley Lab measured over San
  Francisco and San Jose; elsewhere they are not right, and a region of
  its own is an entry in the file. Estimates still: how colours share a
  material, offices', flats' and sheds' walls (EIA's CBECS gives
  commercial walls by region, not read yet), the materials' colours but
  shingles' and a cool roof's, and how large a house is. A dataset of
  roof albedo per place that would check the roofs where they are, CC
  BY 4.0, covers San Francisco only: Yi et al., Sci. Data 12:789
  (2025), one 1.47 GB GeoTIFF at 0.6 m (Figshare 27850965), learned
  from Berkeley Lab's own 2009 roofs, so no independent check of them;
  not pinned.
- **Landmarks** (`landmark/`, `surveyor/`, `modeller/`; Landmarks,
  below). One bridge is drawn; nothing is flown into yet: a landmark
  has no collision shape, and an aircraft flies through it.
  - A landmark's shadow reaches 24 km from the camera and no farther,
    fading out from 19 km to 23 km along the cascade's axes: a deck 12 m wide is under a pixel from
    there. What casts into a cascade is what can shade it, at any
    distance: its cube swept towards the sun as far as a shadow from a
    caster's top can reach the lowest ground there is, and with the sun
    under two degrees without end (`app/src/casters.rs`). The bridges
    cast into the three finest cascades only.
  - The shadows' edges are as sharp as a cascade's texels and its
    filter make them, three or four texels: 7 cm close by to some 80 m
    at 20 km. The sun's own penumbra, a hundredth of the distance from
    what casts the shadow, is not drawn: a deck's shadow on the water
    15 m under it should blur over 14 cm, and is as sharp as the
    cascade. Within 150 m the cascades' texels are up to three of the
    cockpit's pixels, and an edge along a texel row steps.
  - The sky a landmark's vertex sees is reckoned from the landmark
    alone: the terrain hides none of it, nor do other landmarks, and
    the ground and the water under a deck are lit by as much sky as in
    the open, as is the aircraft under one. The light from the ground on
    a deck's underside is not lessened either. The bake is per vertex,
    so it is as coarse as the mesh: a long face with no vertices between
    its ends is shaded from them.
  - A part's thinness in a shadow map is reckoned square to its axis
    and the sunlight, as in the picture; a faint part behind another
    faint one, from the sun, is shaded by it as well as the other way
    round.
  - A bridge's lights are its roadway heads, under the ends of its
    poles' arms, and the channel's navigation lights of 33 CFR 118.65
    under its longest span, taken to be the channel (Night, below).
    Nothing of a landmark, its lights included, is mirrored in the
    water.
  - What a bridge's description does not hold is filled by the rules of
    `landmark/src/girder.rs`, each marked as a rule in the plan the
    build writes: the piers no survey saw (74 of the Dumbarton's 84),
    the depth and shape of the girders, the shape of the piers, which
    are two round columns under a beam whatever the real ones are, and
    of the poles. There are no bearings, joints, signs, fenders, or
    railings one can see through, and the main unit's steel boxes are
    one body. A line painted on the road that is not parallel to the
    axis is refused, not drawn bent.
  - The road on the ground meets a bridge's deck where the survey
    found the deck to end (Roads, below), and the deck is eased to the
    ground there over its last 10 m: the lidar's deck is moved by a
    few decimetres where the terrain, smoothed over 10 m samples, is
    off the real causeway. The road's width and lanes before the deck
    are the rule's for its class, not the deck's.
  - The list of landmarks is one file; it is laid out to become pages
    along the terrain index's tree (`landmark/src/index.rs`) and is not
    one yet.
  - A level of detail is chosen from the distance to a box about the
    whole landmark, so a long bridge seen end on is drawn finer at its
    far end than it need be.
  - No lidar has the middle 440 m of the Dumbarton Bridge, the channel
    span included: every survey of the bay stops about a kilometre
    from each shore. The deck's height there is interpolated and may
    be 1.75 m off; its piers there are not known at all.
  - The 2010 Dumbarton bridge check reads NAD 83(NSRS2007) as
    NAD 83(2011) (`surveyor/src/datum.rs`): up to about a decimetre
    along the ground and a couple of centimetres in height. The
    National Geodetic Survey publishes the difference as grids
    (NADCON 5). The bridge check only uses
    the heights of a near-level deck; the surveyor refuses to place
    anything by it.
  - OpenStreetMap's positions have no epoch and no stated accuracy.
    They say where to look for a deck in the lidar and what runs over
    it; where the lidar has a hole, the mapped line is all there is,
    moved sideways by what the survey found at the hole's ends (1 m
    here).
  - Mean sea level is taken as the EGM2008 geoid where a bridge's
    clearance above mean high water is checked: true to a decimetre or
    two on this coast.
- **Roads** (`road/`, `paver/`, `render/shaders/roads.wgsl`; Roads,
  below). Drawn, not driven on: no vehicles, and the flight model's
  ground knows nothing of them.
  - **Bridges are the map's and the rules'** (Bridges, below): every
    deck is a girder or slab deck, whatever it is; towers, cables,
    trusses, arches and movable spans are not made, and 182 decks are
    named so in their summaries (the Golden Gate, Richmond-San Rafael
    and Carquinez bridges among them, and El Camino Real's concrete arch
    over San Francisquito Creek). Lidar sets the heights of 19 decks,
    those the pinned tiles of the 2025 survey cover; the others' are
    rules. The terrain is 3DEP's bare earth at 10 m, which smooths an
    embankment's crest by a metre or more, so a deck that must clear a
    freeway is carried on over its approach until a 6 % grade comes
    down to the drawn ground, on fill where it is no higher than 3 m
    over it and on piers where it is higher, which some real
    embankments are. An embankment's end at the abutment is upright,
    not a spill slope, and its sides are grass, not what the ground
    beside it is. Where the road on the ground ends at a junction
    first, the deck comes down steeper at its end: 494 decks have grades
    over the rule's 6 %. Decks cast the sun's shadow only to 900 m from
    the camera and only from parts at least a texel thick; the sky's
    light under a deck is not lessened, on the ground or on the deck
    below. Small streams are not drawn as water: the map has them as
    lines with no width, and many, San Francisquito Creek among them,
    run dry in summer. Where a ramp leaves a viaduct the viaduct's
    barrier runs on across the ramp's roadway. Bridges are made for the
    box of the `bay_area` terrain only.
  - **Widths are rules** for all but 0.5% of ways (the `width` tag);
    lanes are tagged on nearly every motorway and on a tenth of
    streets. A rule's width is a design standard's, and built roads
    fall short of it: where a freeway's carriageways are mapped nearer
    each other than the standard's shoulders allow (State Route 84 at
    the Dumbarton Bridge, 12 m apart and 17 m wide by rule) they
    overlap, and the one drawn on top hides the other's inner edge. The
    parking lanes that make a street 34 ft wide are an assumption with
    no source read (`road/src/rules.rs`).
  - **Paint is by rule from the class and the number of lanes**: every
    lane the same width, the centre in the middle, a double solid centre
    line everywhere, lane lines of the fast pattern on motorways and
    trunks and of the slow one elsewhere. No turn lanes, tapers, gores,
    stop lines, crossings, arrows, words, raised markers or kerbs. Paint
    stops for the width of any road that joins or crosses, which is
    more than a real junction takes out of a through road's lines.
  - **A road is a line with a width**: no squares, car parks or other
    areas (`area=yes` and everything mapped as an outline are left
    out), no widening at junctions, and a divided road is two lines
    with whatever the terrain has between them, not a median. Raceways
    are left out.
  - **A road lies on the ground as drawn**, so across a slope it is
    tilted as the hillside is, not cut level into it, and its length is
    measured on the ellipsoid, not up and down the grades. A tile's
    table has one length for a degree of latitude and a straight line
    between its southern and northern lengths of a degree of longitude:
    right to 0.01% in the finest tiles and 1% in the coarsest, where a
    road is under a pixel wide.
  - **Lesser roads go early.** A class is drawn to where a pixel is half
    the sample spacing of the coarsest level that holds it: streets to
    19 m, service roads and tracks to 9.5 m, paths to 4.8 m, a third to
    a half of a pixel wide and not the sixteenth at which they would
    vanish of themselves. Holding them further out would make the
    coarse tiles megabytes. A city from 15 km and more lacks its grain.
    And a class appears late where its tile does: detail pops in as
    finer tiles arrive, the terrain's own rough edge.
  - **Railways** are one track to a way, in ballast, with two rails:
    no ties, no points, and light rail that runs in a street is drawn
    in ballast all the same. Trams and cable cars are left out.
  - **One jurisdiction to a build**: every way of the extract is taken
    to be California's. An extract that crosses a border needs the
    jurisdiction per way, from the boundaries the map has.
  - **Towards the horizon**, where a pixel is longer on the ground than
    2.8 terrain samples, a road is no longer a line but its share of
    the ground, in cells of four samples and coarser: a grey tint that
    is right on average and has no edge. At a tile's edge that share is
    read from one tile only.
  - **OpenStreetMap's positions** are good to a few metres, and nothing
    moves a road onto the lidar's or the terrain's own idea of where it
    is: a road beside water can lie partly in it, and is then drawn
    only as far as the ground is dry.
  - **At night** roads are lit by rule (Night, below); paint has no
    retroreflection, and there are no cars' lights.
  - **Airports** (Landmarks, "Airports"). Palo Alto and San Carlos have surveyed buildings and pavement.
    - Its lights are drawn at night (Night, below), their places by
      rule; the fixtures' bodies are not drawn: edge lights, the boxes
      of the glide slope indicators.
    - Not made, because no source has them: taxiway edge lines, the
      marks of the tie-downs (the map has their places, not which way
      they lie), signs, the segmented circle the record says the
      airport has and nobody places, fences (mapped, and there is no
      material that is neither a wall nor nothing), parked aircraft,
      vehicles, trees. The touchdown zone markings of a precision
      runway are not generated; Palo Alto's has none.
    - The outlines of the runway's numerals are the generator's own,
      to the proportions of the FAA's figure, which is a drawing and
      not data. The lights' places are rules of the FAA's circular,
      AC 150/5340-30J, which `landmark/src/aerodrome.rs` cites
      paragraph by paragraph; no survey of the fixtures was had.
    - All the pavement is taken to be of the runway's surface: lidar
      does not tell asphalt from concrete. It is found by how little
      of the lidar's pulse it sends back, so pavement much lighter
      than the runway's is missed and dark bare soil joined to
      pavement would be taken for it. Roads and car parks inside the
      airport's mapped outline that join its pavement are drawn as
      pavement; the public roads outside are not drawn.
    - Rubber where aircraft touch down, oil under the tie-downs, cracks
      and patches are not drawn: the pavement has the shared
      materials' mottling and its paint is worn unevenly, both by
      earth-fixed noise.
    - A building whose outline is not nearly a rectangle gets a level
      roof, whatever the lidar has. So does a roof that fits no simple
      shape, at the height nine tenths of it are below: the control
      tower is its mapped outline 12 m high, with no cab, gallery or
      aerials. Walls have no doors
      or windows. A wind cone hangs level to the east whatever the
      wind. The beacon's mast is a pole, whatever it is.
    - The pavement is on the terrain the simulator draws, which here is
      3DEP's at 10 m and is within half a metre of the lidar's runway
      (`//assets/airports:kpao_test`). It is not the lidar's surface:
      a kerb, a crown or a drain 10 m samples do not hold is not there.
      At San Francisco that terrain steps a metre and more between
      neighbouring samples along the runways, so the pavement's 1.6 m
      level is on the finest lattice, 493,744 triangles where a smooth
      ground would allow a coarser one: until the runways are cut into
      the terrain, the near half of the airport seen from a final costs
      several times what the view needs.
    - An aircraft parked at the pavement's edge, not wholly on it, is
      no hole in it and stays out of the pavement, in its own shape.
    - The pavement is a mesh of each landmark's (`landmark_paving`):
      where two airports' pavements overlap, both are drawn, blended
      one over the other.
    - What the airport costs is timed only on the GPU worker, which
      others share (then `//gallery:gpu_time`, now `//gallery:bench_worker`; Performance). With the clouds
      in, the least of three runs' medians with the GPU at full clock
      (2026-11-27): the start on the runway takes 4.6 ms of its RTX
      3060 a frame at 1280 by 720, where the airport's own sheet of
      shapes took 6.5; the cockpit's view 4.3 against 5.7, and 2.7
      against 3.5 at 640 by 480. At 640 by 480 on the runway the scene's
      pass took 2.7 ms either way in those runs, and 1.4 against 2.5 in
      earlier ones: the worker's times are not finer than that. No
      device's benchmark in `perf/` has the airport in it yet.
    - FAA positions are read as NAD 83(2011): the record does not say
      which adjustment of NAD 83 a survey used (`landmark/src/faa.rs`).
- **Shadows**: terrain finer than the heightfield's 60 m casts none, nor
  terrain more than 46 km away towards the sun; the terrain is in none of
  the shadow maps, so a levee or a building's lidar ground casts no
  shadow of its own; the moon casts none. Buildings' shadows: Landmarks,
  above.
- **Exposure**: the eye's quick adaptation is modelled, its slow dark
  adaptation over tens of minutes is not. How much of Ferwerda's
  darkening of night is shown, three quarters, is a choice for a display
  of 100 cd/m² (`render/src/metering.rs`), as is where the tone curve's
  toe begins. The eye adapts to the picture as a whole: a town far
  brighter than the bay and the sky beside it is not seen with an eye
  adapted to each in turn, as a real one would. It adapts to a flashing
  light at its mean, not to each flash as it comes, which an eye does in
  part; it adapts to the lights' veil in the middle of the picture,
  where the eye is taken to look; and it keeps the lights, the aircraft's own and their glare, out
  of the night's cap on the brightest. The landing light on a landmark
  is counted among the brightest, being rare.
- **Night** (Night, below):
  - *Where the lights come from.* Mapped `lit` tags establish whether a road of a
    supported class has lamps. Elsewhere the build uses the buildings
    around the way and a fixture schedule for its class. Municipal heads
    use the midpoints in Albany's street-lighting evaluation, ramps use
    Caltrans's interchange design, and all heads share Caltrans's 3,000 K
    white. Each lit way contributes light to nearby mapped buildings,
    parking and commercial land. Their relative weights and Tucson's
    estimated ratio of other light to street light are estimates for places
    without local inventories. The independent VIIRS test checks the
    resulting radiance of five suburbs and downtown San José. It is all
    one white, and all of it Lambertian light from the ground: a
    building's walls and windows, and light sent up directly by
    fixtures that are not full cutoff, are not modelled, and nor are
    cars, signs and floodlights as such.
  - *One jurisdiction.* The street lights' table is one for the
    picture, the jurisdiction of the tiles of roads that arrived (a
    tile says whose rules made it).
  - *Pools of light* are on the ground the road lights and within the
    reach of its cell (two samples of the tile beyond the pavement);
    they light the ground as matt, light no landmark and cast no
    shadow; a head's light is not stopped by anything. Where a pixel
    is long they become their mean over the road's band, drawn as the
    land's points at a reflectance of 0.1, not the ground's own.
    Freeways are unlit between their interchanges, as Caltrans's are;
    cars' headlights, which light a freeway seen from the air, are not
    modelled.
  - *Lights drawn as points* are the airport's, the bridge's, the
    obstacles' and the aircraft's own: a road's heads are seen only by
    the light they shed, which is right for full cutoff heads seen
    from above and wrong for an eye below them, on the ground or
    flying lower than the heads. Their glare is CIE 146's for one eye
    of 25, the same for every viewer, and is hidden where the light is,
    not where its veil falls: a veil is in the eye. A light in haze has no halo of its own
    scattered light. Flashes are drawn by Blondel and Rey for at least
    0.1 s (`lights::fixture`).
  - *The land's points* are a statistical pattern on the noise lattice,
    not the real windows and lamps; seen from close by they lie on the
    level ground, not on walls or at a lamp's height.
  - *The sky's glow* is single scattering of the land's light, which is
    taken as Lambertian and blurred over about four times a point's
    height; light that leaves the ground near the horizontal and
    carries far, and light scattered more than once, are left out: so
    the low air over the dark marsh beside a lit town stays dark, and
    the glow near the horizon ends at an edge sharper than a real one
    (`kpao-short-final-night`, `kpao-runway-night`). Only land within
    64 km of the camera counts, at 1.2 km.
  - *Apple Park* uses circular sections of the measured roofs. Four equal
    floor heights and 1.8 m deep, 0.3 m thick shading blades approximate
    the glass facades. Glazing has uniform warm interior luminance
    (12, 9.5, 7 in the renderer's linear RGB luminance units); room
    occupancy, individual luminaires and glazing transmission are unresolved.
    The park has simplified crowns at lidar peaks and an equal-area circle
    for Duck Pond. Paths use the ordinary map layer. Underground rooms,
    park pavilions and the individual solar modules are omitted.
  - *The KGO towers* have the taper and orientation measured in lidar.
    The lattice uses regular X-bracing, with leg diameter one twenty-fifth
    of a base side and braces half that diameter. Each concrete pedestal
    is as wide as its measured height. Paint colours are approximate.
    The narrow service embankment uses the ordinary terrain.
  - *Obstacles* generally stand where the FAA's file puts them (20 ft to a mile),
    their lights at the heights its height above ground gives, on the
    drawn ground; intermediate levels of lights are a rule, Figure A-6
    of AC 70/7460-1N not having been read; flood-lit obstacles have no
    light drawn. The FAA promises no archive of the file: it is pinned
    to a cycle the Internet Archive also holds, the same bytes, and if
    both go the build stops at the download
    (`third_party/faa_dof/MODULE.bazel` says how to repin).
  - *The aircraft's lights* are at the regulation's least intensities;
    the landing and taxi lights' places and beams are rules; the
    landing light lights the ground and landmarks but not the aircraft
    itself, and the aircraft's lights cast no shadow. The cockpit has
    no panel, so two keys stand for the five switches.
  - *Where there is light*: only the bay area's tiles of roads have the
    land's light. Elsewhere on earth nothing is lit but obstacles,
    airports and bridges with lights in the build, which today are in
    the bay area too.

## Credits

Open **Credits** in the simulator for the data sources and their licences.
See the [credits guide](credits/README.md) for attribution, derived data, and sources with unresolved licence terms.

## Layout

| To find | Open |
|---|---|
| Flight dynamics, aircraft systems, and model tests | [Flight model](sim/), [flight tests](flightlab/), [aircraft data](assets/aircraft/README.md) |
| Controls, flight state, and instruments | [Controls](input/), [flight session](session/), [instruments](app/src/instruments.md) |
| Native program and Steam Deck installation | [Native guide](native/README.txt), [Steam Deck guide](deck/README.txt) |
| Browser application and public site | [Application](app/), [web files](web/), [server](server/), [deployment guide](deploy/README.md) |
| Coordinate systems and elevation data | [Geodesy](geodesy/), [tile formats](terrain/), [tile generator](tiler/) |
| Airports, buildings, bridges, and roads | [Source assets](assets/), [survey tools](surveyor/), [landmark models](modeller/), [road tiles](paver/) |
| Sky, clouds, lights, and sound | [Sky](sky/), [clouds](clouds/), [lights](lights/), [sound](sound/) |
| Graphics and visual tests | [Scene](scene/), [renderer](render/), [gallery](gallery/), [performance data](perf/) |
| Data sources and licences | [Source records](third_party/), [credits](credits/) |
| Development rules | [Contributor guide](CONTRIBUTING.md), [project rules](CLAUDE.md) |
