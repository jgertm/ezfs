# Flight path

A flight path is a list of points in time order. A recorded flight becomes a flight path. The FMS of the [flight session](../session/README.md#fms) flies it.

Each `Point` has these values:

| Field | Value |
|---|---|
| `utc` | Time, UTC, in seconds since 1970, as POSIX counts them |
| `lat`, `lon` | WGS 84 latitude and longitude, rad |
| `height` | Height above the WGS 84 ellipsoid, m |
| `on_ground` | The aircraft is on the ground |
| `true_airspeed` | m/s, optional |
| `track` | True track over the ground, rad clockwise from north, optional |
| `vertical_speed` | m/s, up is positive, optional |
| `bank` | rad, right is positive, optional |

`Path::new` refuses fewer than two points, a value that is not finite, a position off the earth, and times that do not increase.
The source of the points converts its units, its datum, and its pressure altitudes.

`Path::at` gives the position, the velocity, and the ground flag at a time.

- The path goes through each point.
- The horizontal position and the velocity are continuous. A long leg follows the great circle.
- The height does not go past the heights at the two ends of a leg.

`Path::lands_within` tells if the path is on the ground within a number of seconds after a time.
