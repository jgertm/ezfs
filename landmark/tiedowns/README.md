# Parked light aircraft

The `tiedowns` tool puts light aircraft on the aprons of the airfields in a region.
The rule `light_aircraft` in [light_aircraft.bzl](../../assets/landmarks/light_aircraft.bzl) runs the tool.
The tool applies to each airfield in the OpenStreetMap file. It has no list of airports.

## Glossary

| Term | Meaning |
|---|---|
| Apron | The paved area where aircraft park. |
| Tie-down | A place for one light aircraft, with anchors for ropes. OpenStreetMap has it as an `aeroway=parking_position` node. |
| Taxilane | A path between the rows of parked aircraft. |
| Object free area | The area beside a runway, a taxiway or a taxilane that has no objects. |
| Livery | The paint of an aircraft. |

## Sources

| Data | Source |
|---|---|
| Airfields, aprons, tie-downs, taxilanes, buildings and roads | The pinned OpenStreetMap file |
| Buildings that the map does not have | The lidar survey of a [measured airport](../../assets/airports/airports.bzl) |
| Airports without tie-downs | `TRNS_STRG_TIE_FLAG` in the FAA airport data |
| Distances between aircraft, and to taxiways and runways | FAA AC 150/5300-13B, in [places.rs](places.rs) |
| Shapes and sizes | The playable models, through [parked shapes](../parked/README.md) |
| Ground height | The terrain at the three wheels |

## Rules

1. An aircraft stands on each mapped tie-down. Its nose points to the nearest taxilane, across the row.
2. On an apron, rows stand on both sides of each taxilane. The noses point to the taxilane.
3. Farther than 40 m from each taxilane, rows stand along the longest side of the apron.
4. An aircraft stays out of each object free area. On a mapped tie-down, it stays out of the runway safety area.
5. An aircraft stays 3 m from a building, 2 m from a road or a fence, and 15 m from a helipad.
6. An apron with lead-in lines or jet bridges is for airliners. It has no light aircraft.
7. An unpaved apron and a military airfield have no light aircraft.
8. An airport has no light aircraft if its FAA record says that it has no tie-downs.
9. An airfield with a runway longer than 2,000 m has 40 light aircraft or fewer, plus those on mapped tie-downs.
10. An airfield has aircraft on 55 % to 85 % of its places.

The `PARKED_AIRCRAFT` [noise](../../noise/README.md) stream makes each random choice from the position.
[kinds.rs](kinds.rs) has the types, their shares and their liveries. To add a type, add a row and its `parked_shape`.

## Landmarks

One landmark holds up to three aircraft of one type and one livery in a square of 125 m.
All [landmarks of one type](../parked/README.md#landmarks) share their files.

## Limits

- The number and the types of the aircraft are plausible, not actual. The FAA data has no number of based aircraft.
- Only the FAA records tell the tool that an airport has no tie-downs.
- An airfield without a mapped apron or tie-down has no light aircraft.
- The tool has three types with one engine. It has no twins, jets or helicopters.
- Tie-downs have no painted marks and no ropes.
