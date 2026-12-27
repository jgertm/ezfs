# Piper PA-28-181 Archer III

The model represents the 180 hp, 2,550 lb Archer III with round instruments.
Select the aircraft from the pause menu or use `aircraft=pa28` in the address.

| Task | Command |
|---|---|
| Build the model | `bazelisk build //assets/aircraft/pa28:all` |
| Run the aircraft checks | `bazelisk test //assets/aircraft/pa28:all` |
| Print the handbook comparison | `bazelisk run //assets/aircraft/pa28:flight_fit -- --report` |

The PA-28 is a family of aircraft. ICAO gives this variant the type designator P28A, which it shares with the Warrior and the Cherokee.
The Archer III represents the family because it is still in production and because its documents are the most complete.
Its handbook gives the cruise with wheel fairings. The maintenance manual has drawings with stations.

## Geometry and sources

The model uses the handbook VB-2266, the maintenance manual 761-679, and the type certificate data sheet 2A13.
The [source register](reference/documents.toml) identifies the documents. The [airframe data](airframe.toml) gives the dimensions and their sources.

VB-2266 is for the Archer III with the Garmin G1000. The airframe, the engine, and the performance are the same.
The maintenance manual gives the stations, the span, the track, the wheelbase, and the travel of each control.
Its three views and the front view of the Archer II handbook give the outlines. The error of a measured point is approximately 1.5 in.

The wing section is the NACA 65(2)-415. The dihedral, the incidence, and the twist are the values usually quoted for this wing.
The position of the seats, the panel, and the lights at the wing tips are estimates.

## Controls

The complete horizontal tail turns. An anti-servo tab moves with it in the same direction and gives the wheel its resistance.
The flap lever has four positions: 0°, 10°, 25°, and 40°. The rudder trim turns with a knob, and the simulator uses the rudder trim keys for it.

## Performance and handling

The [handbook checks](handbook.rs) give each test condition, reference, and tolerance. All 188 checks pass.
The handbook gives most values as charts. The values were read from the page to a fifth of the tolerance or better.

| Condition | Handbook | Simulated |
|---|---:|---:|
| Static engine speed, RPM | 2240 to 2340 | 2244 |
| Stall, flaps 0 / 25° / 40°, forward centre of gravity, KCAS | 56 / 53.4 / 51 | 56.1 / 52.6 / 51.3 |
| Rate of climb at sea level, 15 °C, ft/min | 695 | 805 |
| Rate of climb at 8,000 ft, −1 °C, ft/min | 352 | 395 |
| Rate of climb at the service ceiling, ft/min | 100 | 100 |
| Cruise at 6,000 ft, 2470 RPM: speed, KTAS / power, % / fuel, gal/h | 117 / 65 / 9.5 | 116 / 65.8 / 9.5 |
| Cruise at 7,000 ft, 2625 RPM: speed, KTAS / power, % / fuel, gal/h | 127 / 75 / 11.0 | 123 / 74.0 / 10.5 |
| Maximum speed at sea level, KTAS | 133 | 129.6 |
| Glide ratio at the handbook speed | 11.5 | 10.4 |
| Best glide speed, KCAS | 77.8 | 70.8 |
| Take-off roll, flaps 0, sea level, 15 °C, ft | 1071 | 1077 |
| Take-off over 50 ft, flaps 25°, sea level, 15 °C, ft | 1601 | 1670 |
| Take-off over 50 ft, flaps 25°, 8,000 ft, −1 °C, ft | 2746 | 3887 |
| Landing roll, sea level, 15 °C, ft | 917 | 863 |
| Landing over 50 ft, sea level, 15 °C, ft | 1405 | 1498 |

Two fits from different starts agree on the wing and the flaps.
Wing drag stops at the end of its range, 0.035, the value for a span efficiency of 0.65. Ram recovery stops at 0.2, as for the 172S.
The drag of the blade section stops at 0.020. A larger value gives a better climb, but too little speed.

These differences remain:

- The rate of climb is up to 17 % too high.
- The aircraft is up to 3.2 % too slow at high power. The propeller of the model loses too much at high speed.
- Below 4,000 ft, the cruise at a given engine speed takes up to 8 % of rated power too much.
- The glide is 9 % too steep, and its best speed is 8 kt too low.
- The take-off distance over 50 ft with the flaps up is up to 22 % too short on a hot day.
- The same distance with 25° of flap is up to 42 % too long at 8,000 ft on a standard day, and 63 % at 34 °C.
  The chart gives half the distance in the air that the chart without flaps gives.
  From its speeds, the aircraft needs a thrust above the drag of 10 % of the weight at 8,000 ft. The climb chart leaves 4 %, without flaps.
- Less thrust makes the climb agree, but makes the take-off longer. A fit with a free drag rise of the blades gives 11 % and 92 %.

No measured derivatives of an Archer were found.
The [handling tests](handling_test.rs) use flight data of a similar airplane with a low wing and a stabilator (NASA TP-1306).
The lift slope, the roll damping, the control moments, and the trimmed angle of the stabilator agree.
The model rolls out of a sideslip 21 % harder than that airplane. Its side force is 34 % smaller, and its yaw damping is half as large.
It needs more stabilator for a change of speed: it is too stable in pitch, as is the 172S.

The stabilator goes only 2° down. Thus full forward pressure in cruise gives no more than approximately −1 g.
The rigging makes the aircraft fly hands off at 65 % power at 6,000 ft. See the [rigging program](rigging.rs).

## Estimates and limits

- The hinge moments of the ailerons and the rudder, the wheel travel, and the ratio of the anti-servo tab are estimates.
- The blade outline of the propeller is an estimate.
- The incidence of the stabilator is an estimate. It gives the trimmed angle of the airplane of NASA TP-1306 in cruise.
- The inertia comes from the airplane of NASA TP-1306, scaled to the mass of the Archer III.
- The propulsion model draws from both tanks. The aircraft has a fuel selector for one tank at a time.
- The utility category has lower weight limits. The model does not change the load limits with the category.
- The start has the pitch trim for the least pilot force, 4.5° of tab. The handbook gives no angle. At full power hands off, the aircraft rolls left, because it has no aileron trim.
- The model has no G1000 panel, no autopilot of its own, and no air conditioner.

See the [shared aircraft format](../README.md) for units, axes, articulation, and loading.
See the [flight model limits](../../../sim/README.md) for engine, gear, and control assumptions.
