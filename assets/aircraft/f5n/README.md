# Northrop F-5N Tiger II

Choose **Northrop F-5N Tiger II** in the aircraft menu (L), or use
`?aircraft=f5n`. The ordinary stick, pedals, throttle, flap, gear,
brake, light and camera bindings work with this aircraft. The last 15%
of throttle selects progressively more afterburner once the engines
have spooled up. The cockpit shows indicated airspeed in knots, altitude
in feet MSL, true heading, attitude and compressor speed in percent.

The original exterior follows the single-seat canopy, narrow nose,
side intakes, wing planform, single fin and paired exhausts in the
operator's photographs. NAVAIR gives overall dimensions of 14.4 m by
8.1 m by 4.1 m, two J85-GE-21C afterburning turbojets rated at 5,000 lbf
each, and Mach 1.64 at 36,000 ft. The mesh has no external stores.
[NAVAIR aircraft description and photographs](https://www.navair.navy.mil/product/F-5-Tiger-II)

## Recreational flight model

The simulator uses a fixed 6,200 kg loading. Surface sections, CG,
inertia, gear suspension, control travel, dry thrust and drag are
gameplay estimates. Wing and tail strips share their planform with the
exterior. Pitch and roll use powered controls. A hinged elevator
approximates the effect of the stabilator. The high-speed drag rise
keeps the model within the shared subsonic aerodynamics.

Both engines follow the same lever and spool state, with a 2.2 s time
constant. The sound model uses two slightly detuned compressor tones
and a combined rear exhaust source. Engine starts, failures, fuel mass
changes and supersonic performance are outside this model.

## Simulator measurements

At the reference weight on the standard day over smooth terrain,
the keyboard pilot starts rotation at 140 knots, lifts off around
174 knots after 621 m, and passes 200 m above liftoff at about
269 knots and 29 m/s climb. The full-flap test begins on a three-degree
approach at 155 knots, touches down around 135 knots and stops after
about 1,260 m of ground roll. Allow room for rollout when choosing an
airport. These are simulator measurements for the scripted inputs.

Run `bazelisk test //session:takeoff_test //assets:aircraft_speeds_test`
for the flight checks. The build measures the best climb speed shown
in the chooser. The exterior dimensional and articulation checks are
`//assets/aircraft/f5n:f5n_model_test`. Build
`//assets/aircraft/f5n:f5n_four_view` for the four-view sheet.
