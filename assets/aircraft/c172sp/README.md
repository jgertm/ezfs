# Cessna 172S Skyhawk SP

The model represents the 180 hp, 2,550 lb Skyhawk SP with conventional instruments.
Select the aircraft from the pause menu or use `aircraft=c172sp` in the address.

| Task | Command |
|---|---|
| Build the model | `bazelisk build //assets/aircraft/c172sp:all` |
| Run the aircraft checks | `bazelisk test //assets/aircraft/c172sp:all` |
| Print the handbook comparison | `bazelisk run //assets/aircraft/c172sp:flight_fit -- --report` |

## Geometry and sources

The model uses the Cessna 172S Information Manual, the maintenance manual, and EASA type certificate IM.A.051.
The [source register](reference/documents.toml) identifies the documents. The [airframe data](airframe.toml) gives the dimensions and their sources.

Published dimensions set the overall length, span, gear track, wheelbase, propeller diameter, and control travels.
The three-view of the NAV III manual gives the outlines, widths and heights.
The side view shows the aircraft 6.4° nose up. Turned level, its firewall and tail agree with the published stations within 0.2 in.
The published length is the length along the ground in that attitude.
The 1969 to 1976 service manual gives the stabilizer incidence of −3.5°. The drawing gives −3.1°.

Compare the drawing with level projections of the model. This table gives the root mean square distance between the two outlines.

| Part | Side view, in | Plan view, in |
|---|---:|---:|
| Fuselage | 0.13 | 0.56 |
| Wing | 0.56 | 0.22 to 0.44 |
| Fin and rudder | 0.23 and 0.19 | — |
| Stabilizer and elevator | — | 0.31 and 0.44 |
| Wheel fairings | 0.17 | — |
| Propeller and spinner | 0.21 | — |

The plan view is 1 % short along the fuselage. The front view is squashed, so only its widths are used.

## Speeds for the pilot

The [speed tables](reference/speeds.toml) preserve the handbook units, weights, and flap settings.
Use the handbook airspeed calibration for comparisons with the simulator.
The model can require a higher lift-off speed than the handbook at maximum mass. Tail clearance limits its ground pitch.

## Performance and handling

The [handbook checks](handbook.rs) give each test condition, reference, and tolerance. All 299 checks pass.

| Condition | Handbook | Simulated |
|---|---:|---:|
| Static engine speed, RPM | 2350 | 2342 |
| Stall, flaps 0 / 10° / 30°, forward centre of gravity, KCAS | 53 / 51 / 48 | 52.6 / 51.0 / 48.1 |
| Maximum speed at sea level, KTAS | 126 | 129.3 |
| Rate of climb at sea level, 20 °C, ft/min | 710 | 763 |
| Rate of climb at the service ceiling, ft/min | 100 | 130 |
| Glide ratio at the handbook speed | 9.1 | 10.2 |
| Best glide speed, KCAS | 68.4 | 74.8 |
| Landing roll, sea level, 20 °C, ft | 585 | 590 |
| Landing over 50 ft, sea level, 20 °C, ft | 1350 | 1359 |
| Take-off roll, 8,000 ft, 0 °C, ft | 1820 | 2085 |

Three of four fits from different starts agree. The fourth stops at a worse solution.
Wing drag and propeller drag can replace each other. The other parameters agree more closely.

Two engine parameters stop at the end of their ranges:

- Friction stops at 0.08. A lower value gives more power at altitude, where the handbook engine is stronger than the model.
- Ram recovery stops at 0.2. A larger value increases the maximum speed, which is already 3 kt too high.

These differences remain:

- The glide is 12 % too flat, and its best speed is 6 kt too high.
- The take-off roll at 8,000 ft is up to 23 % too long. The distance over the obstacle agrees.
- The angle of the take-off mark on the trim wheel is not published. The start has the trim for the least pilot force. At full power hands off, the aircraft rolls left, because it has no aileron trim.
- At 10,000 ft on a cold day, full throttle gives up to 100 RPM and 6 % of rated power less than the handbook.

The stall speed changes by less than 1 kt with the entry speed. At 1,900 lb it follows the square root of the weight.
At the maximum level speed, the trimmed aircraft needs no pedal force.
Below the cruise speed, the aircraft rolls left when the pilot lets go: 9° in 20 s from 90 kt, and 17° from 80 kt.
A light aircraft without lateral trim does the same (NASA TN D-3726, figure 22). Hold right rudder.
With the throttle closed, the propeller continues to turn. It stops only with the fuel cut off, below approximately 70 kt.

The [handling tests](handling_test.rs) identify the independent flight data and hold the discrepancies to their limits.
The tail is too effective in pitch. The neutral point is at 50 % of the mean chord. Flight tests give 36 % and 42 %.
The elevator moment is 33 % to 64 % too large. The rudder moment is 42 % above the published estimate.
The side force lies between two references that disagree. The yaw stiffness is 14 % above one and 61 % above the other.
The aircraft is thus more stable in pitch than the real one. The cause is not known.
The control model estimates several hinge coefficients and linkage ratios.
The [rigging program](rigging.rs) defines the reference condition for trim.

See the [shared aircraft format](../README.md) for units, axes, articulation, and loading.
See the [flight model limits](../../../sim/README.md) for engine, gear, and control assumptions.
