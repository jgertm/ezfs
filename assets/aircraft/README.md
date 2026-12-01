# Aircraft

An aircraft is a directory, built with the macros in `aircraft.bzl`. The
app flies `c172sp/`, and so do the simulation's own tests.

| File | What |
|---|---|
| `airframe.toml` | Dimensions, moving parts and their limits, in the manufacturer's stations and units, each table with its source. Under `[aero]`, the lifting surfaces, bodies and propeller the flight model is built from |
| `model.py` | `build(airframe)`: the shape as a model description (see `tools/blender/README.md`) |
| `flight.toml` | What the flight model needs that geometry does not give: mass properties, section and flap behaviour, drag coefficients, engine, landing gear; and under `[fit]` which of them the fit may adjust |
| `reference/*.toml` | Published performance and loading data, with citations, for validating the flight model |
| `handbook.rs` | The checks: each published figure, how to measure it in the simulation, and its tolerance |
| `fit.rs` | Three lines: the fit tool's `main` |
| `flight_test.rs`, `performance_test.rs`, `handling_test.rs` | Fly the built flight model: standing as drawn, against the handbook, and how it handles |
| `README.md` | Sources, what is exact and what is not, anything a reader must know |
| `BUILD.bazel` | `aircraft_model(...)`, `aircraft_reference(...)`, `aircraft_flight(...)` |

The build joins `airframe.toml` and `flight.toml` into `flight.json`, the
one file the simulation loads (`tools/aircraft/build_flight.py`).

    bazelisk build //assets/aircraft/c172sp                    # c172sp.glb
    bazelisk build //assets/aircraft/c172sp:c172sp_preview     # PNG views
    bazelisk build //assets/aircraft/c172sp:c172sp_thumbnail   # the chooser's picture, WebP
    bazelisk build //assets/aircraft/c172sp:c172sp_detail_tail # close views of one part
    bazelisk build //assets/aircraft/c172sp:c172sp_four_view   # side, top, front, quarter on one sheet
    bazelisk build //assets/aircraft/c172sp:flight             # flight.json
    bazelisk run //assets/aircraft/c172sp:flight_fit           # fit flight.toml to the handbook
    bazelisk run //assets/aircraft/c172sp:flight_fit -- --report   # only compare
    bazelisk test //assets/aircraft/...

`c172sp/` is the worked example; `pc21/` is the second, with retractable
gear, an airbrake, spoilers and a canopy. [Adding an aircraft](#adding-an-aircraft)
below is the contract: what each file must contain for the tools to accept
it. The tools know nothing about any particular aircraft; what an
aircraft has (how many engines, which surfaces, what kind of gear) is
declared in its own `airframe.toml`.

## Frames and units

Three frames are in use. Each file says which it is in.

| Frame | Axes | Origin | Units | Used by |
|---|---|---|---|---|
| Station | x aft (fuselage station), y right (butt line), z up (waterline) | manufacturer's datum | as published (inches, degrees, pounds for the 172) | `airframe.toml`, `model.py` |
| Model | x right, y up, z aft; the nose points along -z | manufacturer's datum | metres, radians | the `.glb` |
| Body | x forward, y right, z down (FRD) | centre of gravity | metres, radians | `flight.toml`, `flight.json`, the simulation |

All three are right-handed. From station (FS, BL, WL), scaled to metres:

    model = (BL, WL, FS)
    body  = (FS_cg - FS, BL, WL_cg - WL)

The renderer draws in the model frame (`app/src/scene.rs` places it so
that `reference_cg` is where the simulation is). The origin is the datum rather than the centre of gravity
because the centre of gravity moves with loading and the airframe does
not. A model file records one reference centre of gravity, the loading
its `flight.toml` describes.

## The model file

glTF 2.0 binary, one file per aircraft.

- One root node named after the aircraft directory. Its `extras.aircraft`
  holds `name`, `icao_type`, `units`, `axes`, `origin`, `reference_cg`
  (model frame, metres), `reference_weight_kg`, `ground_y` (height of the
  ground under the model origin with the aircraft standing normally),
  `ground_pitch` (the attitude it stands at, radians nose up: the ground
  plane rises aft by that angle in the model frame; 0 when the ground is
  parallel to the waterlines),
  `pilot_eye` (where the pilot's eyes are, model frame: the cockpit
  camera), `controls` (the inputs the moving parts respond to, see below)
  and `sources`.
- One node per part, named in lower snake case with `_left` or `_right`
  last (`aileron_left`, `main_wheel_right`). A part that moves with
  another is its child (`elevator_tab` under `elevator`, wheels under gear
  legs).
- A node may have no geometry of its own: a joint that only carries
  children. Two motions of one part about the same hinge (a tab that both
  trims and is geared to its surface) are nested nodes of that kind, each
  with its own control; their displacements add.
- Nodes carry translations only: no rotation, no scale. A node's axes are
  the model's axes, and its origin is the part's pivot: a point on the
  hinge line, the wheel's axle, the propeller hub.
- Materials are flat: base colour, metallic and roughness. No textures
  and no texture coordinates. Normals are included.
- Surfaces are closed and single sided, wound counter-clockwise seen from
  outside: the renderer does not draw their backs, and refuses a
  material marked `doubleSided`.
- At most 64 nodes and 32 materials, which is what the renderer takes in
  one draw.

`model/` is the loader: it reads exactly this, and its tests read the
built Cessna.

### Moving parts

A node that moves has `extras.articulation`:

| Key | Meaning |
|---|---|
| `kind` | `hinge`: rotation about `axis` through the node origin. `slide`: translation along `axis`. `spin`: unlimited rotation about `axis` |
| `axis` | Unit vector in the model frame. Rotations follow the right-hand rule |
| `min`, `max` | Limits in `unit` (`rad` or `m`), `min` negative or zero. Absent for `spin` |
| `positive` | What a positive displacement of this node does, in words ("trailing edge down") |
| `moves` | The same, checkable: `[point, direction]`, the part's most `point` vertex goes `direction` (`["aft", "down"]`) |
| `control` | The input that drives it, a key of the root's `controls` |
| `sense` | +1 or -1: how the control's sign maps to this node's |
| `source`, `basis`, `tolerance` | Where the limits come from |

To pose a node from a control value `c`: let `s = c * sense`; the
displacement is `s * max` if `s` is positive, `-s * min` otherwise. That
gives unequal travels correctly: full right aileron raises the right
aileron 20 degrees and lowers the left 15.

The root's `controls` describes each input: `positive` (what a positive
value means) and either `range` (`[-1, 1]`, or `[0, 1]` for one-sided
inputs such as flaps) or `unit = "rad"` for an angle that runs freely
(propeller, wheels).

