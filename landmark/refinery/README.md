# Industrial sites

The `refinery` tool builds an industrial site from two sources only.
The sources are the pinned OpenStreetMap extract and the FAA Digital Obstacle File (DOF).
The rule `industrial_site` in [refinery.bzl](../../assets/landmarks/refinery.bzl) runs the tool.

## Glossary

| Term | Meaning |
|---|---|
| Site box | The latitude and longitude limits of the site. A feature is in the site if the centre of its outline is in the box. |
| Listed stack | A DOF obstacle of type `STACK` or `REFINERY` in the site box. |
| Copy | One placement of a shared unit shape, with its own position and scale. |
| Tank group | The tanks with one roof type and one shell finish. Each group has one unit shape. |
| Floating roof | A roof that floats on the contents of an open-top tank, below the shell rim. |
| Lamp square | One square of a 70 m grid over the site. It holds one lamp or no lamp. |

## What the tool builds

| Part | Source | Shape |
|---|---|---|
| Tank | Each mapped `man_made=storage_tank` outline | A cylinder with a flat roof or a floating roof. The diameter gives the outline area. |
| Stack | Each listed stack and each mapped `man_made=chimney` node | A tapered cylinder with a dark top band. |
| Pier | One mapped `man_made=pier` outline | A flat deck above the water. |
| Lamps | The mapped `industrial=refinery` areas and the pier | Area lamps at random positions. The tool puts no lamp on a tank. The pier lamps light the deck. |
| Obstruction lights | The stacks | Red lights by the rules in [dof.rs](../../surveyor/src/dof.rs). |

A mapped chimney less than 30 m from a listed stack is that stack.
The stack then uses the mapped position and the DOF height.
A listed stack without a mapped chimney uses the DOF position.

## Rules

The map gives no height for a tank or an unlisted chimney. The tool uses these rules.

1. A tank height is a whole number of 8 ft shell courses. The number is about (4.9 m + 0.12 × diameter) / 2.44 m.
2. The `INDUSTRIAL_SITE` [noise](../../noise/README.md) stream adds or removes one course for half of the tanks.
3. A tank has three to eight courses.
4. An unlisted chimney is 30 m to 50 m high. The noise stream sets the height.
5. A stack has a diameter of 2 m plus 5 % of its height. The top diameter is 80 % of the base diameter.
6. The pier deck is 5 m above the water and 1.2 m thick.
7. A lamp square holds a lamp at a chance of 0.6. The noise stream sets the chance and the lamp position in the square.
8. A lamp is 3,000 K. A site lamp is 12 m above the ground. A pier lamp is 8 m above the deck.
9. A lamp gives 15,300 lm. 0.65 % of its light goes above the horizontal. An aircraft above the site sees this part.
10. The light above the horizontal makes the site from 5 km approximately as bright as the city near it. The gallery scene `refinery-5km-night` shows this.
11. A tank 30 m or more in diameter has a floating roof. The roof is 30 % of the tank height below the rim. Its finish is dark.
12. The shell finish of a tank is white, off-white, pale grey, tan, or silver-grey. The shares are 35, 25, 20, 12, and 8 %.
13. A tank with a floating roof is white, off-white, or pale grey. The noise stream puts the tanks in order, and the order sets the finish.

No existing finish shows rust streaks. The tool uses no rust finish.

## Lights

The DOF gives a lighting code for each listed stack.

- If the code gives lights, the regional obstacle set draws them. The tool writes the crown position for that set.
- If the code is `N`, the stack has no lights.
- If the code is `U` (not known), the tool adds red lights by the DOF rules for the stack height.
- An unlisted chimney also gets red lights by those rules.

## Levels of detail

| Part | Sides at each level | Tolerance (m) |
|---|---|---|
| Tanks | 32, 12, 6 | 0.25, 1.5, 6 |
| Stacks | 16, 6 | 0.1, 0.8 |
| Pier | One level | 0 |

The tool encodes the stacks as copies of one shape.
The tool puts all tanks in one mesh, because the finish of a copy cannot change. One mesh needs one draw call.
Each tank is the unit shape of its group, scaled and moved to its position.

## Outputs

| File | Content |
|---|---|
| `<name>.entries.json` | The landmark entries: tanks, stacks, and pier |
| `<name>/<part>.<level>.lmk` | The meshes |
| `<name>/pier.lights.json` | The pier lamps. The pier entry names this file. |
| `<name>.lights.json` | The site lamps and the red lights that the tool adds |
| `<name>.positions.json` | The crowns of the lit listed stacks, for `surveyor obstacles --positions` |
| `<name>.ownership.json` | The tank and pier ways. The regional buildings omit them. |
| `<name>.survey.json` | Each tank, stack, and the pier, with its source. The tests read it. |
