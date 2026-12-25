# Bombardier CRJ-700

The model represents the CL-600-2C10, a regional airliner with two CF34-8C5B1 turbofans at the rear of the fuselage.
It has slats, double-slotted flaps, spoilers, thrust reversers, winglets, and a stabiliser on the fin that moves for trim.
The livery is our own.

| Task | Command |
|---|---|
| Build the aircraft | `bazelisk build //assets/aircraft/crj7:all` |
| Compare published performance | `bazelisk run //assets/aircraft/crj7:flight_fit -- --report` |
| Run the checks | `bazelisk test //assets/aircraft/crj7:all` |

## Sources and coordinates

The [source register](reference/documents.toml) identifies the documents. Each one is public. None is an operator's or a crew's manual.
Bombardier's airport planning manual gives the shape, the weights, the field lengths, the approach speed, and the payload with range.
The certificates of the EASA and the UK CAA give the limits, the thrust, and the noise.
The airframe uses metres and kilograms. Station zero is the tip of the nose. Waterline zero is the ground at the main wheels.
The aircraft stands 1.8 degrees nose down.
The [airframe data](airframe.toml) identifies measured, published, and estimated values.

## Visual model

The [model](model.py) makes the outline from the sections in the airframe data. We measured these sections on Bombardier's drawing.
A part of the aircraft that the sources do not show is an estimate:

- The interior of the flight deck and the [instrument panel](../../../app/src/instruments.md). Bombardier gives the pilot's view, and thus the station and the height of the eyes.
- The shape of the slats, the flap tracks, and the reversers.
- The gear legs and how they fold. A dark disc shows each wheel well.
- The thickness of the wing and the tail.

The flight deck has no control columns, because the panel would show in front of them.

## Flight checks

The [handbook checks](handbook.rs) compare five published figures with the simulation. All agree within their tolerances.
The [flight checks](flight_test.rs) fly the take-offs, the landings, and the climb on one engine.

| Check | Published | Simulated |
|---|---:|---:|
| Approach speed, flaps 45, 25,000 kg | 125.0 kt | 123.6 |
| Approach speed, flaps 45, 30,391 kg | 135.5 kt | 136.2 |
| Approach speed, flaps 45, 34,000 kg | 143.3 kt | 144.1 |
| Fuel in the cruise, 27,000 kg | 2.67 kg/nmi | 2.73 |
| Fuel in the cruise, 29,000 kg | 2.90 kg/nmi | 2.83 |
| Take-off field length, flaps 20, 56,000 lb | 3,556 ft | 3,720 |
| Take-off field length, flaps 20, 62,000 lb | 3,962 ft | 4,370 |
| Take-off field length, flaps 20, 68,000 lb | 4,587 ft | 5,110 |
| Take-off field length, flaps 20, 75,000 lb | 5,499 ft | 6,130 |
| Landing field length, flaps 45, 26,000 kg | 1,384 m | 1,490 |
| Landing field length, flaps 45, 30,391 kg | 1,548 m | 1,620 |
| Landing field length, flaps 45, 34,000 kg | 1,681 m | 1,710 |
| Certified noise beside the take-off | 89.4 EPNdB | 91.5 |

The approach speeds and the fuel fix two values of the model. They are thus not independent.
The effect of the flaps on the stall was set with the take-off lengths, which are still 5% to 11% too long.
The noise beside the take-off is an independent check. The landing lengths are too, but for the height of the flare, which gives a soft touchdown.

## Sound

The [sound](../../../sound/README.md) comes from the state of the two engines: the core, the two streams of the jet, and the fan.
The level of the fan is fitted to the certified noise below the approach, and has the noise of the flaps and the gear in it.

## Flight model limits

- No published figure was found for these values, which are estimates:
  - the altitude and the speed of the published range, which give the drag in the cruise
  - the travel of the controls, the forces that they need, and the yaw damper
  - the strength of the spoilers and the reversers
  - the area that the slats and the flaps add, and the angle of the wing on the fuselage
  - the inertia, and the height of the centre of gravity
  - the idle speed of the engines, and the times of the engines, the flaps, and the gear
  - the arms of the cabin, the holds, and the tanks
- The grip of the brakes is that of the 737-800.
- The slats go to their full travel at flaps 1.
- An engine adds its reserve thrust at full throttle when the other one stops, at any height and speed. The aircraft does this only near the ground.
- The aircraft has no stick shaker, stick pusher, Mach trim, or elevator feel that changes with the speed.
- The brakes do not become hot. The tyres have no speed limit.
- No take-off setting of the stabiliser was found. The start has the trim for the least pilot force, with flaps 20. This includes the pull at the rotation, so the nose rises hands off in the climb.
- The [flight model](../../../sim/README.md) has the limits of the turbofan and the spoilers.

See the [aircraft format](../README.md) for common inputs.
