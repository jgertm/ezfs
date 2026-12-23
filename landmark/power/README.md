# Power lines

The `power` tool builds the towers and wires of an overhead power line.
The rule `power_line` in [power_line.bzl](../../assets/landmarks/power_line.bzl) runs the tool.
The [description](../../assets/landmarks/san_mateo_power.json) of a line gives its tower shape and the source of each dimension.

## Glossary

| Term | Meaning |
|---|---|
| DOF | The FAA Digital Obstacle File. |
| Waist | The level where the straight upper body of a tower meets its tapered lower body. |
| Arm | A horizontal frame that holds one wire on each side of a tower. |
| Strain tower | A tower that holds the pull of the wires. At other towers, the wires hang from the arms. |
| Span | The six wires between two adjacent towers. |
| Group | Four adjacent towers and the span after each of them. Each group is one landmark. |

## Sources

| Part | Source |
|---|---|
| Tower position | The `power=tower` nodes of the mapped line |
| Tower height | The DOF obstacle of type `T-L TWR` less than 30 m from the node |
| Tower shape, footing, and wire sag | The description of the line |
| Obstruction lights | The regional obstacle set. The tool gives the set the position of each lit tower. |

## Rules

1. All towers of a line have the same upper body. A strain tower has its own arm heights. A taller tower has more panels below it.
2. A tower that the DOF does not list has a height between the heights of the listed towers beside it.
3. The first and last towers must be in the DOF.
4. The arms are square to the line. At a bend, they halve the angle.
5. A tower in water stands on a concrete frame. A tower on land stands on four concrete piers.
6. A bend of more than 5° has a strain tower. Its wires pull at the arms, and its insulators are in line with the wires.
7. The map tag `line_attachment=suspension` overrides rule 6.
8. All wires of a line have the same ratio of tension to weight.

## Limits

- The wires do not move, and their sag does not change with temperature or load.
- The wires stop at the first and last towers.
- The model omits ladders, work platforms, and signs.
- Aircraft can pass through the towers and wires.

## Levels of detail

| Tolerance (m) | Content |
|---|---|
| 0.1 | All parts |
| 0.5 | No wires |
| 2 | Legs, insulators, footings, and one bar for each pair of arms |
| 4 | Two posts for the four legs, and the arm bars |
| 8 | One post for the four legs. The page fades out the arm bars. |

A level omits a part only after the page has faded that part out.

## Outputs

| File | Content |
|---|---|
| `<name>.entries.json` | The landmark entries |
| `<name>/<group>.<level>.lmk` | The meshes |
| `<name>.positions.json` | The tops of the lit towers, for `surveyor obstacles --positions` |
| `<name>.survey.json` | Each tower with its node, obstacle, ground, and height. The tests read it. |
