# Aircraft

An aircraft is a directory, built with the macros in `aircraft.bzl`. The
app flies `c172sp/`. `light_single.toml` is a flight model on its own,
which the simulation's tests fly (`sim/tests/flight.rs`).

| File | What |
|---|---|
| `airframe.toml` | Dimensions, moving parts and their limits, in the manufacturer's stations and units, each table with its source |
| `model.py` | `build(airframe)`: the shape as a model description (see `tools/blender/README.md`) |
| `flight.toml` | Flight model, same schema as `light_single.toml` |
| `reference/*.toml` | Published performance and loading data, with citations, for validating the flight model |
| `flight_test.rs` | Loads `flight.toml` and flies it, and holds it to the built model |
| `README.md` | Sources, what is exact and what is not, anything a reader must know |
| `BUILD.bazel` | `aircraft_model(...)`, `aircraft_reference(...)`, `aircraft_flight(...)` |

    bazelisk build //assets/aircraft/c172sp                    # c172sp.glb
    bazelisk build //assets/aircraft/c172sp:c172sp_preview     # PNG views
    bazelisk build //assets/aircraft/c172sp:c172sp_detail_tail # close views of one part
    bazelisk test //assets/aircraft/...

`c172sp/` is the worked example. [Adding an aircraft](#adding-an-aircraft)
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
| Body | x forward, y right, z down (FRD) | centre of gravity | metres, radians | `flight.toml`, the simulation |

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
  ground under the wheels with the aircraft standing normally),
  `pilot_eye` (where the pilot's eyes are, model frame: the cockpit
  camera), `controls` (the inputs the moving parts respond to, see below)
  and `sources`.
- One node per part, named in lower snake case with `_left` or `_right`
  last (`aileron_left`, `main_wheel_right`). A part that moves with
  another is its child (`elevator_tab` under `elevator`, wheels under gear
  legs).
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
(`sim/src/aero.rs`): positive `elevator` is trailing edge down, positive
`aileron` rolls right, positive `rudder` is trailing edge left. An
aircraft with other inputs (spoilers, gear retraction, a second
propeller) declares them under new names; nothing else needs to change.

`render_model.py`, the model test and the simulator (`model::pose`) all
pose nodes through these records, so the convention is exercised on every
build.

### What the simulator drives

The app (`app/src/scene.rs`) gives these inputs values; a node driven by
any other name stays as drawn.

| Input | Value |
|---|---|
| `elevator`, `aileron`, `rudder` | The flight model's surface commands, -1 to 1 |
| `elevator_trim` | Pitch trim, -1 to 1 |
| `nose_wheel_steering` | The steering angle the flight model gives the pedals, as a fraction of the node's travel |
| `propeller` | Radians turned, from the flight model's engine speed |
| `wheel` | Radians rolled. Each node gets the distance rolled over its own radius, which is the height of its origin above `ground_y`, so wheels of different sizes turn at different rates |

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
| `[livery.materials.<name>]` | `color` (linear RGB), `metallic`, `roughness`: every material the model uses |
| `[controls.<name>]` | `positive`, and `range` or `unit = "rad"` |
| `[parts.<node>]` | One per moving node, below |
| `[checks]` | What the built model is held to, below |
| `[[flight_check]]` | What `flight.toml` shares with this file, below |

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
`[checks.ground]` with `wl` and `resting_on` (the nodes that touch the
ground), and a list of `[[checks.dimension]]`:

| Key | Content |
|---|---|
| `what` | Name shown in the test output |
| `measure` | `extent` (size of the nodes along the axis), `min` or `max` (their extreme, less `above` if given), `origin` (the first node's pivot), `separation` (between the pivots of `from` and `to`) |
| `nodes` | `"all"`, or a list; each listed node counts with everything below it |
| `axis` | `fs`, `bl` or `wl` |
| `equals`, or `at_least` and/or `at_most` | A number, or the path of one in this file (`"overall.length"`, `"gear.nose_axle.0"`) |

Declare one for every overall dimension the documents publish: length,
span, height, tail span, track, wheel base, propeller or rotor diameter,
and where the datum is.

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

**`[[flight_check]]`**: `field` is a path in `flight.toml` (contact
points by name: `"contacts.left main.pos"`), `tolerance` is in SI, and one
of:

| Key | Content |
|---|---|
| `equals` | Path of the same quantity here, converted with `unit` (`length`, `weight`, `angle`) or `scale` |
| `mean_abs` | Path of a list here (a travel), whose mean magnitude is meant |
| `station` | `[FS, BL, WL]`, numbers or paths: the point in the station frame; `mirror = true` for the left-hand twin |

Declare one for every number `flight.toml` takes from the airframe.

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

### 5. `flight.toml` and `flight_test.rs`

`flight.toml` uses the schema of `light_single.toml`, in body axes at
`[cg.reference]`. Say in its header which numbers are sourced and which
are not. `flight_test.rs` loads it with `include_str!("flight.toml")`
and at least stands the aircraft on its wheels and takes off. It can
read the built model too (`model::load` on `assets/aircraft/<id>/
<id>.glb`), and should check that the aircraft stands where the model is
drawn and that its contact points are where the wheels hang, as
`c172sp/flight_test.rs` does.

### 6. `BUILD.bazel` and `README.md`

Call `aircraft_model`, `aircraft_reference` and `aircraft_flight` as
`c172sp/BUILD.bazel` does. In the README, list the sources, what is
published, measured and estimated, and anything a reader would otherwise
get wrong (which attitude the published height applies to, what the
documents contradict).

### Done when

    bazelisk test //assets/aircraft/<id>:all
    bazelisk build //assets/aircraft/<id>:all

pass, the previews look like the aircraft from every side, the deflected
previews show every surface moving the right way, and breaking a hinge
or a dimension on purpose makes the model test fail.

### If the tools do not fit

A new kind of measurement, a new `moves` word, a new articulation kind:
extend `tools/aircraft/` and this file together, in the same change, and
keep the tools free of aircraft names.