Where the simulation already has a control, its sign is kept
(`sim::aircraft::Input`): positive `elevator` and `elevator_trim` are
trailing edge down, positive `aileron` rolls right, positive `rudder` is
trailing edge left, `flap` runs from 0 to 1. With `spoiler` (the
aileron command, for roll spoilers whose travel is one-sided) those six
are the inputs the flight model's surfaces can be driven by. Gear
retraction and an airbrake are not surfaces: they are the flight
model's `gear_time` and `airbrake_time` and the contacts and bodies that
retract or deploy with them (below). An aircraft with other inputs (a
second propeller) declares them under new names for its model; for the
flight model to feel them, `Input` gains a variant.

`render_model.py`, the model test and the simulator (`model::pose`) all
pose nodes through these records, so the convention is exercised on every
build.

### What the simulator drives

The app (`app/src/scene.rs`) gives these inputs values; a node driven by
any other name stays as drawn.

| Input | Value |
|---|---|
| `aileron`, `rudder` | The flight model's surface commands, -1 to 1 |
| `elevator` | Where the flight model's elevator is, as a fraction of its travel that way: it floats on its trim tab, and the stick moves it from there |
| `elevator_trim` | The trim tab, -1 to 1 |
| `spoiler` | The aileron command, -1 to 1: roll spoilers, whose travel is one-sided |
| `gear` | Where retractable gear is, 0 down and locked to 1 up |
| `gear_door` | Doors that open while the gear moves and are shut down and up: 1 for most of the travel, 0 at its ends |
| `airbrake` | Where an airbrake is, 0 in to 1 out |
| `flap` | Where the flaps are, 0 to 1; they follow the lever at the flight model's rate |
| `nose_wheel_steering` | The steering angle the flight model gives the pedals, as a fraction of the node's travel |
| `propeller` | Radians turned, from the flight model's engine speed |
| `wheel` | Radians rolled. Each node gets the distance rolled over its own radius, which is the height of its origin above the ground the model stands on (`ground_y`, `ground_pitch`), so wheels of different sizes turn at different rates |

Gear legs are found by position, not by name. A limited node whose lowest
point, at its negative stop, coincides with one of the flight model's
contact points is that contact's leg, and is moved so that the wheel
rises by as much as the contact is pressed into the ground. So:

- a strut or leg that gives under load is a `hinge` or `slide` whose
  negative limit is the position with no weight on the wheels and whose
  zero is the aircraft standing normally;
