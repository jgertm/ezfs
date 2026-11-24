# Cessna 172S Skyhawk SP

The 180 hp, 2550 lb Skyhawk SP with conventional instruments, exterior
only, at one level of detail (about 18,000 triangles).

    bazelisk build //assets/aircraft/c172sp:all
    bazelisk test //assets/aircraft/c172sp:all

builds `c172sp.glb` and the previews under `bazel-bin/assets/aircraft/
c172sp/`. File formats, frames, the articulation convention and what a
new aircraft directory must contain are in `../README.md`.

## Sources

| Key | Document |
|---|---|
| `poh` | Cessna 172S Information Manual, 172SIM, Revision 5 (19 July 2004), a duplicate of POH/AFM 172SPHUS05 |
| `mm` | Cessna Model 172 Maintenance Manual (172R/172S, 1996 and on), chapter 6 |
| `tcds` | EASA TCDS IM.A.051 Issue 11, which reproduces FAA type certificate data sheet 3A12 |

The FAA's own copy of 3A12 was not retrieved; the control travels were
read from the EASA sheet and agree with the maintenance manual.

## What is exact and what is not

Published, and held by the model test to half an inch: length 27 ft 2 in,
span 36 ft 1 in with strobe lights, tail span 11 ft 4 in, track
8 ft 4 1/2 in, wheel base 65 in, propeller 76 in, and every control
travel. Wing stations (root 23.62, break 100.5, tip 208), fuselage
stations and the mean aerodynamic chord's position are published too.

Scaled off the handbook's three-view (Figure 1-1), good to about two
inches: the fuselage outline, tail planforms, flap and aileron chords,
gear and strut positions. That drawing is not dimensionally exact along
the fuselage, so its longitudinal positions were pinned to the published
stations and only heights and widths taken from its scale.

Not in any document we hold, and marked `estimated` in `airframe.toml`:
the wing section (NACA 2412), incidence and dihedral, which are the
figures usually quoted for the type; tyre outside diameters; the flap's
virtual hinge; nose strut extension; main gear flex; the vertical
position of the centre of gravity.

Three things worth knowing:

- **Height.** The published 8 ft 11 in is a maximum, with the nose gear
  depressed. Standing normally, as modelled, the beacon is 94.5 in above
  the ground; the three-view agrees.
- **Ground attitude.** The three-view is drawn in the normal ground
  attitude. The model takes that attitude as level (waterlines parallel
  to the ground). No source gives the angle.
- **Waterline zero** is read off Figure 6-1's scale as 4 in below the
  propeller axis, to about 2 in.

## Moving parts

| Node | Kind | Travel | Source |
|---|---|---|---|
| `aileron_left`, `aileron_right` | hinge | 20 up, 15 down | TCDS, MM |
| `flap_left`, `flap_right` | hinge | 0 to 30 | TCDS, MM |
| `elevator` | hinge | 28 up, 23 down | TCDS, MM |
| `elevator_tab` (right elevator) | hinge | 22 up, 19 down | TCDS, MM |
| `rudder` | hinge | 17 deg 44 min each way about the hinge | TCDS, MM |
| `propeller` | spin | | |
| `nose_gear_steering` | hinge | 30 each way; 10 through the pedals | POH 7-12 |
| `nose_strut` | slide | 2 in compression, 3 in extension | POH 1-3; extension estimated |
| `nose_wheel`, `main_wheel_left`, `main_wheel_right` | spin | | |
| `main_gear_leg_left`, `main_gear_leg_right` | hinge | 2 down, 6 up | estimated |

The rudder hinge is swept 25 degrees, which follows from the two
published rudder travels (16 deg 10 min measured parallel to the
waterline, 17 deg 44 min perpendicular to the hinge). Wheel fairings are
separate nodes (`nose_wheel_fairing`, `main_wheel_fairing_*`) so they can
be left off.

## Reference data

`reference/` has the handbook's Section 5 tables (airspeed calibration,
stall speeds, short field takeoff at three weights, rate of climb, time
fuel and distance to climb, cruise, short field landing), the maximum
glide line, airspeed limitations, weights, loading arms and centre of
gravity limits: 443 rows. The range and endurance profiles (Figures 5-9
and 5-10) are charts and were not digitised.

The tables came from the text layer of the PDF, which is a clean digital
original. They pass 28 cross-checks against figures the handbook quotes
elsewhere: its specification page and its worked examples.

The handbook's sample loading problem prints a baggage moment that fits
an arm of 82 in, not the 95 in of its own loading diagram; it is
transcribed as printed, with a note.

## Flight model

`flight.toml` is in the simulation's existing schema, and is what the app
flies. Mass, wing geometry, power, rated engine speed, control travel and
wheel positions come from `airframe.toml` and a test keeps them equal.
The aerodynamic coefficients and inertia are still the textbook values of
`light_single.toml`: the file flies, but has not been tuned against
`reference/`. The schema has one travel per control surface, so the
unequal up and down travels are averaged there.

The gear springs start where the model's wheels hang with no weight on
them (`[gear.unloaded]` in `airframe.toml`: the nose strut 3 in out, the
main legs 2 degrees down) and are as stiff as it takes to carry 2550 lb
at the drawn height, which makes 32.7 kN/m at the nose and 134 kN/m at
each main wheel. Both extension limits are estimates, so the stiffnesses
are too; what is exact is that the parked aircraft stands level on the
three-view's ground line, which `flight_test.rs` checks against the built
model. Idle engine speed (600 RPM) is assumed.

The pilot's eye point (`[cabin.pilot_eye]`) is an estimate: the front
seat's published arm, with a typical height and offset. The model has no
cabin interior.
