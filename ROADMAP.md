# Roadmap to photorealistic rendering

What has to exist before this simulator's picture can stand next to
Microsoft Flight Simulator 2024's. It covers rendering, the data rendering
depends on, and the infrastructure both need. Flight dynamics, systems,
avionics, audio and multiplayer are out of scope here.

Sizes are rough judgements, not estimates: **S** days, **M** weeks,
**L** months, **XL** open-ended, because it is mostly content or data.

## What "on par" means, and what stands in the way

MSFS 2024's picture is the product of four things. Only the first is
mainly a programming problem.

1. **A renderer**: physically based lighting, atmosphere, volumetric
   clouds, water, vegetation, temporal anti-aliasing and upscaling.
2. **Imagery and 3D data for the whole planet**: sub-metre aerial
   photography, photogrammetry of hundreds of cities, and machine-learned
   buildings and trees everywhere else.
3. **Hand-made content**: thousands of airports, landmarks and aircraft
   built by artists.
4. **A streaming service** that delivers petabytes of it on demand.

Three constraints shape everything below.

- **Data licensing is the binding constraint, not code.** Public-domain
  data is excellent for the United States (NAIP imagery at 60 cm, 3DEP
  lidar at 1 m) and coarse elsewhere (Sentinel-2 imagery at 10 m).
  Sub-metre imagery and city photogrammetry for the rest of the world are
  commercial. Parity over the Bay Area is a rendering project. Parity
  over the planet is a data-acquisition project.
- **The browser sets a ceiling.** WebGPU has no hardware ray tracing, so
  ray-traced shadows, reflections and global illumination have to be
  approximated. Memory is capped at a few gigabytes, and everything is
  downloaded, so texture and geometry budgets are a fraction of a native
  title's.
- **Content does not come from engineering.** Detailed cockpits, airports
  and landmarks are artist-years. The roadmap builds the pipelines; it
  cannot build the content.

A useful intermediate target: **photoreal from 2,000 ft and above over
the Bay Area, in any weather and at any time of day.** That is reachable
with public data and is where milestones 0 to 6 lead. Close-up realism on
the ground and world-wide coverage come after, and cost far more.

## Where we are

- Terrain: world at 600 m, Bay Area at 10 m, streamed as tiles, drawn
  with level of detail, coloured by height and slope. No imagery.
- Water: a mask, flat, with sky reflection and sun and moon glint.
- Sky: a physically based atmosphere (Hillaire 2020) from the ground to
  space, with aerial perspective; the sun, the moon and 9,096 stars
  where they are at the flight's time and place. No clouds.
- Aircraft: the Cessna 172S, loaded from glTF, with flat
  metallic-roughness materials and moving control surfaces, propeller,
  wheels and gear legs. No cabin interior, opaque glazing, no propeller
  disc. A second model (Pilatus PC-21) exists on a branch.
- Lighting: the sun and the moon through the air, ambient light from the
  sky's computed irradiance and the ground. The terrain shadows itself
  from a heightfield marched towards the sun; the aircraft shadows itself
  and the ground from a shadow map. No ambient occlusion; no
  anti-aliasing beyond 4x MSAA.
- Pipeline: the scene is drawn in linear light and physical units into a
  16-bit float target, then exposed as a light meter and an adapting eye
  would have it, with night vision, and tone mapped with the ACES curve. Depth is reversed floating point.
  A frame is a list of named passes that report their draw calls,
  triangles, the bytes they write, how much each draw shades and with
  how large a shader, the memory held and, where the browser has
  timestamp queries, their GPU time.
- WebGPU only. A browser without it is told so and nothing is drawn;
  the WebGL2 fallback of the first versions was removed.
- Controllers: flown with the keyboard or a gamepad through the
  browser's Gamepad API, from one table of bindings. Tested with the
  mapping's own tests and made-up pads in headless Chrome. A pad the
  browser does not report in the standard layout is set up on the page,
  control by control, and its layout kept. Not there: rebinding on the
  page, a table of known layouts with anything in it, several devices
  flying at once (a joystick with a throttle quadrant and pedals), rumble.
- The page is tested in headless Chrome, on a rented GPU or a software
  one, against reference pictures, and every scene's counts are held to a budget by
  the build. A benchmark page, `/bench`, times the same scenes on a real
  GPU, and the build predicts each scene's GPU time on that device from
  its counts. No device has been benchmarked yet: performance has still
  never been measured on a real GPU.

## Milestones

Each depends on the ones before it unless noted.