- the flight model's contact point for that wheel is the bottom of the
  tyre at that negative limit, and its spring is as stiff as it takes to
  carry the wheel's share of the reference weight at zero. `c172sp/
  flight.toml` shows the sum.

## Airframe files

`airframe.toml` holds every number the model is built from. Each table
names its `source` (document and page, keyed to `[sources]`) and its
`basis`:

| Basis | Meaning |
|---|---|
| `published` | Printed as a number in the source |
| `derived` | Computed from published numbers; the note says how |
| `measured` | Scaled off a manufacturer drawing |
| `estimated` | In no source we hold |

`[parts.<name>]` lists the moving parts with their travel; the model test
fails if the built file lacks one, has different limits, or moves the
wrong way. The full list of what the tools read is under
[Adding an aircraft](#adding-an-aircraft).

## Speeds for the pilot

`[speeds]` in `airframe.toml` holds what the aircraft chooser tells the
pilot (key L): `rotation`, `best_climb`, `approach`, `cruise` and
`never_exceed`, all five, each a table with its `basis`. The basis says
where the speed comes from, and the chooser marks it:

| Basis | From | `source` | Mark |
|---|---|---|---|
| `published` | the maker's book or the type certificate | the document and page | none |
| `reported` | a pilot report in a reputable publication | the publication | `report` |
| `derived` | worked out from published figures by a rule | the rule and the figures; the note says how | `rule` |
| `model` | the flight model, worked out by the build | none: `tools/aircraft/model_speeds.rs` | `model` |

Pointing at a speed shows where it comes from, the source and the note.
Take a speed from the book where there is one. For an aircraft whose
manual is not public, take it from a pilot report, or by rule from
published figures (Vr from the stall in the take-off configuration, 14
CFR 23.51: not less than VS1, lift-off about 1.1 VS1; an approach 1.3
VS0, 14 CFR 23.73). Failing those, take it from the model. Only Vy is
worked out from the model so far (`best_climb`: best rate of climb at
full throttle, flaps up, sea level, ISA, reference weight,
`measure::best_climb`). Every aircraft's model's figures are in its
`flight_speeds.json`.

A published, reported or ruled speed is in the unit it is given in:
`kias`, `kcas`, `keas` or `ktas`, a number or `[low, high]`. A modelled
one is KEAS. A limit that is also a Mach number has `mach`. A cruise is
`ktas` with `altitude_ft`, the pressure altitude it is for. A speed flown
with flap has `flap`, the lever, 0 to 1. `symbol` names a speed where the
usual one (Vr, Vy, Vne) does not fit, as `Vmo / Mmo`. `[speeds.<kind>.compare]`
holds a figure from another source (`kias` or the like, `source`,
`tolerance`, a fraction) that the tests hold the speed to.

`tools/aircraft/manifest.py` copies the speeds into the list of aircraft.
It refuses a missing speed or a table that is not well formed.
`//assets:aircraft_speeds_test` holds every aircraft's speeds in the list
to its flight model:
- Vy within 10 % of the speed the model climbs fastest at, and the
  model's own to the knot;
- Vr no less than the model's stall with the speed's flap, and no more
  than 1.3 times it;
- the approach 1.25 to 1.6 times the stall with full flap;
- the cruise within reach at full throttle;
- the never exceed speed above the top speed in level flight;
- each `compare` within its tolerance.

What it finds for each aircraft is in the aircraft's README.

## Reference data

`reference/` holds what the manufacturer publishes about how the aircraft
performs, transcribed as numbers. The documents themselves are not in the
repository; `documents.toml` identifies the copy used, by URL and hash.

A data file holds any of:

- `[[table]]` with `id`, `title`, `citation` (`document`, `page`, and
  `figure` and `pdf_page` where they apply), `conditions`, `notes`, `keys`
  (the independent columns), `columns` and `rows`. Units are the
  handbook's and are the suffix of each column name (`_ft`, `_kias`,
  `_gph`). A cell the handbook leaves blank is a missing row.
- `[values.<group>]`: named single values with a `citation`.
- Checks, declared next to the data they concern. In a table, `checks`
  lists columns that must rise or fall with a key, or stay below another
  column. At the top level, `[[cross_check]]` and its relatives state
  readings the handbook itself quotes elsewhere (its specification page,
  its worked examples) and sums that must hold.

`aircraft_reference` tests that every file parses, cites a known
document and page, and passes its checks.

## Adding an aircraft

Make `assets/aircraft/<id>/` (lower case, the ICAO type or close to it)
with the files in the table at the top. The tools read the following and
nothing else; everything beyond it in `airframe.toml` is between that
file and its own `model.py`.

### 1. Sources

Find the primary documents: the pilot's operating handbook or flight
manual, the type certificate data sheet, the maintenance manual's
dimensions chapter. Record each under `[sources.<key>]` with `title`,
`number`, `revision`, `publisher`. Do not commit them.

