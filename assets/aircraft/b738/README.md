# Boeing 737-800

The model represents the airliner with two CFM56-7B26 turbofans and blended winglets.
It has slats, double-slotted flaps, spoilers, thrust reversers, an autobrake, and a stabiliser that moves for trim.
The livery is our own.

| Task | Command |
|---|---|
| Build the aircraft | `bazelisk build //assets/aircraft/b738:all` |
| Compare published performance | `bazelisk run //assets/aircraft/b738:flight_fit -- --report` |
| Run the checks | `bazelisk test //assets/aircraft/b738:all` |

## Sources and coordinates

The [source register](reference/documents.toml) identifies the documents. Each one is public. None is an operator's or a crew's manual.
Boeing's airport planning document gives the shape, the weights, the runway lengths, and the payload with range.
Reports of accident investigations give the approach speed, the lift past the stall, and the records of a flight.
The certificates of the FAA, the EASA, and the UK CAA give the limits, the thrust, and the fuel flow.
The airframe uses metres and kilograms. Station zero is the tip of the nose. Waterline zero is the ground.
The [airframe data](airframe.toml) identifies measured, published, and estimated values.

## Visual model

The [model](model.py) makes the outline from the sections in the airframe data. Boeing's drawing gives the plan of the wing and the tail.
A part of the aircraft that the sources do not show is an estimate:

- The shape of the windows, the flight deck, and the [instrument panel](../../../app/src/instruments.md). Boeing gives the position of the pilot's eyes.
- The shape of the slats, the Krueger flaps, the flap tracks, and the reversers.
- The gear legs and how they fold. The main wheels have no doors, as on the aircraft. A dark disc shows each wheel well.
- The thickness of the wing and the tail.

The flight deck has no control columns, because the panel would show in front of them.

## Flight checks

The [handbook checks](handbook.rs) compare ten published figures with the simulation. All agree within their tolerances.
The [flight checks](flight_test.rs) fly the take-offs, the landings, and the go-around.

| Check | Published | Simulated |
|---|---:|---:|
| Approach speed, flaps 30, 58.5 t | 140 kt | 137 |
| Approach speed, flaps 40, 66.4 t | 142 kt | 144 |
| Angle of attack of the greatest lift, flaps 40 | 19.7° | 19.0° |
| Fan speed on the recorded approach, flaps 30, 54 t | 65% | 65% |
| Fan speed of the recorded go-around | 101% | 100.5% |
| Fuel in the cruise at 39,000 ft, 55.9 t | 4.89 kg/nmi | 4.96 |
| Take-off field length, 120,000 lb | 3,750 ft | 3,830 |
| Take-off field length, 140,000 lb | 4,750 ft | 5,170 |
| Take-off field length, 160,000 lb | 6,200 ft | 6,670 |
| Take-off field length, 174,200 lb | 7,800 ft | 7,970 |
| Landing field length, 110,000 lb | 4,440 ft | 4,930 |
| Landing field length, 146,300 lb | 5,800 ft | 5,360 |
| Certified noise beside the take-off | 93.8 EPNdB | 96.2 |

The take-off lengths are the longest of three: with both engines, with one that fails, and to the stop.
The grip of the brakes and the effect of the flaps on the stall were set with the field lengths. These are thus not independent.
The test looks for the flaps, the V1, and the VR that give the shortest length.

## Sound

The [sound](../../../sound/README.md) comes from the state of the two engines: the core, the two streams of the jet, and the fan.
The certified noise beside the take-off is an independent check. The level of the fan is fitted to the certified noise below the approach.
The noise of the flaps and the gear is thus in the level of the fan.

## Flight model limits

- No published figure was found for these values, which are estimates:
  - the flap and gear speeds, but for flaps 15 and 30, and the times that the flaps and the gear take
  - the travel of the controls and the forces that they need, but for the full pull
  - the strength of the spoilers and the reversers
  - the yaw damper
  - the area that the slats and the flaps add, and the angle of the wing on the fuselage
  - the idle speed of the engines, and the time to spool up
  - the arms of the cabin, the holds, and the tanks
- Pilots report the decelerations of the autobrake. No published figure was found.
- The inertia comes from a published simulation model whose basis was not examined.
- The slats go to their full travel at flaps 1. The aircraft has a position between, and extends the slats from it near the stall.
- The yaw and the side force in a sideslip are probably about two times too large. This is a judgement from typical jet transports. No measured data was found.
- After the stall, the lift with flaps 40 falls less than Boeing's curve does. At 25 degrees it is 85% of the greatest lift, and the curve has 65%.
- The aircraft has no stick shaker, stick pusher, speed trim, Mach trim, or elevator feel that changes with the speed.
- The take-off trim is Boeing's for flaps 1 and 5. The aircraft starts with flaps 5. The zero of the trim indicator is an estimate.
- The brakes do not become hot. The tyres have no speed limit.
- The published runway lengths are for the wing without winglets.
- The [flight model](../../../sim/README.md) has the limits of the turbofan, the spoilers, and the autobrake.

See the [aircraft format](../README.md) for common inputs.
