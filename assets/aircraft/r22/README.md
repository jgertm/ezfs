# Robinson R22 Beta II

The model represents the R22 Beta II with a gross weight of 1,370 lb. It is the first helicopter of the simulator.
Select the aircraft from the pause menu or use `aircraft=r22` in the address.

| Task | Command |
|---|---|
| Build the model | `bazelisk build //assets/aircraft/r22:all` |
| Run the aircraft checks | `bazelisk test //assets/aircraft/r22:all` |
| Print the handbook comparison | `bazelisk test //assets/aircraft/r22:flight_performance_test --test_arg=--nocapture --test_output=all` |

## Geometry and sources

The model uses the maker's handbook RTR 061, the maintenance manual RTR 060, and the accident study NTSB/SIR-96/03.
The [source register](reference/documents.toml) identifies the documents. The [airframe data](airframe.toml) gives the dimensions and their sources.

The handbook gives the rotors, the belts, the gears, the loads, and three views. The outlines come from these views.
The maintenance manual gives the blade angles at the stops of each control. The study gives the mass of a blade and the angle at which the hub meets the mast.
The colours and the registration are invented. No real registration in the United States begins with `N0`.

## Controls

| Control | Effect |
|---|---|
| Pitch and roll | The cyclic tilts the disc of the main rotor. |
| Throttle | The collective changes the pitch of all the main blades. It stays where the pilot puts it. |
| Yaw | The pedals change the pitch of the tail rotor. |
| Trims | They move the position at which the cyclic and the pedals rest. |
| **Trim for level flight** | The cyclic rests where it is. |
| Flap keys | They close and open the twist grip. A closed grip starts an autorotation. |

A governor holds the rotor at 104 %. The correlator opens the throttle with the collective.
The horn and the `LOW RPM` light come on below 97 %.
The pilot in the cockpit looks 10° below the nose at rest, because the panel is low.

## Performance and handling

The [handbook checks](handbook.rs) give each test condition, reference, and tolerance.
The conditions are at 1,370 lb and 104 %. The manifold pressures, the flapping, and the stick positions come from a survey of an R22 in 1982.
For them, the test uses 1,300 lb and an engine of 160 hp. Both numbers are assumptions.

| Condition | Published | Simulated |
|---|---:|---:|
| Hover ceiling out of ground effect, −20 / 0 / 20 / 40 °C, ft | 7500 / 5700 / 3750 / 2200 | 7190 / 5420 / 3440 / 1420 |
| Hover ceiling in ground effect, ft | 9300 | 9250 |
| Greatest level speed, KTAS | 95 | 96.2 |
| Manifold pressure at 30 / 45 / 60 / 75 / 90 KCAS, inHg | 17.2 / 16.5 / 18.0 / 21.2 / 23.0 | 16.7 / 15.9 / 16.6 / 20.0 / 22.9 |
| Glide ratio at 75 KIAS and 90 % rotor speed, without power | 4 | 4.5 |
| Rotor speed without power, collective down, 1,050 lb, % | 99.5 | 98.8 |
| Fuel flow at 83 KIAS, 2,000 ft, lb/h | 45 | 51.7 |

One number is fitted to the hover table: the roughness of the blades. It is the middle of the range that NACA Report 716 gives.
The ends of that range move the hover ceiling by +1,200 ft and −2,700 ft. The hover table is thus a weak check of the model.
The other rows are independent of it.

These differences remain:

- The hover ceiling is 80 to 780 ft too low.
- The cruise power is up to 7 % too low near 60 KCAS, and the fuel flow is 15 % too high.
- The flapping decreases with speed in the model from 3.7° to 1.8°. In the study it increases from 2.5° to 4.4°.
- The manifold pressure of 124 hp is up to 1.3 inHg too high at 8,000 ft.

## Estimates and limits

- The moments of inertia, the drag of the fuselage, and the inertia of the tail rotor are estimates.
- The gains of the governor and the shape of the correlator are estimates.
- The eye point and the travel of the grip are estimates.
- The carburettor does not get ice. The pilot cannot disengage the clutch, and the belts do not slip.
- The lamps for the clutch, the gearboxes, and the oil show no faults.
- The panel omits the clock, the ammeter, and the temperature gauges.

See the [flight model limits](../../../sim/README.md#helicopters) for the rotors.
See the [shared aircraft format](../README.md) for units, axes, articulation, and loading.