Prefer, in this order: a number printed in a document; a number computed
from printed numbers; a measurement off a manufacturer's drawing; an
estimate. Say which it is with `basis`, and cite `source` as
`"<key>:<page>"`, comma separated for several. A table that is not
`estimated` must have a `source`.

When measuring a drawing:

- Find its scale from two published dimensions that lie along the same
  direction, and check it against a third. Check vertical and horizontal
  scale separately.
- Do not trust positions along the fuselage of a three-view. Pin them to
  published stations (firewall, door posts, bulkheads, spar stations) and
  interpolate between those; take heights and widths from the scale.
- Check whether a view is a true projection: compare something visible in
  two views (the tailplane's height in the side and front view). Front
  views are often perspective.
- Note whether the drawing shows the aircraft level or in its ground
  attitude, and where the published maximum height applies.
- Give the resulting uncertainty in the table's `note`.

### 2. `airframe.toml`

In the manufacturer's station frame and units.

| Key | Required content |
|---|---|
| `name`, `icao_type` | Text |
| `[units]` | `length`, `weight` (names, for readers) and `length_m`, `weight_kg` (one unit in SI). Angles are degrees |
| `[sources.<key>]` | As above |
| `[cg.reference]` | `weight`, `fs`, `wl` (and `bl` if off the centreline): the loading `flight.toml` describes |
| `[cabin.pilot_eye]` | `fs`, `bl`, `wl`: where the pilot's eyes are |
| `[loading]` | What can be loaded where, for the weight and balance menu: below. Optional; without it the aircraft flies at its reference loading only |
| `[livery.materials.<name>]` | `color` (linear RGB), `metallic`, `roughness`: every material the model uses |
| `[controls.<name>]` | `positive`, and `range` or `unit = "rad"` |
| `[parts.<node>]` | One per moving node, below |
| `[checks]` | What the built model is held to, below |
| `[[flight_check]]` | What `flight.toml` shares with this file, below |
| `[[aero.surface]]`, `[[aero.body]]`, `[aero.propeller]` | What the flight model is built from, below |

**`[loading]`**, from the handbook's weight and balance section. The
build writes it into the flight model file as `loading`, in SI and body
axes (`tools/aircraft/build_flight.py`; the schema is `Loading` in
`sim/src/loading.rs`), and loading the file checks that its reference
loading is the file's mass and centre of gravity, to 0.05 kg and 1 mm.

| Key | Content |
|---|---|
| `source`, `basis`, `note` | As for any table |
| `categories` | The envelopes to offer, by name: each `<name>_forward` and `<name>_aft` of `[cg]`, polylines of `[weight, FS]` in rising weight. The last weight is the category's maximum; below the first, the first point's arm holds |
| `reference` | One load per station, in the station's unit: the loading that with the empty aircraft is `[cg.reference]`, the loading `flight.toml` describes. Solve the seats or whatever is free for it, and say how |
| `[loading.empty]` | `weight`, `moment` (weight times FS) and `wl` of the empty aircraft, with unusable fuel and oil |
| `[[loading.station]]` | `name` (what the menu shows), `fs` and `wl` (numbers or paths, as `"arms.front_seats"`), `bl` for a pair either side of the centreline that shares the load (seats, wing tanks), `max` in the station's unit if the handbook gives one, and `unit` and `unit_weight` (weight per unit) for a station counted in something else: fuel in `"gal"` at 6 lb each. At most eight stations |
| `[[loading.limit]]` | `name`, `stations` (by name) and `max` (weight): a limit on several stations together, as two baggage areas on one floor |

**`[parts.<node>]`**, one for every node that moves, and no node may move
without one:

| Key | Content |
|---|---|
| `kind` | `hinge`, `slide` or `spin` |
| `control`, `sense` | A key of `[controls]`, and +1 or -1 |
| `positive` | In words |
| `moves` | `[point, direction]`. Points: `aft`, `forward`, `up`, `down`, `left`, `right`, `outboard`. Directions: the same without `outboard`. Trailing edge down is `["aft", "down"]`; a spoiler opening is `["aft", "up"]`; a wheel rolling forward is `["up", "forward"]`; a main leg retracting inwards is `["down", "left"]` or `["down", "right"]` |
| `travel` | `[negative limit, positive limit]` in degrees or length units; not for `spin`. Zero is the rest position and must lie within |
| `source`, `basis` | As for any table |

The hinge pivot and axis are not here: `model.py` computes them from the
geometry and the test checks them against `moves`.

**`[checks]`**: `tolerance` (length units), `symmetric` (default true),
`[checks.ground]` with `wl`, `resting_on` (the nodes that touch the
ground) and optionally `fs` and `pitch`: the ground is at waterline `wl`
at station `fs` (default 0) and the aircraft stands `pitch` degrees nose
up (default 0). Heights above the ground and the resting test are
measured square to that plane. Then a list of `[[checks.dimension]]`:

| Key | Content |
|---|---|
| `what` | Name shown in the test output |
| `measure` | `extent` (size of the nodes along the axis), `min` or `max` (their extreme, less `above` if given), `origin` (the first node's pivot), `separation` (between the pivots of `from` and `to`), `height` (highest point above the ground plane; no `axis`), `diameter` (twice the reach from the first node's articulation axis: a propeller disc whichever way its shaft points; no `axis`) |
| `nodes` | `"all"`, or a list; each listed node counts with everything below it |
| `axis` | `fs`, `bl` or `wl` |
| `equals`, or `at_least` and/or `at_most` | A number, or the path of one in this file (`"overall.length"`, `"gear.nose_axle.0"`) |

Declare one for every overall dimension the documents publish: length,
span, height, tail span, track, wheel base, propeller or rotor diameter,
and where the datum is.

A list of `[[checks.hidden]]` holds a pose to what can be seen: with the
controls of `pose` applied (`{ gear = 1 }`), each part moved through its
own articulation and its ancestors' (a wheel follows its strut and its
leg), every vertex of the `inner` nodes must be behind the `outer` ones
seen from `side` (`below`, `above`, `left`, `right`, `ahead`, `behind`):
a ray from it towards the viewer meets one of their triangles. Declare one
for each retracting wheel, seen from below, with its doors among `outer`.

