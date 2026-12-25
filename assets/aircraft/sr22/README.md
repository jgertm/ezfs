# Cirrus SR22

The model represents the 310 hp, 3,400 lb SR22.
Select the aircraft from the pause menu or use `aircraft=sr22` in the address.

| Task | Command |
|---|---|
| Build the model | `bazelisk build //assets/aircraft/sr22:all` |
| Run the aircraft checks | `bazelisk test //assets/aircraft/sr22:all` |
| Print the handbook comparison | `bazelisk run //assets/aircraft/sr22:flight_fit -- --report` |

The handbook of this variant is public and complete, and it covers the aircraft with round instruments.
It is for the normally aspirated SR22 with serial numbers from 0002, with Avidyne displays or round instruments. It is not for the turbocharged SR22T.

## Geometry and sources

The model uses the handbook 13772-001 and the type certificate data sheets A00009CH and EASA.IM.A.007.
The [source register](reference/documents.toml) identifies the documents. The [airframe data](airframe.toml) gives the dimensions and their sources.

The handbook gives the span, the length, the height, the wheelbase, the track, the areas, and the stations of the loads.
Its three views give the outlines. The data sheets give the travel of each control and the pitch stops of the propeller.
The wing section, the twist, and the position of the lights are estimates.

## Controls

One lever sets the throttle and the engine speed. The governor holds 2,500 RPM up to the last part of the travel, and then lets the speed rise to 2,700 RPM.
The flap switch has three positions: up, 50 % (16°), and 100 % (32°).
The pilot flies with a side yoke. The panel shows the primary instruments of the shared [light aircraft panel](../../../app/src/instruments/light_glass.rs).

| Trim | Take-off position in the handbook |
|---|---|
| Pitch | Neutral: the mark on the yoke tube is at the tab on the panel (page 7-14) |
| Roll | Neutral: the line on the yoke is at the mark on the panel (page 7-14) |
| Rudder, if electric | Full nose right, with the label TAKEOFF (page 7-15) |

The aircraft starts on a runway with these trims and flaps 50 %. In the model, they are near the least pilot force for the take-off.

## Performance and handling

The [handbook checks](handbook.rs) give each test condition, reference, and tolerance. All 263 checks pass.
The conditions are at 3,400 lb if the table does not give a weight.

| Condition | Handbook | Simulated |
|---|---:|---:|
| Stall, flaps up / 50 % / 100 %, forward centre of gravity, KCAS | 69 / 64 / 59 | 65.6 / 62.9 / 61.7 |
| Rate of climb at sea level, 15 °C, ft/min | 1398 | 1556 |
| Rate of climb at 8,000 ft, −1 °C, ft/min | 922 | 983 |
| Rate of climb at 16,000 ft, −17 °C, ft/min | 446 | 476 |
| Rate of climb at sea level, 2,900 lb, 15 °C, ft/min | 1732 | 1913 |
| Cruise at 8,000 ft, 2700 RPM: speed, KTAS / power, % / fuel, gal/h | 183 / 78 / 18.6 | 181 / 77.8 / 18.1 |
| Cruise at 8,000 ft, 2500 RPM, 19.7 in: speed, KTAS / fuel, gal/h | 168 / 14.8 | 167.5 / 14.8 |
| Cruise at 12,000 ft, 2500 RPM: speed, KTAS / power, % / fuel, gal/h | 173 / 60 / 14.4 | 174 / 61.4 / 14.6 |
| Glide ratio at the handbook speed | 9.6 | 10.5 |
| Best glide speed, KCAS | 87.8 | 89.5 |
| Take-off roll, flaps 50 %, sea level, 15 °C, ft | 1028 | 909 |
| Take-off over 50 ft, flaps 50 %, sea level, 15 °C, ft | 1594 | 1540 |
| Take-off over 50 ft, flaps 50 %, 8,000 ft, −1 °C, ft | 3122 | 2764 |
| Landing roll, sea level, 15 °C, ft | 1141 | 1178 |
| Landing over 50 ft, sea level, 15 °C, ft | 2344 | 2349 |

Two fits from different starts agree. These differences remain:

- The rate of climb is up to 12 % too high on a standard day, and 20 % at −20 °C.
  Between these temperatures the climb table changes by 2 %, but the cruise table changes the power by 5 %.
- At 30 °C above standard, the aircraft is up to 5.6 % too fast. The handbook takes 5 kt off there, but adds nothing at 30 °C below.
- The take-off roll above sea level is up to 20 % too short, and the distance over 50 ft up to 14 %.
- The stall with the flaps up is 5 % too slow, and 6 % at the aft limit of the centre of gravity.
  The aft values are not exact, because the pitch oscillates in the measurement.
- The aircraft rolls slowly. With full aileron, the wing tip helix angle is 0.055 rad. The textbook minimum is 0.07.
  The certificate gives the ailerons only 12.5° of travel, and they are a quarter of the span.
  The aircraft reverses a bank of 30° on the approach in 3.4 s. 14 CFR 23.157(c) permits 4 s.

No measured derivatives and no published roll rate of an SR22 were found.
The [handling tests](handling_test.rs) use the general references for a light single.
The rigging makes the aircraft fly hands off in cruise. See the [rigging program](rigging.rs).

## Estimates and limits

- The aircraft has no parachute (CAPS). Its handle, its rocket, and its descent are not in the model.
- The rudder does not move the ailerons. In the aircraft, full rudder gives up to 5° of aileron.
- The nose wheel does not caster. The rudder pedals turn it at low speed, where the pilot of the aircraft uses the brakes.
- The trim moves a tab without lift, where the aircraft moves the neutral position of a spring.
- The travel of the yoke, the hinge moments of the ailerons and the rudder, and the inertia are estimates.
- The travel of the rudder trim is an estimate. Its end makes the pedals free in the take-off, because the handbook puts the take-off setting there.
- The speed of the governor at each lever position is an estimate between the published limits.
- The sound is an estimate. The levels of the cabin come from the recording of the Archer III.
  One recording of an SR22 at idle was available, and the model is 5.7 dB from it.
- The blade outline of the propeller is an estimate.
- The panel is not a copy of the Avidyne displays. The model has no autopilot of its own, no ice protection, and no oxygen system.

See the [shared aircraft format](../README.md) for units, axes, articulation, and loading.
See the [flight model limits](../../../sim/README.md) for engine, gear, and control assumptions.
