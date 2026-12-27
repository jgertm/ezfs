# Northrop T-38A Talon

The model represents the supersonic trainer with two J85-GE-5 turbojets and afterburners.
It has powered controls, a tail that turns as one piece, retractable tricycle gear, and a speed brake.

| Task | Command |
|---|---|
| Build the aircraft | `bazelisk build //assets/aircraft/t38a:all` |
| Compare published performance | `bazelisk run //assets/aircraft/t38a:flight_fit -- --report` |
| Run the checks | `bazelisk test //assets/aircraft/t38a:all` |

## Sources and coordinates

The [source register](reference/documents.toml) identifies the documents. The flight manual gives the performance, the speeds, and the controls.
NASA CR-96008 gives the inertia, the greatest Mach numbers, and the lateral derivatives. A NASA three-view gives the shape.
The airframe uses metres and kilograms. Station zero is the tip of the nose probe. Waterline zero is the plane of the wing.
The [airframe data](airframe.toml) identifies measured, published, and estimated values.

## Visual model

The [model](model.py) makes the outline from the sections in the airframe data. The three-view gives the canopy, the intakes, and the fin.
A part of the aircraft that the sources do not show is an estimate:

- The directions in which the gear folds, the shape of the gear legs, and the doors.
- The position and size of the speed brake.
- The pivot of the horizontal tail, at 45% of its root chord.
- The lower corner of the fuselage at the tail, from photographs of the type.
- The gap between the fuselage and the tail, 0.01 to 0.03 m along 90% of the root chord.
- The seats, the consoles, and the [instrument panel](../../../app/src/instruments.md#t-38a-talon).

The wheel doors stay closed when the gear is down. The nozzles do not change their size, and the afterburner has no visible flame.

## Gun pod

In free flight, the aircraft is clean. In [Air Combat](../../../combat/README.md), it carries a 7.62 mm minigun pod below the fuselage.
The Armament row of the Aircraft menu also puts the pod on in free flight.
U.S. Army FM 1-40 gives the size, the mass, the rate of 4,000 rounds per minute, and the muzzle velocity.
The times of flight of the bullet agree with firing table FT 7.62-A-2 ([test](../../../combat/tests/combat.rs)).
The position of the pylon, the sight, the dispersion, and the time to start are estimates. The pod adds mass, but no drag.

## Sound

The [sound](../../../sound/README.md) comes from the state of the two engines. A NASA measurement of a J85 confirms the noise of the jet.
The levels of the compressor, the gearboxes, and the cockpit resonances come from [recordings](recordings.toml). The other cabin values are estimates.
The recordings file gives the cause of each band that you can hear. Some bands come from the location. The simulator makes the [ground reflection](../../../sound/README.md#the-ground-reflection) of its own location.
The recordings have no known levels. Cameras change them, and the airspeeds are estimates.

## Flight checks

The [handbook checks](handbook.rs) compare 45 published figures with the simulation. All agree within their tolerances.
The table gives a part of them. The command above prints all.

| Check | Published | Simulated |
|---|---:|---:|
| Greatest Mach number, maximum thrust, sea level | 1.02 | 1.02 |
| Greatest Mach number, maximum thrust, 36,089 ft | 1.23 | 1.18 |
| Greatest Mach number, military thrust, 25,000 ft | 0.98 | 0.98 |
| Climb with maximum thrust, 10,000 to 20,000 ft | 19,600 ft/min | 19,500 |
| Fuel flow at Mach 0.8 and 20,000 ft | 2,220 lb/h | 2,130 |
| Glide ratio at 230 KIAS, engines windmilling | 9.7 | 9.4 |
| Speed of best climb, sea level | 596 KCAS | 598 |
| Take-off run, 11,800 lb, 4,000 ft | 3,400 ft | 3,500 |
| Landing roll, 9,000 lb, 2,000 ft | 3,450 ft | 3,490 |
| Dive at 60 degrees from 45,000 ft | Mach 1.50 | 1.41 |

Three fits from different start values agree. Their sums of squares are 4.6 to 5.6, in squared tolerances.
The fit takes the abruptness of the stall to its upper limit. A more abrupt stall makes the stall speeds irregular.
The [flight checks](flight_test.rs) also compare the lateral derivatives with the wind tunnel at eight conditions.

## Flight model limits

- The stability augmenter damps yaw only. The manual gives the pitch damper only to Block 20 aircraft, below 400 KIAS.
- The travel of the yaw damper is an estimate. It shares the 2° of the rudder trim, because one actuator moves both.
- The model omits the aileron-to-rudder signal of NASA CR-96008. The manual does not name it.
- With the yaw damper off, the yaw oscillation decays slowly at low speed. Its damping ratio is 0.05 at Mach 0.35.
- A sideslip rolls the aircraft with 0.6 to 1.2 times the moment in the wind tunnel.
- The roll rate gives too little yaw (`cn_p`). The roll damping is up to 1.8 times that of the wind tunnel near Mach 1.
- The manual gives a flat spin. In the model, full back stick holds the nose high but the aircraft turns slowly or not at all.
- As in the manual, full aileron in the direction of the turn and the opposite pedal stop it. Aileron against the turn can prevent the recovery.
- The manual holds the stick aft during the recovery. The model recovers from all tested entries with the stick forward, and from none with the stick aft.
- The two inertia tables of NASA CR-96008 disagree about roll. The model uses the smaller value, which agrees with the thin wing.
- The springs, the bobweight, the trim travel, and the aileron angles are estimates.
- A full pull at Mach 0.9 and sea level gives more than the limit of 7.33 g.
- The autopilot has no autothrottle. If you engage it in a climb with military thrust, it passes the altitude by up to 1,000 ft.
- The flattest glide is at 185 knots with a ratio of 10.4. The manual gives 230 knots.
- The pitch trim has one speed, because no source gives another. One step at 10,000 ft changes the climb by 100 ft/min at 500 KTAS, and more near Mach 0.85.
- In a stall with full flap the aircraft sinks at 115 knots and the nose does not drop. The stall at 1 g is at 135 knots at 10,000 lb.
- The places of the tanks are estimates. They agree with the fuel limit of the manual for solo flight to 1.5% of the chord.
- The take-off setting of the horizontal tail is not published. The start has the trim for the least pilot force, with flaps 60%. This includes the pull at the rotation, so the nose rises hands off in the climb.
- The angle of the flaps is an estimate, because the manual gives only the percentage.

See the [aircraft format](../README.md) for common inputs and the [flight model limits](../../../sim/README.md) for shared assumptions.