| Key | Content |
|---|---|
| `what` | Name shown in the test output |
| `pose` | Control positions, as for the previews |
| `inner`, `outer` | Lists of nodes, each with everything below it |
| `side` | Where the viewer is |

A list of `[[checks.covers]]` says which parts enclose others, so a tyre
coming out through its fairing fails the test:

| Key | Content |
|---|---|
| `what` | Name shown in the test output |
| `outer`, `inner` | Lists of nodes, each with everything below it |
| `axis`, `side` | The `outer` nodes must reach further than the `inner` ones towards the `min` or `max` of this axis |
| `margin` | By at least this much (a number or a path); default 0 |

Parts that join must overlap, not just touch: carry a wing into the
fuselage, a strut into the wing. Look at the joints close up with
`details` in the BUILD file (`:<name>_detail_<detail>`) before calling
the model done.
Model the gear at the stance the published height applies to, and say in
`[gear]` which that is. A drawing usually shows struts extended; its
static ground line (often dash-dotted, "empty weight") gives the stance
and the attitude.

**`[[flight_check]]`**: `field` is a path in `flight.toml` (contact
points by name: `"contacts.left main.pos"`), `tolerance` is in SI, and one
of:

| Key | Content |
|---|---|
| `equals` | Path of the same quantity here, converted with `unit` (`length`, `weight`, `angle`) or `scale`; `less`, a number or path subtracted first, and `offset`, added after (a temperature in kelvin) |
| `mean_abs` | Path of a list here (a travel), whose mean magnitude is meant |
| `station` | `[FS, BL, WL]`, numbers or paths: the point in the station frame; `mirror = true` for the left-hand twin |

Declare one for every number `flight.toml` repeats from the airframe.

**`[[aero.surface]]`**, one for each lifting surface (a wing, the
tailplane with its elevator as one surface, the fin with its rudder).
Numbers here may be paths of numbers elsewhere in the file.

| Key | Content |
|---|---|
| `name`, `section` | The surface's name, and the key of its aerofoil in `flight.toml`'s `[sections]` |
| `span_axis` | `bl` for a surface that lies flat, `wl` for one that stands up: the coordinate its stations and controls are laid out along |
| `mirror` | True if the stations describe the right-hand half of a surface that is the same on the left |
| `stations` | From root to tip, each `[FS of leading edge, BL, WL of leading edge, chord, incidence in degrees]`. Straight lines between them. A wing through a fuselage is carried to the centreline |
| `strips` | How many strips between each pair of stations. Up to 32 in the whole aircraft; three or four across a tail surface and eight across a wing half are enough |
| `controls` | A list: `part` (a key of `[parts]`, with `mirror_part` for the left-hand one, or `side = "right"` for a part on one side only), `from` and `to` along the span axis, and either `chord_fraction = [at from, at to]` or `chord = [...]` in length units |
| `aspect_factor` | Effective over geometric aspect ratio, for a surface whose root is against a body: about 1.55 for a fin on a fuselage with the tailplane across it (USAF DATCOM 5.3.1.1). Default 1 |
| `beside_body` | True for a wing above or below the fuselage's centre line, which feels the sideways flow the fuselage pushes aside: its dihedral effect |

