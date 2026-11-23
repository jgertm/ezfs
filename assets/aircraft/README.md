# Aircraft

`light_single.toml` is the aircraft the app flies today: flight model
coefficients and a box model in one file. Newer aircraft get a directory
each, built with the macros in `aircraft.bzl`:

| File | What |
|---|---|
| `airframe.toml` | Dimensions, moving parts and their limits, in the manufacturer's stations and units, each table with its source |
| `model.py` | `build(airframe)`: the shape as a model description (see `tools/blender/README.md`) |
| `flight.toml` | Flight model, same schema as `light_single.toml` |
| `reference/*.toml` | Published performance and loading data, with citations, for validating the flight model |
| `BUILD.bazel` | `aircraft_model(...)` and `aircraft_reference(...)` |

    bazelisk build //assets/aircraft/c172sp                    # c172sp.glb
    bazelisk build //assets/aircraft/c172sp:c172sp_preview     # PNG views
    bazelisk test //assets/aircraft/...

To add an aircraft, copy that layout: write its `airframe.toml` from its
documents, a `model.py` over it, and call the two macros.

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

The model frame is the renderer's body frame (`app/src/scene.rs`) moved
to the datum. The origin is the datum rather than the centre of gravity
because the centre of gravity moves with loading and the airframe does
not. A model file records one reference centre of gravity, the loading
its `flight.toml` describes.

## The model file

glTF 2.0 binary, one file per aircraft.

- One root node named after the aircraft directory. Its `extras.aircraft`
  holds `name`, `icao_type`, `units`, `axes`, `origin`, `reference_cg`
  (model frame, metres), `reference_weight_kg`, `ground_y` (height of the
  ground under the wheels with the aircraft standing normally) and
  `sources`.
- One node per part, named in lower snake case with `_left` or `_right`
  last (`aileron_left`, `main_wheel_right`). A part that moves with
  another is its child (`elevator_tab` under `elevator`, wheels under gear
  legs).
- Nodes carry translations only: no rotation, no scale. A node's axes are
  the model's axes, and its origin is the part's pivot: a point on the
  hinge line, the wheel's axle, the propeller hub.
- Materials are flat: base colour, metallic and roughness. No textures
  and no texture coordinates. Normals are included.

### Moving parts

A node that moves has `extras.articulation`:

| Key | Meaning |
|---|---|
| `kind` | `hinge`: rotation about `axis` through the node origin. `slide`: translation along `axis`. `spin`: unlimited rotation about `axis` |
| `axis` | Unit vector in the model frame. Rotations follow the right-hand rule |
| `min`, `max` | Limits in `unit` (`rad` or `m`), `min` negative or zero. Absent for `spin` |
| `positive` | What a positive displacement of this node does, in words ("trailing edge down") |
| `control` | The input that drives it: `aileron`, `elevator`, `rudder`, `flap`, `elevator_trim`, `nose_wheel_steering`, `propeller`, `wheel`, `nose_strut`, `main_gear_flex` |
| `sense` | +1 or -1: how the control's sign maps to this node's |
| `source`, `basis`, `tolerance` | Where the limits come from |

To pose a node from a control value `c` in [-1, 1]: let `s = c * sense`;
the displacement is `s * max` if `s` is positive, `-s * min` otherwise.
That gives unequal travels correctly: full right aileron raises the right
aileron 20 degrees and lowers the left 15. Flaps and one-sided parts take
0 to 1. A `spin` takes an angle in radians.

Control signs follow the simulation (`sim/src/aero.rs`): positive
elevator is trailing edge down, positive aileron rolls right, positive
rudder is trailing edge left.

`render_model.py` and the model test both pose nodes through these
records, so the convention is exercised on every build.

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
wrong way.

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
