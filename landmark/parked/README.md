# Parked shapes

The `shape` tool makes the shape of a parked aircraft from its playable model.
The rule `parked_shape` in [defs.bzl](defs.bzl) runs the tool. A change of the playable model changes the parked aircraft.
The [airliners](../airliners/README.md) use these shapes.

## Glossary

| Term | Meaning |
|---|---|
| Level | One of the six shapes of an aircraft. Level 0 is the finest. |
| Tolerance | The largest difference between a level and the playable model. The renderer keeps it below one pixel. |
| Skin | A closed surface that the tool measures on the outside of a part. |
| Livery | The paint of an aircraft. |

## Procedure of the tool

1. The tool puts the model on its wheels, with the flaps up and the propeller stopped.
2. It divides the model into the fuselage, the engines, the wings, the tail, the wheels, and the thin parts.
3. For level 0, it removes each triangle that cannot be seen from outside. It then removes triangles from flat areas.
4. For levels 1 to 5, it measures a skin for each part. It omits a part that is inside an engine.
5. It writes a mesh for each level, and the sizes that a stand needs in `<name>.size.json`.

The names of the nodes and the materials in the model tell the tool the parts and the paints.

## Levels

The table gives the tolerance for a fuselage of 3.76 m. A narrower aircraft has a smaller tolerance in the same ratio.

| Level | Tolerance | Triangles of a 737-800 | Contents |
|---|---|---|---|
| 0 | 0.02 m | 11 669 | The triangles of the playable model |
| 1 | 0.05 m | 3 828 | All parts as skins. The windows are a texture. |
| 2 | 0.12 m | 2 224 | No hubs and no small antennas |
| 3 | 0.3 m | 1 292 | No engine intakes. The wheels of a leg are one block. |
| 4 | 0.8 m | 596 | No cabin windows |
| 5 | 2 m | 244 | The fuselage, the wings, the tail and the engines |

Each vertex carries the thickness of its part. The renderer makes a part that is thinner than one pixel wider, so it does not flicker.

## Liveries

A shape has four paints that a livery replaces: the body, the tail, the stripes, and the belly.
The liveries are invented. They show no name and no logo.
A cabin finish is dark or lit.

## Landmarks

The library [stand.rs](stand.rs) makes the landmarks of parked aircraft.
All landmarks of one aircraft type have the same mesh files, so the page downloads a file once.
The `copies` of a landmark in the [index](../src/index.rs) give the place of each aircraft and its livery.

## Test

`parked_test` compares the outline of each level with the playable model from three directions.
