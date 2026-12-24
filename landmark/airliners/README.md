# Parked airliners

The `airliners` tool puts an airliner on most stands of an airport.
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
| Livery | The paint of an aircraft. |

## Sources

| Data | Source |
|---|---|
| Position and direction of a stand | The lead-in lines in the pinned OpenStreetMap extract |
| Buildings, jet bridges, taxiways and taxilanes | The same extract |
| Size of each type | The airport planning documents of Boeing and Embraer, in [kinds.rs](kinds.rs) |
| Clearances | ICAO Annex 14, volume I, 3.13.7 and table 3-1 |
| Ground height | The terrain at the three legs |

## Rules

The map gives no aircraft type. The tool uses these rules.

1. The nose points to the end of the line that is nearer to a building or a jet bridge.
2. The nose wheel stops at that end. It stops up to 12 m before the end if the nose needs clearance.
3. A stand with two jet bridges at its door takes a 787-9 or a 777-300ER.
4. Each other stand takes a 737-800 or an E175. The share of the E175 is about 20 %.
5. An airliner keeps its clearance from each building and each other airliner.
6. An airliner stays 22.5 m or more from the centre line of each taxiway and taxilane.
7. The tool leaves about 6 % of the chosen stands empty.
8. The `PARKED_AIRCRAFT` [noise](../../noise/README.md) stream makes each random choice from the position of the stand.
9. Half of the four liveries have lit cabins at night.

## Levels of detail

One landmark holds the airliners of one type and one livery in a square of 250 m.
The renderer draws all copies of one shape together.

| Level | Tolerance | Triangles for each airliner | Contents |
|---|---|---|---|
| 0 | 0.05 m | 726 to 886 | All parts |
| 1 | 0.25 m | 308 | No fairing or exhaust cone. The wheels of a leg are one block. |
| 2 | 0.7 m | 138 | No windows, wheels or pylons |
| 3 | 2 m | 52 | The fuselage, the wings and the fin |

An airliner casts a shadow only into the shadow maps within 900 m of the camera.

## Limits

- The tool has four types. It has no freighter with four engines and no light aircraft.
- The type of an airliner is plausible, not actual.
- An airliner does not move. An aircraft in flight passes through it.
