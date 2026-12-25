# Parked airliners and jet bridges

The `airliners` tool puts an airliner on most stands of an airport.
It puts each mapped jet bridge to the door of an airliner.
The rule `parked_airliners` in [airliners.bzl](../../assets/landmarks/airliners.bzl) runs the tool.
The tool applies to each airport whose lead-in lines OpenStreetMap has.

## Glossary

| Term | Meaning |
|---|---|
| Stand | A place on the apron where an aircraft parks. |
| Lead-in line | The painted line that the nose wheel follows to its stop. OpenStreetMap has it as an `aeroway=parking_position` way. |
| Jet bridge | The movable corridor from the terminal to an aircraft door. |
| Taxilane | A path on the apron for aircraft that go to a stand. |
| Clearance | The smallest distance between an aircraft on a stand and any object. |
| Rotunda | The fixed post about which a jet bridge swings. |
| Cab | The part at the end of a jet bridge that turns to the aircraft. |
| Sill | The bottom of an aircraft door. |
| Livery | The paint of an aircraft. |

## Sources

| Data | Source |
|---|---|
| Position and direction of a stand | The lead-in lines in the pinned OpenStreetMap extract |
| Buildings, jet bridges, taxiways and taxilanes | The same extract |
| Lengths and angles of a jet bridge | The data sheet of Oshkosh AeroTech, in [bridges.rs](bridges.rs) |
| Steepest floor of a jet bridge | FAA AC 150/5220-21C, figure 6 |
| Shape, size, door and sill of the 737-800 and the CRJ-700 | The playable models, through [parked shapes](../parked/README.md) |
| Size, doors and sills of the 787-9 and the 777-300ER | The airport planning documents of Boeing, in [kinds.rs](kinds.rs) |
| Clearances | ICAO Annex 14, volume I, 3.13.7 and table 3-1 |
| Ground height | The terrain at the three legs |

## Rules

The map gives no aircraft type. The tool uses these rules.

1. The nose points to the end of the line that is nearer to a building or a jet bridge.
2. The nose wheel stops at that end. It stops up to 12 m before the end if the nose needs clearance.
3. A stand with two jet bridges at its door takes a 787-9 or a 777-300ER.
4. Each other stand takes a 737-800 or a CRJ-700. The share of the CRJ-700 is about 20 %.
5. An airliner keeps its clearance from each building and each other airliner.
6. An airliner stays 22.5 m or more from the centre line of each taxiway and taxilane.
7. The tool leaves about 6 % of the chosen stands empty.
8. The `PARKED_AIRCRAFT` [noise](../../noise/README.md) stream makes each random choice from the position of the stand.
9. Half of the four liveries have lit cabins at night.

## Jet bridges

OpenStreetMap has each jet bridge as an `aeroway=jet_bridge` way.

1. The longest straight part near the end of the way is the tunnel. The rotunda is at its start.
2. A jet bridge goes to the nearest free door within 24 m of its mapped end.
3. A 787-9 and a 777-300ER have two doors for jet bridges. The other types have one.
4. A jet bridge is 12.46 m to 47.21 m long. It swings 87.5° or less to each side.
5. The floor is 4.5 m above the apron at the rotunda. It is at the sill at the cab.
6. The floor slopes 1 in 12 or less. The tool changes the height at the rotunda if necessary.
7. A jet bridge without a door waits near its mapped line, clear of the airliners.
8. The tool omits a jet bridge that has no clear position, or whose tunnel is inside a building.

One landmark holds the jet bridges of a square of 250 m.
A jet bridge has 344, 216, 112 and 48 triangles at the four levels, plus 16 for each part of its walkway.

## Levels of detail

One landmark holds the airliners of one type and one livery in a square of 250 m.
The renderer draws all copies of one shape together.
All [landmarks of one type](../parked/README.md#landmarks) share their files.

The [parked shapes](../parked/README.md#levels) give the levels of the 737-800 and the CRJ-700.
The table gives the levels of the 787-9 and the 777-300ER.

| Level | Tolerance | Triangles for each airliner | Contents |
|---|---|---|---|
| 0 | 0.05 m | 854 to 934 | All parts |
| 1 | 0.25 m | 332 | No fairing or exhaust cone. The wheels of a leg are one block. |
| 2 | 0.7 m | 138 | No windows, wheels or pylons |
| 3 | 2 m | 52 | The fuselage, the wings and the fin |

An airliner casts a shadow only into the shadow maps within 900 m of the camera.

## Limits

- The outside sizes of a jet bridge are estimates. The data sheet has only the inside sizes.
- All jet bridges are of one kind with two tunnels. They have no glass walls.
- All gates have one floor height.
- The tool has four types. It has no freighter with four engines and no light aircraft.
- No playable aircraft has the shape of a 787-9 or a 777-300ER. Those two have simple shapes from tables.
- The type of an airliner is plausible, not actual.
- An airliner does not move.