### 0. Foundations (L)

Nothing below can be judged without these.

| Item | Why | Size |
|---|---|---|
| ~~Render tests on a real or software GPU, with reference images~~ | Done on a software GPU: `//gallery/...` | M |
| ~~Make WebGPU the primary path; decide what WebGL2 keeps~~ | Done, then WebGL2 removed: WebGPU only | M |
| ~~HDR linear pipeline: physical light units, exposure, tone mapping~~ | Done | M |
| ~~Reversed floating-point depth on WebGPU~~ | Done | S |
| ~~Frame graph and GPU timing~~ | Done but for the measurement itself: passes are a declared list with counts, memory and GPU timestamp queries; scenes have budgets the build enforces; `/bench` times them on a real GPU and a model predicts GPU time from counts. Still to do: run `/bench` on the laptop and commit the result, then check the model against it. Budgets are per scene, not yet per pass | M |
| Worker threads for tile decoding and meshing | Loading must not stall frames | M |
| ~~glTF loader with PBR materials and node animation~~ | Done for flat materials and rigid nodes (`model/`). Textures, skinning and keyframe animation are not read; nothing uses them yet | M |
| Compressed textures (KTX2 / Basis) through the Bazel pipeline | Texture memory is the scarcest resource in a browser | M |

Exit: the Cessna model flies over the terrain at a measured 60 fps on a
mid-range laptop GPU, with a reference-image test guarding it.

### 1. Sky and light (L)

The largest single step in perceived realism, and independent of data.

| Item | Size |
|---|---|
| ~~Physically based atmosphere: precomputed scattering, aerial perspective~~ Done: Hillaire 2020, coefficients from published spectra | M |
| ~~Sun, moon and stars from date, time and position~~ Done, within 0.01° of JPL Horizons | S |
| ~~Sky as the light source: image-based ambient and reflections~~ Done for the sky's irradiance by height and sun angle and mirrors of the sky-view table; ambient light is not directional beyond sky above and ground below | M |
| ~~Shadows for terrain and objects~~ Done another way than cascades: terrain from a heightfield marched towards the sun, the aircraft from its own shadow map. Still to do: shadows of terrain finer than 60 m | M |
| Ambient occlusion (screen-space, horizon-based) | S |
| ~~Auto-exposure and night adaptation~~ Done: a percentile light meter, an eye's quick adaptation, night vision | S |

Exit: sunrise to night at any place and date looks right against
photographs, with the terrain shadowing itself.

### 2. Ground from altitude (L, plus XL for data beyond the US)

| Item | Size |
|---|---|
| Imagery tile layer built by Bazel from NAIP (US) and Sentinel-2 (world) | L |
| Colour balancing across acquisition dates; shadow and cloud removal | L |
| Virtual texturing or clipmaps to stream imagery within a memory budget | L |
| Terrain normals from neighbours; normal maps for detail below mesh resolution | M |
| Continuous level of detail with morphing, replacing pops and skirts | M |
| Finer terrain where it exists (3DEP 1 m lidar) as deeper tile sets | M |

Exit: the Bay Area from 2,000 ft is recognisable street by street. This
is the first point at which screenshots invite comparison with MSFS.

### 3. Water (M to L)

| Item | Size |
|---|---|
| Ocean waves (FFT), foam, shore break, depth colour from bathymetry | L |
| Reflection and refraction (screen-space plus sky) | M |
| Lakes and rivers from vector data, at imagery resolution | M |
| Wet and tidal shorelines | S |

Bathymetry is already in the ETOPO source and discarded by the tiler.

### 4. Ground up close (L to XL)

Aerial imagery turns to blur below a few hundred feet. MSFS hides this
with generated detail.

| Item | Size |
|---|---|
| Land-cover classification layer (ESA WorldCover, 10 m) | M |
| Detail materials blended over imagery by class: grass, rock, sand, crops | L |
| Trees and forests: instanced, placed from land cover and canopy-height data, with wind and impostors | L |
| Grass and ground cover near the camera | M |
| Seasons and snow cover | L |

#### Proposed vegetation pipeline and Deck prototype

Build one deterministic population of trees and derive every drawing distance
from it. A street tree should keep its position, crown width and silhouette
when viewed from a parked aircraft, a low pass and a distant hillside.

