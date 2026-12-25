# Recorded flights

This crate changes a recording of a real flight into a [path](../flightpath/README.md) that the simulator can fly.
An ADS-B receiver makes the recording. The program readsb writes it as a trace file.
The functions are pure. They do not ask a server for data. [adsb](../adsb/README.md) does that.

| Step | File | Result |
|---|---|---|
| Read the file | [trace.rs](src/trace.rs) | Reports in SI units |
| Read the link | [link.rs](src/link.rs) | The aircraft, the day, and the part of the day |
| Remove errors and divide the day | [legs.rs](src/legs.rs), [chain.rs](src/chain.rs) | Legs of correct reports |
| Select the leg and the start | [legs.rs](src/legs.rs) | One leg and a time in the air |
| Find the trace | [fetch.rs](src/fetch.rs), [archive.rs](src/archive.rs) | The next ranges of bytes to read |
| Read the weather | [weather.rs](src/weather.rs) | Reports of airports |
| Find the heights | [path.rs](src/path.rs) | Points in WGS 84 |

## Selection

The link can give a moment (`timestamp`) or a period (`startTime`, `endTime`).
Without these, the first leg through the detailed area is selected. It starts where it comes into the area.
If no leg goes through the area, the first leg is selected.
A flight starts 60 s or more after the aircraft leaves the ground.

## Heights

A report can contain a geometric altitude and a pressure altitude.
The geometric altitude is the height above the WGS 84 ellipsoid. The path uses it directly.
If it is absent, the path uses the pressure altitude and the temperature of the air in the weather.
The reports with both altitudes correct this height.

## Limits

- The wind comes from an airport report. The real wind at 10 000 m can be much stronger. A fast aircraft can then be too slow for the path, up to 1.4 km from it.
- The weather does not change during the flight. It is the report nearest to the start in place and time.
- A near relative flies a type that the simulator does not have: a 737-800 for a different 737, and a CRJ-700 for a different CRJ.
- The program does not fly other types, for example an Airbus A320.
- A report on the ground has no altitude. The path uses the ground of the simulator, or the height of the nearest report in the air.
- Some transponders send a geometric altitude above mean sea level. The path is then wrong by the height of the geoid.
- A recording has no positions of the flaps, the gear, or the throttle. The FMS selects them.
- The aircraft can be slower than the recorded one, or heavier. It then falls behind the path.
- A path has no data between two reports. A gap of an hour becomes a great circle.

## Glossary

| Term | Meaning |
|---|---|
| Report | One position of the aircraft with its time |
| Leg | One flight, from the first movement to the parking position |
| Trace file | All reports of one aircraft on one UTC day |
