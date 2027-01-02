# Parked shapes

The `shape` tool makes the shape of a parked aircraft from its playable model.
The rule `parked_shape` in [defs.bzl](defs.bzl) runs the tool. A change of the playable model changes the parked aircraft.
The [airliners](../airliners/README.md) and the [light aircraft](../tiedowns/README.md) use these shapes.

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
5. It removes triangles from the flat areas of the fuselage and the engines at levels 1 to 3.
6. It writes a mesh for each level, and the sizes that a stand needs in `<name>.size.json`.

The names of the nodes and the materials in the model tell the tool the parts and the paints.

## Levels

The table gives the tolerance for a fuselage of 3.76 m. A narrower aircraft has a smaller tolerance in the same ratio.

| Level | Tolerance | Triangles of a 737-800 | Contents |
|---|---|---|---|
| 0 | 0.02 m | 10 877 | The triangles of the playable model, and bodies that fill the gaps |
| 1 | 0.05 m | 2 908 | All parts as skins. The windows are a texture. |
| 2 | 0.12 m | 1 788 | No hubs and no small antennas |
| 3 | 0.3 m | 986 | No engine intakes. The wheels of a leg are one block. |
| 4 | 0.8 m | 636 | Simple engines. No wheels in fairings. |
| 5 | 2 m | 228 | The fuselage, the wings, the tail and the engines. No stripes and no cabin windows. |

Level 0 has closed bodies inside the wings, the tail and the fin. They fill the thin gaps between the panels and about the flaps and the rudder.
Level 0 has no door lines. The gaps and the door lines are thinner than one pixel, so they made dots that flicker.
Each vertex carries the thickness of its part. The renderer makes a part that is thinner than one pixel wider, so it does not flicker.
The stripes and the windows stay to level 4. A stripe that disappears at a change of level is visible, also if it is thinner than one pixel.

## Shadows

A shadow map takes the level whose tolerance is not more than one texel of the map.
Parked aircraft make shadows in the three maps nearest to the camera, up to approximately 900 m.

## Liveries

A shape has four paints that a livery replaces: the body, the tail, the stripes, and the belly.
The liveries are invented. They show no name and no logo.
A cabin finish is dark or lit.

## Landmarks

The library [stand.rs](stand.rs) makes the landmarks of parked aircraft.
All landmarks of one aircraft type have the same mesh files, so the page downloads a file once.
The `copies` of a landmark in the [index](../src/index.rs) give the place of each aircraft and its livery.

## Test

`parked_test` reads the meshes that the build made for the page. It does these checks:

- It compares the outline of each level with the playable model from three directions.
- It draws each level from 15 directions. No level lets the background show through a solid part.
- It counts the dots of level 0 at the pixel size at which the aircraft is passed.