**Source hierarchy.** Keep inventory points (trunks), measured canopy
(cover and height), vegetation communities (species mix), and park or land-use
boundaries as separate inputs. Pin the date, license, datum and extent of
each source. Start with San Francisco Public Works street trees, regional
vegetation mapping and classified lidar where coverage permits. A tree can have
a measured position, a known species and an estimated height. Track those
independently. The 30 m Forest Service canopy product supplies a coarse
fallback for US regions with sparse observations. Park polygons supply context
for interpreting cover. Preserve fields, meadows, cemeteries and lawns inside
them. [San Francisco tree inventory](https://data.sf.gov/City-Infrastructure/San-Francisco-Street-Tree-Inventory/tkzw-k3nq)
· [Regional vegetation data](https://bayarealands.org/reports-maps-data/)
· [Forest Service canopy cover](https://www.mrlc.gov/data/type/nlcd-tree-canopy-cover)
· [California protected areas](https://calands.org/)

**Placement at build time.** Join inventory records to observed crowns using
distance, crown size and source date. Fill residual canopy according to its
measured cover fraction, height distribution and local community. Support
groves, isolated crowns, planted avenues and repeated orchard rows. Mask
water, building footprints, runway pavement, taxiways, courts and travel
lanes before placing trunks. Crowns may overhang streets. Give landmark-owned
trees explicit ownership, including cemetery plantings and rooftop gardens.
Use world-coordinate seeds, stable instance IDs and overlapping source tiles
with one owner per trunk. Bake root height against the same terrain datum as
the aircraft. Emit bounds that include the full crowns for visibility culling.

**Tree models.** Start with coast live oak, redwood, eucalyptus, Monterey
cypress, a deciduous street tree and palm. Specify height, trunk taper, crown
base, width, branching pattern, asymmetry and foliage density. Constrain those
parameters jointly so an old spreading oak and a young street oak differ in
more than scale. A small library of seeded variants per form shares geometry,
materials and lighting across WebGPU and native. Bake the low-detail forms
from the same variants. Keep seasonal tint and leaf retention separate from
evergreen species. Limit wind animation to visible nearby crowns initially.

**Drawing and streaming.** Choose detail by projected crown size. Use
instanced trunk and crown meshes nearby, coarse crown meshes or multi-view
impostors in the middle distance, and a parent-tile canopy surface with height
and coverage in the distance. Preserve skyline relief, clearings, fog response
and mean brightness across the transitions. Use hysteresis and compare short
dithered transitions against hard switches for shimmer. Favor opaque crown
geometry where overlapping alpha-tested cards cost more. Give detailed shadows
a shorter range than visible trees. Account for canopy already present in
ground colour or imagery before applying additional tint or shadow.

Package packed local positions, dimensions, form and seed in existing
spatial tile conventions. Keep parent cover visible while children stream.
Prepare child data off the render thread, cap upload bytes per frame and
resident memory, and prioritize terrain needed for flight. When the budget
runs out, defer detail. Avoid allocating a CPU object or issuing a draw call
per tree.

**First flight test.** Use a reproducible route from the Presidio across
Golden Gate Park to an urban street grid. Include a ground-level pan, a climb
and a fast PC-21 pass across tile edges. Compare the same saved flight with
vegetation on and off on the physical Deck at 1280×800. Record CPU and GPU
times, p95/p99 and longest frame, upload bursts, resident bytes and alpha
overdraw. Include silhouette checks at dusk, a top-down check for duplicate
crowns and a placement check for trees on pavement. Set the regional density
and memory limits from this flight before expanding coverage. Start with
visual trees. Near-ground collision, if desired, should query the same stable
trunk instances independently of drawing distance.

### 5. The built world (XL)

| Item | Size |
|---|---|
| Buildings generated from footprints and heights (Overture, OSM, Microsoft footprints) | L |
| Roads, bridges, power lines, rail from vector data | L |
| Airports: runways, taxiways, aprons, markings, signs and lighting from open data | L |
| Terrain flattening and blending under airports and roads | M |
| Night lighting of roads and buildings | M |
| Photogrammetry cities as 3D tiles | XL, licensing |
| Hand-made airports and landmarks | XL, content |

The placeholder runway ends here.

### 6. Weather (L)

| Item | Size |
|---|---|
| Volumetric clouds, ray-marched, with temporal reprojection | L |
| Cloud shadows; fog, haze and visibility tied to the atmosphere | M |
| Precipitation, including rain on the canopy; lightning | M |
| Live weather from forecast models and airport reports | M |
| Wet runways and snow on the ground | M |

Clouds are the second-largest step in perceived realism after the sky.

### 7. Aircraft (L, plus XL for content)

| Item | Size |
|---|---|
| Textured PBR exteriors: paint, decals, wear | M per aircraft |
| Lights: landing, navigation, strobe, beacon, with volumetric beams | M |
| Glass: canopy reflections, refraction, rain | M |
| Propeller blur, heat haze, contrails, tyre smoke | M |
| Cockpit interiors with drawn instruments and displays | XL per aircraft |

### 8. Image quality (L)

| Item | Size |
|---|---|
| Temporal anti-aliasing and temporal upscaling | L |
| Screen-space reflections; reflection probes | M |
| Global illumination approximation without ray tracing | L |
| Bloom, motion blur, lens effects, colour grading | M |
| HDR display output | S |

MSFS 2024 uses hardware ray tracing and vendor upscalers (DLSS, FSR).
Neither is available in a browser, so this is where a visible gap remains
whatever is built.

### 9. World scale (XL)

| Item | Size |
|---|---|
| Datum conversions and sources per country, for terrain and imagery | L per region |
| Polar tile scheme | M |
| Build pipeline on cloud machines; world imagery is petabyte-scale | XL |
| Hosting, versioning and a content delivery network | L |
| Client disk cache and offline regions | M |
| GPU-driven drawing: culling and level of detail in compute shaders | L |
| Quality tiers for integrated and discrete GPUs | M |

## Order and dependencies

- 0 unblocks everything. 1 and 6 need no new data and give the largest
  visual return; 1 comes first because clouds are lit by the atmosphere.
- 2 needs the imagery pipeline, the largest engineering item that is not
  mostly content.
- 3, 4, 5 and 7 are largely independent of each other once 0 to 2 exist,
  and can be done in parallel.
- 8 should follow 1 to 6: temporal techniques are tuned against real
  scenes.
- 9 runs alongside from milestone 2 onwards, a region at a time.

## Places: matching the real world, with agents

Runs alongside the milestones, starting with milestone 1. The aim is for
individual airports, landmarks and regions to match the real place, built
by language-model agents the way the Cessna was: an agent writes code and
sourced data, Bazel builds the asset, and a harness scores the result
against the real thing. No agent produces a binary asset directly.

### Layers

A tile is baked from these, each overriding the one before.

1. **Base data**: elevation, imagery, land cover, vector data (OSM,
   Overture, FAA airport data).
2. **Generators**: shared, tested code that turns data into geometry:
   buildings from footprints, runways and taxiways, bridges, hangars,
   trees.
3. **Region style profiles**: generator parameters for an area (roof
   shapes, wall colours, tree species).
4. **Corrections**: small declarative patches, each with a reason and a
   source: flatten the ground under an apron, undo a bridge the elevation
   data turned into a dam, fix the water mask.
5. **Places**: a directory per airport or landmark, like
   `assets/aircraft/c172sp/`: facts with citations, a parametric model
   script, reference views.

Most agent work belongs in layers 3 and 4. Bespoke models in layer 5 are
for what is recognisable from the air.

### How a place is judged

- **Measured facts**, as tests: runway ends against FAA data, heights
  against published figures or lidar, footprints against vector data.
- **Overhead comparison**: the tile drawn from above against the aerial
  photograph. Needs the imagery layer of milestone 2.
- **Posed photographs**: a reference photograph with a known camera
  position, drawn from the same spot, judged by a critic agent that sees
  only the pictures and the facts, then by a person in the gallery.

One place is one branch and one pull request, with before and after
gallery pictures: research, model, build, draw, critique, repeat a
bounded number of times.

### Rules

- Every place and tile has a triangle, texture and byte budget, enforced
  by the build, and levels of detail.
- Every asset records its sources and licences. Reference photographs
  are openly licensed (Wikimedia Commons, USGS, Mapillary) and are kept
  as URL and hash, not committed. Nothing is derived from copyrighted 3D
  models or from map services whose terms forbid it.
- Every place is reviewed by a person before it is merged. This can be
  relaxed to sampling once the critic's scores have proved trustworthy.

### What it needs

| Item | Size |
|---|---|
| Feature layer in the tile format; instanced object drawing | L |
| Place harness: posed views, fact tests, critic step, before/after pictures | M |
| First generators: runway and taxiway, hangar, bridge | M each |
| Terrain and water corrections applied by the tiler | M |

### Pilot

Three places near the default start that need no imagery:

- **Palo Alto airport (KPAO)** from FAA and OSM data: exercises a
  generator and replaces the placeholder runway.
- **Hangar One at Moffett Field**: a bespoke landmark, in view on the
  final-approach scene.
- **Dumbarton Bridge**: a bridge generator and a terrain correction.

The Vasco Road wind farm now exercises instanced, moving landmarks and
project-wide obstruction lighting on the regional terrain (README, Landmarks).

## Beyond the picture

Asked for, and outside rendering. Not yet ordered against the milestones.

### Shorelines (part of Places)

The Bay Area's shoreline is wrong in many places: the water mask comes
from the elevation data, which knows nothing of tides, salt ponds or
levees. An early step of the places pipeline builds the mask from what is
actually water:

- Surveyed shoreline and water polygons where they exist (NOAA's
  Continually Updated Shoreline Product at mean high water, USGS National
  Hydrography Dataset), as build inputs.
- Water classified from the near-infrared band of aerial imagery, where
  they do not or are out of date.
- An agent as critic: it compares the drawn tile from above with the
  imagery and writes corrections for what the two sources get wrong. It
  does not trace coastlines by hand.

### Controllers (S)

Gamepads through the browser's Gamepad API, first an 8BitDo Bluetooth
controller: analogue pitch, roll, yaw and throttle, buttons for brakes,
trim, flaps and camera. Bindings as data.

Done, flaps apart, which the flight model does not have: "Where we
are", and the README's Controls.

### Flight model (L)

The model of one set of linear stability derivatives per aircraft has
been replaced by one built up from the airframe (`sim/src/aero.rs`; the
README's Aircraft section describes it, and its World section lists what
is still simplified). The geometry comes from each aircraft's
`airframe.toml`.

| Item | State |
|---|---|
| ~~Aerodynamics from the airframe's geometry: strips, lifting line, ground effect~~ | Done (`sim/src/aero.rs`) |
| ~~Section model over the whole circle with stall dynamics, flaps and trim tab~~ | Done, subsonic |
| ~~Propeller, piston engine, slipstream, P-factor, gyroscopic moments~~ | Done for a fixed-pitch propeller |
| ~~Gravity with latitude and height, the turning earth, the atmosphere to 86 km~~ | Done |
| ~~Tyres that grip by slip angle and hold at rest~~ | Done |
| Wind, gusts and turbulence | Not started; the README's World section lists it |
| Transonic and supersonic sections; lifting-surface method for low aspect ratios and sweep | Not started; `section::Section` is where a new section model goes |
| Constant-speed propellers, turbines, mixture and ignition, fuel as mass | Not started |
| A wake that moves with angle of attack; tail blanketing in a deep stall or flat spin | Not started |
| Control forces, friction and inertia in the control runs | Not started |

### Flight model validation (M per aircraft)

Scripted flights measure what the handbook publishes, against
`assets/aircraft/<type>/reference/`, and a fitting tool, not a person,
adjusts a small set of physically meaningful parameters and records what
it changed. Done for the 172S; `assets/aircraft/README.md` says how to
do it for the next aircraft.

| Item | State |
|---|---|
| ~~172S against its handbook: stall, climb, cruise, glide, take-off, landing, static RPM~~ | Done: 299 figures (`assets/aircraft/c172sp/handbook.rs`), with the findings in that directory's README |
| ~~A tool that fits the flight model's parameters to the handbook~~ | Done (`flightlab/src/fitting.rs`) |
| Handling against measurement | Derivatives are held to published estimates; modes, stall and spin only to textbook approximations and expected behaviour. No flight-test record of the 172's modes was found |
| The range and endurance profiles, which need fuel as mass | Not started |
| A second aircraft built by following `assets/aircraft/README.md` | Not started |

### Virtual reality (L)

Through WebXR, in the browser. Open questions before it is planned: the
state of WebXR on WebGPU in the browsers that matter; the simulator has
no WebGL path to drive WebXR from instead. What it asks of the renderer whatever the
answer: two views a frame at 72 to 90 Hz, about five times the pixels of
a 1080p monitor, and no page elements over the picture, so instruments
have to be drawn in the cockpit.

## What code cannot close

- Global sub-metre imagery and city photogrammetry: a licensing budget.
- Thousands of hand-made airports, landmarks and cockpits: an art team.
- Hardware ray tracing and vendor upscalers: not in WebGPU today.

With public data and no art team, the realistic end state is a simulator
that is hard to tell from MSFS 2024 at altitude over well-covered regions,
visibly simpler on the ground and in cockpits, and coarser outside the
United States.