Make strip edges fall on control edges where you can (a flap's end, an
aileron's); where they do not, the strip gets the control over part of
its span.

**`[[aero.body]]`**, one for each thing that only has drag. Either
`sections`, the path of a list of cross-sections `[FS, WL of top, WL of
bottom, half width, ...]` with `fullness` (a section's area over its
bounding rectangle's), from which areas, volume and centre line are
worked out: use this for the fuselage. Or `at = [FS, BL, WL]` and
`areas = [from ahead, from the side, from above]` in square length
units, with `mirror_name` for its twin on the left. `retracts = true`
marks landing gear whose drag goes when it is up, `airbrake = true` an
airbrake whose drag goes with how far it is out. `flight.toml` must
have a `[bodies.<name>]` for each.

**`[aero.propeller]`**: `hub` (`[FS, BL, WL]` of the disc's centre),
`diameter`, `blades`, `pitch` (the distance one turn advances, at three
quarters of the radius), `rotation` (`clockwise` or `counterclockwise`
seen from behind), `blade` (a list of `[radius over tip radius, chord
over tip radius]`), and `axis_up` and `axis_right` in degrees if the
shaft is not along the fuselage.

### 3. `model.py`

Defines `build(airframe) -> description`, a pure function; the shape of
a description is documented in `tools/blender/flightsim_blender/
description.py`. It must not import `bpy` and must not contain dimensions
of its own: only how many points, how round a tip. Its `unit_scale` is
the airframe's `length_m`, and its `metadata` is the root record listed
under [The model file](#the-model-file).

Cut a control surface from the same sections as the surface it belongs
to (`geometry.surface` with complementary chord ranges) so they meet
exactly. A part's `pivot` is on its hinge line.

### 4. `reference/`

As described under [Reference data](#reference-data). Transcribe every
performance table the handbook prints, in its units. Add a
`[[cross_check]]` for each value the handbook quotes twice (its
specification page, its worked examples) and `checks` for every column
that must rise or fall. Transcribe what is printed even where the
handbook disagrees with itself, and say so in `notes`.

### 5. `flight.toml`

In body axes at `[cg.reference]`, SI and radians. `c172sp/flight.toml` is
the pattern; `sim/src/aircraft.rs` (`Description`) is the schema, with
the meaning and plausible range of every parameter beside its field in
`sim/src/section.rs`, `propulsion.rs` and `aircraft.rs`. Say beside each
number where it is from.

| Key | Content |
|---|---|
| `name`, `mass`, `wing_area`, `wing_span`, `chord` | Mass at the reference loading; reference dimensions for coefficients |
| `[inertia]` | `xx`, `yy`, `zz`, `xz`, kg m^2 |
| `gear_time`, `airbrake_time` | Seconds for retractable gear to go up or down, and for an airbrake to come out: present only if the aircraft has them |
| `[sections.<name>]` | An aerofoil: `model = "subsonic"` and its lift slope, zero-lift angle, stall angles and sharpness, drag polar, moment, broadside drag, critical Mach number. From the section's published data |
| `[flaps.<input>]` | For each of `elevator`, `aileron`, `rudder`, `flap`, `elevator_trim`, `spoiler` that the surfaces use: `effectiveness`, `saturation`, `stall_shift`, `drag` |
| `[aero]` | `circulation_lag`, `parasite_scale`, `profile_scale` |
| `[bodies.<name>]` | `drag = [along, sideways, vertical]` coefficients on the body's three areas; `munk_factor` for a fuselage |
| `[propeller]` | `section`, `pitch_offset`, `chord_scale`, `inertia`, `swirl`; and `[propeller.governor]` for a constant-speed propeller: `rpm`, `travel` (the blades' turn from the stations' pitch, the low pitch stop, to feather), `gain`, `rate`, and optionally `ground_stop` (how much finer they go with weight on the wheels and the lever at idle) |
| `[engine]` | `model = "piston"`: `rated_power`, `rated_rpm`, `friction`, `temperature_exponent`, `closed_throttle`, `pumping`, `ram_recovery`, `indicated_fuel`. `model = "turboprop"`: `rated_power` (the flat rating), `rated_rpm`, `flat_rated_temperature`, `lapse_exponent`, `ram_recovery`, `idle_power`, `ground_idle_power` (optional, with weight on the wheels), `low_speed_power`, `low_speed`, `full_power_speed`, `spool_time`, `specific_fuel`, `jet_thrust`. `sim/src/propulsion.rs` has the models |
| `[controls.pitch]`, `[controls.roll]`, `[controls.yaw]` | The flight controls (`sim/src/controls.rs`): `controller` (`stick`, `wheel` or `pedals`, which sets how strong the pilot is), `travel` (m at the hand from the centre to each end: push or left, pull or right), `[...hinge]` (`alpha`, `delta` and, for the elevator, `tab`: hinge moment coefficients per radian on the surface's own area and chord) and optionally `[...drive]` (`kind = "manual"`, the default; `"servo_tab"` with `ratio`; `"boosted"` with `ratio` and `moment`, N m; `"powered"` with `feel`, N at full travel, and `moment`). Say for each whether it is published or estimated |
| `[lateral_trim]` | Where the ailerons and rudder sit hands off: `wing_incidence` (the wings' rigging, right less left, rad), and `[lateral_trim.aileron]`, `[lateral_trim.rudder]`, each a trimmer with its `gearing` (surface per trimmer), `rig` (its ground setting), `travel`, and optionally `cockpit` (a cockpit trim's reach) and `aid` (`per_torque`, `least_pressure`: an automatic rudder trim). `sim/src/aircraft.rs`, `LateralTrim`, has the meanings. The values marked "rigged" are written by `flight_rig` |
| `flap_time` | Seconds for the flaps' whole travel |
| `[[contacts]]`, `[hull]` | Landing gear and the points that must not touch the ground (at most 8 contacts). A contact may have `retracts = true` (it carries load only with the gear down and locked) and `second_stage = { from, stiffness }` for a two-stage strut, stiffer past a compression |
| `[[fit.parameter]]` | What the fit may adjust: `path` (as in this file; a list of named tables by name, `contacts.left main.mu_brake`), `also` (other paths that take the same value), `start` (the textbook value the fit starts from) and `range`, with a comment saying why that range |
| `[fit.record]` | Written by the fit: what it started from, what it changed, and every check's outcome |

### 6. `handbook.rs`, the fit and the tests

`handbook.rs` has `pub fn checks(&Reference) -> Vec<Check>`: for each
figure in `reference/`, a `flightlab::fitting::Check` with its name,
unit, the published value read from the reference tables (never
restated), a tolerance, whether the fit uses it, and a closure that
measures it with `flightlab::measure` (trims for steady figures, flown
manoeuvres for stalls, take-offs and landings). State why each
tolerance is what it is.

Then:

1. `bazelisk run //assets/aircraft/<id>:flight_fit -- --report` shows
   how far the textbook values are from the handbook.
2. `bazelisk run //assets/aircraft/<id>:flight_fit` fits, writes
   `flight.toml` and prints the outcome. It starts from the `start`
   values every time, so it can be rerun after any change.
3. A parameter that ends at the end of its range, or a check that stays
   outside its tolerance, is a finding: something the model lacks, or
   data that is wrong. Look for the cause before touching a range. What
   remains goes in the aircraft's README, and the check that cannot be
   met says FINDING in `handbook.rs` with the tolerance it is held to
   instead.
4. Rerun the fit after any change to the simulation's physics.
5. Then rig it: `rigging.rs` gives the cruise the aircraft is rigged to
   fly hands off in (and a full-power climb for an automatic rudder
   trim), and `bazelisk run //assets/aircraft/<id>:flight_rig` sets the
   `[lateral_trim]` values marked "rigged" for it. Rerun it after the
   fit, and after any change that moves the propeller's or the
   airframe's rolling and yawing moments; `lateral_test.rs` fails
   until it has been.

`performance_test.rs` asserts every check (copy `c172sp/`'s: it is ten
lines). `handling_test.rs` checks what handbooks do not give, against
whatever is published for the type, saying which checks are against
measurements and which against estimates. `flight_test.rs` at least
stands the aircraft on its wheels and takes off; it can read the built
model too (`model::load` on `assets/aircraft/<id>/<id>.glb`), and should
check that the aircraft stands where the model is drawn and that its
contact points are where the wheels hang, as `c172sp/flight_test.rs`
does. Tests read `assets/aircraft/<id>/flight.json` and the reference
directory from their runfiles.

### 7. `BUILD.bazel` and `README.md`

Call `aircraft_model`, `aircraft_reference` and `aircraft_flight` as
`c172sp/BUILD.bazel` does, with `exports_files(["airframe.toml"])`. Give
`aircraft_model` a `deflected_pose` that moves every control the aircraft
has, and `extra_poses` for states that need their own pictures (gear
retracted: `{"gear_up": ["gear=1"]}` gives `:<name>_preview_gear_up`, a
sheet of five views including from below). Raise `max_triangles` if the
shape needs it. To
offer the aircraft on the page, add it to `//assets:aircraft_manifest`
in `assets/BUILD.bazel`: its id, airframe file, model, flight model and
`_thumbnail` target, as the 172S's line there, and the thumbnail to
`//assets:aircraft_pictures_test` and the site (`web/BUILD.bazel`). The page reads the list the
rule writes; nothing in the app names an aircraft. In the README, list the sources, what is
published, measured and estimated, and anything a reader would otherwise
get wrong (which attitude the published height applies to, what the
documents contradict).

### Checklist

Six independent attempts at the same second aircraft, by six different
agents from the same starting point, all passed every test. Two looked
like the aircraft. This list is what separated them; the tests do not
catch most of it, so go through it by hand and answer each point in the
aircraft's README or the final report.

**Sources**

- [ ] Looked for a dimensioned manufacturer's drawing before reading any
      shape by eye: the maintenance manual, the manufacturer's own
      scale-model plans, the type certificate's drawings. The one attempt
      that read a brochure three-view by eye produced an aircraft nobody
      would recognise.
- [ ] Read the type certificate data sheets of more than one authority.
      They print different things: one gave every control travel, another
      the mean chord and which side the canopy hinges on.
- [ ] The drawing's scale is checked against its own printed station
      lines or dimensions, and the residual is stated (the good attempts:
      14 stations within 5 mm).
- [ ] The datum is pinned to a named frame, and confirmed by a published
      arm that lands on the thing it describes (a baggage arm on the
      baggage door).
- [ ] The measured planform, integrated, gives the published wing area.
      State both numbers.
- [ ] Where the documents disagree with each other, each figure is
      transcribed as printed, the one the model uses is named, and why.
      Misprints (a unit conversion that does not work out) are noted,
      not silently corrected.

**Shape**

- [ ] The fuselage is lofted from the drawn cross-sections at the drawn
      stations: not a tube, and with no bump or hollow the drawing's side
      and top outlines do not have.
- [ ] The canopy follows the fuselage lines and is faired into them. A
      canopy that sits on top of the fuselage as a separate lump was the
      most common fault.
- [ ] Fin, tailplane and wing outlines are the drawn ones, with their
      fillets, and sit at the drawn heights. Compare the tailplane's
      height in the side and front views.
- [ ] Curved outlines have enough points that no facet shows in the
      previews: wing tips, tail tips, spinner, canopy.
- [ ] The features the type is recognised by are there: exhausts,
      intakes, fairings, flap tracks, strakes, lights.
- [ ] Doors and fairings follow the skin they close. A door is not a flat
      slab hanging under the wing.
- [ ] The aircraft stands in the drawing's ground attitude, and in that
      attitude its height is the published one. Say which attitude the
      published height applies to.
- [ ] The thrust line is tilted as drawn, if it is.

**Moving parts**

- [ ] Every travel the data sheet prints has a part, or a line saying why
      not (fixed by a service bulletin, geometry not published).
- [ ] A surface with several published motions (a tab that trims, is
      geared to its surface and moves with the airbrake) is nested nodes
      on one hinge, one per motion.
- [ ] Retracted, every wheel is inside its well and behind its doors.
      Look from below.
- [ ] Everything not modelled is listed, with the reason.

**Checking**

- [ ] A `[[checks.dimension]]` for every published overall dimension,
      wheel base, track and the datum.
- [ ] Each of these, broken on purpose in a scratch copy, fails the model
      test for the right reason: a hinge direction, an overall dimension,
      the ground attitude.
- [ ] A four-view (side, top, front, quarter) is put beside the drawing
      and beside photographs, and every difference found is fixed or
      listed. Then the same for gear up from below, and for the
      deflected pose.
- [ ] The joints are looked at close up with `details`.

**Flight model**

- [ ] No number is carried over from another aircraft. What is not
      published is derived from this aircraft's geometry, or estimated,
      and marked as such.
- [ ] A flight test made to pass by adjusting gear springs or thrust
      until the aircraft takes off shows only that it takes off. Say so;
      do not present it as performance.
- [ ] What the aircraft needs that the schema cannot express is listed,
      item by item. That list is a deliverable: it is how the schema
      grows.

**Report**

- [ ] Sources; what is published, measured and estimated; what is left
      out; what the documents contradict; what changed in the shared
      tools and why; the schema gaps; and where the pictures are. The
      pictures are build outputs, not files in a temporary directory.

### Done when

    bazelisk test //assets/aircraft/<id>:all
    bazelisk build //assets/aircraft/<id>:all

pass, every point of the checklist above is answered, the four-view and
previews look like the aircraft from every side next to the
manufacturer's three-view, the deflected and extra previews show every
surface moving the right way, and breaking a hinge or a dimension on
purpose makes the model test fail.

### If the tools do not fit

A new kind of measurement, a new `moves` word, a new articulation kind:
extend `tools/aircraft/` and this file together, in the same change, and
keep the tools free of aircraft names.
