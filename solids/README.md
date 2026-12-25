# Solids

An aircraft can strike what the game draws: landmarks, bridges, buildings, masts, wires, and trees.
This crate makes the solids of a flight from the files that the game draws.
[solid.rs](../sim/src/solid.rs) tests the motion of the aircraft against them.
The cameras also use the solids. The Damage row in the pause menu lets the aircraft go through them ([flight settings](../app/flight-settings.md)).

## Glossary

| Term | Meaning |
|---|---|
| Solid | The triangles of one landmark, one tile, or one tree that stands at many places. |
| Course | The straight path of the next 5 s, or the place of a camera that stands still. |
| Piece | A convex part of the aircraft: a strip of a wing, a length of the fuselage, or the propeller disc. |

## Files

A `World` asks for each file that is less than 150 m from the course.
It uses the finest level of each landmark and the finest tiles of the bridges and buildings.
It keeps a file until the file is more than 300 m from the course.
In Air Combat, the `World` also asks for the files along the first 600 m of the line to each enemy ([Air Combat](../combat/README.md)).
The flight asks again each 0.2 s. The first request waits for the first picture.

## Cameras

[sight.rs](../sim/src/sight.rs) keeps the cameras out of hard solids:

- The ground observer stands at the planned place, or at the nearest place round it that is outside and sees the aircraft.
- The observer looks for a new place when something hides the aircraft for 1 s.
- The chase camera comes nearer to the aircraft before a wall is between them. If it would be too near, it goes higher.
- The chase camera ignores what is thinner than 1 m, and the crowns of trees.

The `World` asks for the files near the observer, and near the next place some seconds before the cut.
A picture without flight loads no solids. Its cameras thus do not move.

## A strike

1. Each piece moves from its place before the step to its place after the step.
2. A piece strikes a triangle that comes closer than the radius of the piece.
3. A part that goes 0.3 m through a hard solid breaks off.
4. In leaves, a part breaks off after 2.0 m.
5. The aircraft crashes when the fuselage breaks. The [wreck](../sim/README.md#a-crash) then falls, and hard solids stop it.

The solids of a file can come while the aircraft is inside one of them. A flight can also start there.
The solids of that file then count from when the aircraft is outside all of them.

## Cost

One step of the simulation takes 2 to 4 µs more above a city. It takes up to 0.4 ms while the aircraft is in a building.
A camera takes 0.2 to 28 µs in a frame.
The solids of a flight above San Francisco use 2 MB to 9 MB.

## Tests

`airports_test`, `city_test` and `world_test` read the files of the site:

- The aircraft flies under seven large bridges, and strikes the deck of each.
- 240 random passes low above San Francisco agree with the drawn triangles.
- No runway near San Francisco Bay has an object on it.
- The terminals and jet bridges of three airports are solid. A start at a stand does not break the aircraft.

## Limits

- The wheels strike nothing. They roll on the ground through an object.
- A square represents the propeller disc. The blade tips outside its sides can go through an edge.
- The aircraft does not strike a rotor of a wind turbine, a vehicle, or low plants.
- The aircraft does not strike an Air Combat target. [Air Combat](../combat/README.md) has its own test.
- An object does not move or break.
- The observer does not know the buildings that are more than 150 m from it and from the course. Such a building can hide the aircraft.
- An aircraft that flies through a building without damage takes the chase camera with it.
- With a slow connection, a solid can come after the aircraft. The aircraft then goes through the object.
- The log names a file that cannot be read. The aircraft goes through what that file holds.
- A piece is some centimetres thinner than the drawn aircraft.
